import XCTest

/// Find in Files: what matches (case, whole words, regular expressions, the file mask), the excerpts rows show, and
/// the edits Replace makes.
final class FindInFilesTests: XCTestCase {
    private func matcher(_ text: String, matchCase: Bool = false, wholeWord: Bool = false, regex: Bool = false) throws -> FindMatcher {
        try FindMatcher(FindQuery(text: text, matchCase: matchCase, wholeWord: wholeWord, regex: regex))
    }

    private func matched(_ matcher: FindMatcher, _ line: String) -> [String] {
        matcher.ranges(in: line).map { (line as NSString).substring(with: $0) }
    }

    // MARK: Matching

    func testPlainTextIgnoresCaseUnlessAsked() throws {
        XCTAssertEqual(matched(try matcher("total"), "let Total = total + TOTAL"), ["Total", "total", "TOTAL"])
        XCTAssertEqual(matched(try matcher("total", matchCase: true), "let Total = total + TOTAL"), ["total"])
    }

    func testPlainTextIsNotARegularExpression() throws {
        XCTAssertEqual(matched(try matcher("a.b(c)"), "a.b(c) axb(c)"), ["a.b(c)"])
    }

    func testWholeWordsNeedABoundaryAsGitHasIt() throws {
        let words = try matcher("cart", wholeWord: true)
        XCTAssertEqual(matched(words, "cart carts _cart cart_ (cart) cart"), ["cart", "cart", "cart"])
        // A boundary is about the characters around the match, as git's -w has it, punctuation or not.
        XCTAssertEqual(matched(try matcher("(x", wholeWord: true), "f(x) a (x) g (xy)"), ["(x"])
    }

    func testRegularExpressionsAndTheirProblems() throws {
        XCTAssertEqual(matched(try matcher(#"line\w+"#, regex: true), "lineTotal and lines"), ["lineTotal", "lines"])
        XCTAssertEqual(matched(try matcher("^  return", regex: true), "  return x"), ["  return"])
        XCTAssertNil(FindQuery(text: "a(b", regex: false).problem, "plain text is never a problem")
        XCTAssertEqual(FindQuery(text: "a(b", regex: true).problem, "Not a valid regular expression")
        XCTAssertNil(FindQuery(text: "a(b)", regex: true).problem)
    }

    func testEmptyMatchesAreLeftOut() throws {
        XCTAssertEqual(matched(try matcher("x*", regex: true), "ab xx c"), ["xx"])
    }

    // MARK: The file mask

    func testMaskBecomesGitPathspecs() {
        XCTAssertEqual(FindQuery.pathspecs(""), ["."])
        XCTAssertEqual(FindQuery.pathspecs("*.ts, *.tsx"), [":(glob)**/*.ts", ":(glob)**/*.tsx"])
        XCTAssertEqual(FindQuery.pathspecs("src/**/*.ts"), [":(glob)src/**/*.ts"])
        XCTAssertEqual(FindQuery.pathspecs("!*.test.ts"), [".", ":(exclude,glob)**/*.test.ts"])
        XCTAssertEqual(FindQuery.pathspecs("/docs/*, !docs/old/**"), [":(glob)docs/*", ":(exclude,glob)docs/old/**"])
    }

    func testMaskMatchesPathsAsGitWould() {
        let swift = FindQuery(mask: "*.swift, !Tests/**")
        XCTAssertTrue(swift.maskAllows("Sources/Core/Glob.swift"))
        XCTAssertTrue(swift.maskAllows("main.swift"))
        XCTAssertFalse(swift.maskAllows("Tests/GlobTests.swift"))
        XCTAssertFalse(swift.maskAllows("README.md"))
        XCTAssertTrue(FindQuery(mask: "").maskAllows("anything/at/all.txt"))
        XCTAssertTrue(FindQuery(mask: "!*.md").maskAllows("src/cart.ts"))
        XCTAssertFalse(FindQuery(mask: "!*.md").maskAllows("docs/README.md"))
        XCTAssertTrue(FindQuery(mask: "src/*").maskAllows("src/cart.ts"))
        XCTAssertFalse(FindQuery(mask: "src/*").maskAllows("src/components/Cart.tsx"), "* stays in its folder")
    }

    func testGitArgumentsFollowTheToggles() {
        let plain = FindQuery(text: "total").gitArguments(skipping: ["node_modules"])
        XCTAssertTrue(plain.contains("-i"))
        XCTAssertTrue(plain.contains("-F"))
        XCTAssertFalse(plain.contains("-w"))
        XCTAssertEqual(Array(plain.suffix(4)), ["--", ".", ":(exclude,glob)**/node_modules", ":(exclude,glob)**/node_modules/**"])
        let exact = FindQuery(text: "t.t", matchCase: true, wholeWord: true, regex: true).gitArguments(skipping: [], filesOnly: true)
        XCTAssertFalse(exact.contains("-i"))
        XCTAssertTrue(exact.contains("-w"))
        XCTAssertTrue(exact.contains("-P"))
        XCTAssertTrue(exact.contains("-l"))
        XCTAssertFalse(exact.contains("-n"))
    }

    // MARK: Results

    func testResultsGroupByFileAndSumUp() {
        var results = FindResults()
        XCTAssertEqual(results.summary, "No matches")
        results.add([FindHit(path: "src/cart.ts", line: 1, text: "a a", ranges: [NSRange(location: 0, length: 1), NSRange(location: 2, length: 1)]),
                     FindHit(path: "README.md", line: 4, text: "a", ranges: [NSRange(location: 0, length: 1)])])
        results.add([FindHit(path: "src/cart.ts", line: 9, text: "a", ranges: [NSRange(location: 0, length: 1)])])
        XCTAssertEqual(results.files.map(\.path), ["src/cart.ts", "README.md"])
        XCTAssertEqual(results.files[0].hits.map(\.line), [1, 9])
        XCTAssertEqual(results.summary, "4 matches in 2 files")
        results.remove(path: "src/cart.ts", line: 1)
        results.remove(path: "README.md", line: 4)
        XCTAssertEqual(results.summary, "1 match in 1 file")
        results.limited = true
        XCTAssertEqual(results.summary, "More than 1 match in 1 file")
        XCTAssertEqual(FindResults.count(5000, "match", "matches"), "5,000 matches")
    }

    // MARK: Excerpts

    func testExcerptTrimsAndMarksTheMatches() {
        let excerpt = FindExcerpt.make("    let total = total + 1", matches: [NSRange(location: 8, length: 5), NSRange(location: 16, length: 5)])
        XCTAssertEqual(excerpt.text, "let total = total + 1")
        XCTAssertEqual(excerpt.segments.filter { $0.kind == .match }.map(\.text), ["total", "total"])
    }

    func testExcerptKeepsAFarMatchInView() {
        let line = String(repeating: "x", count: 300) + "needle" + String(repeating: "y", count: 300)
        let excerpt = FindExcerpt.make(line, matches: [NSRange(location: 300, length: 6)], width: 80, lead: 10)
        XCTAssertEqual(excerpt.text, "…" + String(repeating: "x", count: 10) + "needle" + String(repeating: "y", count: 63) + "…",
                       "a narrow panel still shows the match: only a little of the line before it")
        let near = FindExcerpt.make("let total = 1", matches: [NSRange(location: 4, length: 5)], lead: 10)
        XCTAssertEqual(near.text, "let total = 1", "a match near the start keeps the whole line")
    }

    func testPreviewShowsWhatEachMatchBecomes() throws {
        let line = "price(a) + price(b)"
        let preview = try matcher(#"price\((\w)\)"#, regex: true).preview(line, replacement: "cost($1)")
        XCTAssertEqual(preview.map(\.replacement), ["cost(a)", "cost(b)"])
        let excerpt = FindExcerpt.make(line, matches: preview.map(\.range), replacements: preview.map(\.replacement))
        XCTAssertEqual(excerpt.segments.map(\.kind), [.removed, .inserted, .plain, .removed, .inserted])
        XCTAssertEqual(excerpt.segments.first?.text, "price(a)")
    }

    // MARK: Replacing

    func testPlainReplacementIsTakenAsTyped() throws {
        let text = "total\r\nTOTAL and subtotal\r\n"
        let found = try matcher("total")
        let edits = found.edits(in: text, replacement: "$1 sum")
        XCTAssertEqual(edits.map(\.line), [1, 2, 2])
        XCTAssertEqual(FindMatcher.apply(edits, to: text), "$1 sum\r\n$1 sum and sub$1 sum\r\n", "line endings stay; $1 means nothing in plain text")
    }

    func testRegularExpressionReplacementFillsInGroups() throws {
        let text = "lineTotal(price, qty)\nlineTotal(a, b)\n"
        let edits = try matcher(#"lineTotal\((\w+), (\w+)\)"#, regex: true).edits(in: text, replacement: "total($2, $1)")
        XCTAssertEqual(FindMatcher.apply(edits, to: text), "total(qty, price)\ntotal(b, a)\n")
    }

    func testReplaceKeepsToChosenLinesAndSkipsDismissedOnes() throws {
        let text = "a\na\na\n"
        let found = try matcher("a")
        XCTAssertEqual(FindMatcher.apply(found.edits(in: text, replacement: "b", lines: [2]), to: text), "a\nb\na\n")
        XCTAssertEqual(FindMatcher.apply(found.edits(in: text, replacement: "b", excluding: [1, 3]), to: text), "a\nb\na\n")
    }

    func testAMatchNeverSpansLines() throws {
        let text = "end\nstart\n"
        XCTAssertTrue(try matcher(#"end\s+start"#, regex: true).edits(in: text, replacement: "").isEmpty)
        XCTAssertEqual(try matcher(#"d\s*$"#, regex: true).edits(in: text, replacement: "D").map(\.line), [1])
    }

    func testWholeWordAtTheStartOfALineAfterAnother() throws {
        let edits = try matcher("cart", wholeWord: true).edits(in: "x\ncart\n", replacement: "basket")
        XCTAssertEqual(edits.map(\.line), [2])
    }

    // MARK: Git

    func testGitFindsWhatTheMatcherHighlights() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("initd-find-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        func write(_ path: String, _ text: String) throws {
            let url = root.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: url, atomically: true, encoding: .utf8)
        }
        try write("src/cart.ts", "export function lineTotal(price) {}\nconst carts = 1;\n")
        try write("src/cart.test.ts", "lineTotal(2)\n")
        try write("README.md", "Cart totals: lineTotal.\n")
        _ = Subprocess.run(["git", "init", "-q", "-b", "main"], in: root)

        func lines(_ query: FindQuery) async -> [String] {
            var found: [String] = []
            for await event in GitGrep.stream(query.gitArguments(skipping: []), in: root, limit: 100) {
                if case .hits(let hits) = event { found += hits.map { "\($0.path):\($0.line)" } }
            }
            return found.sorted()
        }
        let everywhere = await lines(FindQuery(text: "linetotal"))
        XCTAssertEqual(everywhere, ["README.md:1", "src/cart.test.ts:1", "src/cart.ts:1"])
        let masked = await lines(FindQuery(text: "linetotal", mask: "*.ts, !*.test.ts"))
        XCTAssertEqual(masked, ["src/cart.ts:1"])
        let words = await lines(FindQuery(text: "cart", wholeWord: true))
        XCTAssertEqual(words, ["README.md:1"])
        let regex = await lines(FindQuery(text: #"carts?\b\s*="#, regex: true))
        XCTAssertEqual(regex, ["src/cart.ts:2"])
        XCTAssertEqual(GitGrep.files(FindQuery(text: "lineTotal", matchCase: true).gitArguments(skipping: [], filesOnly: true), in: root)?.sorted(),
                       ["README.md", "src/cart.test.ts", "src/cart.ts"])
        XCTAssertEqual(GitGrep.files(FindQuery(text: "nowhere").gitArguments(skipping: [], filesOnly: true), in: root), [])
    }
}
