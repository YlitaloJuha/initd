import XCTest

/// Paths with lines and columns as tools print them, the problems in a run's output, and the problems per run.
final class FileLocationsTests: XCTestCase {
    /// What `find` saw in a line: each place as "path:line:column" ("-" for what was not given) and its text.
    private func places(_ line: String) -> [String] {
        FileLocations.find(in: line).map { place in
            let written = (line as NSString).substring(with: place.range)
            return "\(place.path):\(place.line.map(String.init) ?? "-"):\(place.column.map(String.init) ?? "-") [\(written)]"
        }
    }

    // MARK: Finding places

    func testCompilerForms() {
        XCTAssertEqual(places("src/cart.ts:12:5: error: Type 'string' is not assignable"), ["src/cart.ts:12:5 [src/cart.ts:12:5]"])
        XCTAssertEqual(places("/Users/dev/demo/mac/Totals.swift:2:9: warning: unused"), ["/Users/dev/demo/mac/Totals.swift:2:9 [/Users/dev/demo/mac/Totals.swift:2:9]"])
        XCTAssertEqual(places("./main.go:12:5: undefined: foo"), ["./main.go:12:5 [./main.go:12:5]"])
        XCTAssertEqual(places("  --> src/main.rs:2:5"), ["src/main.rs:2:5 [src/main.rs:2:5]"])
        XCTAssertEqual(places("x.py:12: error: Incompatible types"), ["x.py:12:- [x.py:12]"])
        XCTAssertEqual(places("src/cart.ts(12,5): error TS2322: Type"), ["src/cart.ts:12:5 [src/cart.ts(12,5)]"])
        XCTAssertEqual(places("Program.cs(7): warning CS0168"), ["Program.cs:7:- [Program.cs(7)]"])
        XCTAssertEqual(places("src/cart.ts:12:5 - error TS2322: Type"), ["src/cart.ts:12:5 [src/cart.ts:12:5]"])
    }

    func testTracebacksAndStacks() {
        XCTAssertEqual(places(#"  File "/Users/dev/demo/scripts/seed_db.py", line 12, in <module>"#),
                       [#"/Users/dev/demo/scripts/seed_db.py:12:- ["/Users/dev/demo/scripts/seed_db.py", line 12]"#])
        XCTAssertEqual(places("    at lineTotal (/Users/dev/demo/src/cart.js:3:11)"), ["/Users/dev/demo/src/cart.js:3:11 [/Users/dev/demo/src/cart.js:3:11]"])
        XCTAssertEqual(places("    at /Users/dev/demo/src/index.js:3:9"), ["/Users/dev/demo/src/index.js:3:9 [/Users/dev/demo/src/index.js:3:9]"])
        XCTAssertEqual(places("    at file:///Users/dev/demo/src/app.mjs:4:1"), ["/Users/dev/demo/src/app.mjs:4:1 [file:///Users/dev/demo/src/app.mjs:4:1]"])
        XCTAssertEqual(places("      at Object.<anonymous> (src/cart.test.ts:12:5)"), ["src/cart.test.ts:12:5 [src/cart.test.ts:12:5]"])
        XCTAssertEqual(places("    at Module._compile (node:internal/modules/cjs/loader:1554:14)"), [], "node's own modules are not files")
    }

    func testTestRunners() {
        XCTAssertEqual(places("FAILED tests/test_seed.py::test_placeholder - assert 3 == 2"), ["tests/test_seed.py:-:- [tests/test_seed.py]"])
        XCTAssertEqual(places("tests/test_seed.py:5: AssertionError"), ["tests/test_seed.py:5:- [tests/test_seed.py:5]"])
        XCTAssertEqual(places("    cart_test.go:12: expected 3, got 2"), ["cart_test.go:12:- [cart_test.go:12]"])
        XCTAssertEqual(places("✘ Test sums() recorded an issue at CartTests.swift:12:5: Expectation failed"), ["CartTests.swift:12:5 [CartTests.swift:12:5]"])
        XCTAssertEqual(places("/Users/dev/demo/Tests/CartTests.swift:12: error: -[CartTests testTotal] : failed"),
                       ["/Users/dev/demo/Tests/CartTests.swift:12:- [/Users/dev/demo/Tests/CartTests.swift:12]"])
    }

    func testBarePathsAndSentences() {
        XCTAssertEqual(places("Updated src/cart.ts and README.md."), ["src/cart.ts:-:- [src/cart.ts]", "README.md:-:- [README.md]"])
        XCTAssertEqual(places("see 'docs/guide.md'"), ["docs/guide.md:-:- [docs/guide.md]"])
        XCTAssertEqual(places("ERROR in ./src/x.ts 12:5-9"), ["./src/x.ts:-:- [./src/x.ts]"])
    }

    func testWhatIsNotAPlace() {
        XCTAssertEqual(places("Serving on http://localhost:8000"), [], "a web address is not a file")
        XCTAssertEqual(places("see https://example.com/docs/guide.md#L12"), [])
        XCTAssertEqual(places("12:30:45 started"), [])
        XCTAssertEqual(places("connect localhost:8000 ok"), [])
        XCTAssertEqual(places("v1.2 3.14 and 0.00s"), [])
        XCTAssertEqual(places("--- FAIL: TestTotal (0.00s)"), [])
        XCTAssertEqual(places("run with --dry-run/--force"), [], "flags are not paths")
        XCTAssertEqual(places(""), [])
    }

    func testLooksLikePath() {
        XCTAssertTrue(FileLocations.looksLikePath("Makefile/x"))
        XCTAssertTrue(FileLocations.looksLikePath("README.md"))
        XCTAssertTrue(FileLocations.looksLikePath(".github/workflows/ci.yml"))
        XCTAssertTrue(FileLocations.looksLikePath("e.g"), "it could be a file: only the disk can say (`PathResolver`)")
        XCTAssertFalse(FileLocations.looksLikePath("3.14"))
        XCTAssertFalse(FileLocations.looksLikePath("/"))
        XCTAssertFalse(FileLocations.looksLikePath("done."))
        XCTAssertFalse(FileLocations.looksLikePath(".gitignore"), "a dotfile has no extension: only a path with a slash names one")
    }

    // MARK: Resolving

    func testResolvesAgainstTheRunsFolderThenTheRepo() {
        let files: Set = ["/repo/scripts/build.sh", "/repo/src/cart.ts", "/repo/scripts/src/cart.ts"]
        let resolver = PathResolver(bases: ["/repo/scripts", "/repo"]) { files.contains($0) }
        XCTAssertEqual(resolver.resolve("src/cart.ts"), "/repo/scripts/src/cart.ts", "the run's own folder first")
        XCTAssertEqual(resolver.resolve("build.sh"), "/repo/scripts/build.sh")
        XCTAssertEqual(resolver.resolve("../src/cart.ts"), "/repo/src/cart.ts")
        XCTAssertEqual(resolver.resolve("./build.sh"), "/repo/scripts/build.sh")
        XCTAssertEqual(resolver.resolve("/repo/src/cart.ts"), "/repo/src/cart.ts")
        XCTAssertNil(resolver.resolve("src/missing.ts"))
        XCTAssertNil(resolver.resolve("/repo/src"), "folders are not files")
    }

    func testLinkURLs() {
        let url = FileLocationLink.url(path: "/repo/src/cart.ts", line: 12, column: 5)
        XCTAssertEqual(url.path, "/repo/src/cart.ts")
        XCTAssertEqual(url.fragment, "L12C5")
        XCTAssertEqual(FileLocationLink.url(path: "/repo/a b.ts", line: 3, column: nil).fragment, "L3")
        XCTAssertEqual(FileLocationLink.url(path: "/repo/a b.ts", line: 3, column: nil).path, "/repo/a b.ts")
        XCTAssertNil(FileLocationLink.url(path: "/repo/x.ts", line: nil, column: nil).fragment)
        XCTAssertEqual(FileLocationLink.place("L12C5")?.line, 12)
        XCTAssertEqual(FileLocationLink.place("L12C5")?.column, 5)
        XCTAssertEqual(FileLocationLink.place("L7")?.line, 7)
        XCTAssertNil(FileLocationLink.place("L7")?.column)
        XCTAssertNil(FileLocationLink.place("seed-data"))
        XCTAssertNil(FileLocationLink.place(nil))
    }

    // MARK: Problems in output

    /// Scans lines with a disk of `files` (relative to /repo) and returns each problem as "error path:line:column message".
    private func problems(_ lines: [String], files: [String]) -> [String] {
        let known = Set(files.map { "/repo/" + $0 })
        let resolver = PathResolver(bases: ["/repo"]) { known.contains($0) }
        var scanner = OutputScanner(resolve: resolver.resolve)
        return lines.flatMap { scanner.scan($0).diagnostics }.map { d in
            "\(d.severity.rawValue) \(d.path.replacingOccurrences(of: "/repo/", with: "")):\(d.line):\(d.column.map(String.init) ?? "-") \(d.message)"
        }
    }

    func testClangSwiftAndGoProblems() {
        XCTAssertEqual(problems([
            "/repo/mac/Totals.swift:2:9: error: cannot find 'quantity' in scope",
            "/repo/mac/Totals.swift:2:9: error: cannot find 'quantity' in scope", // printed again for another architecture
            "/repo/mac/Totals.swift:1:6: warning: function is unused",
            "/repo/mac/Totals.swift:1:6: note: declared here",
            "./native/totals.c:3:10: fatal error: 'totals.h' file not found",
            "native/missing.c:1:1: error: not a file here",
        ], files: ["mac/Totals.swift", "native/totals.c"]), [
            "error mac/Totals.swift:2:9 cannot find 'quantity' in scope",
            "warning mac/Totals.swift:1:6 function is unused",
            "error native/totals.c:3:10 'totals.h' file not found",
        ])
        XCTAssertEqual(problems(["# demo", "./main.go:12:5: undefined: foo", "    cart_test.go:7: expected 3, got 2"],
                                files: ["main.go", "cart_test.go"]),
                       ["error main.go:12:5 undefined: foo", "error cart_test.go:7:- expected 3, got 2"])
    }

    func testTypeScriptProblems() {
        XCTAssertEqual(problems([
            "src/cart.ts(12,5): error TS2322: Type 'string' is not assignable to type 'number'.",
            "src/cart.ts:3:1 - warning TS6133: 'x' is declared but its value is never read.",
        ], files: ["src/cart.ts"]), [
            "error src/cart.ts:12:5 TS2322: Type 'string' is not assignable to type 'number'.",
            "warning src/cart.ts:3:1 TS6133: 'x' is declared but its value is never read.",
        ])
    }

    func testRustProblemsTakeTheirPlaceFromTheArrow() {
        XCTAssertEqual(problems([
            "   Compiling demo v0.1.0 (/repo)",
            "error[E0425]: cannot find value `quantity` in this scope",
            " --> src/main.rs:2:5",
            "  |",
            "2 |     quantity * price",
            "  |     ^^^^^^^^ not found in this scope",
            "warning: unused variable: `x`",
            " --> src/main.rs:4:9",
            "error: could not compile `demo` (bin \"demo\") due to 1 previous error",
        ], files: ["src/main.rs"]), [
            "error src/main.rs:2:5 cannot find value `quantity` in this scope",
            "warning src/main.rs:4:9 unused variable: `x`",
        ])
    }

    func testPythonTracebackPointsAtTheLastFrameInTheProject() {
        XCTAssertEqual(problems([
            "Traceback (most recent call last):",
            #"  File "/repo/scripts/seed_db.py", line 11, in <module>"#,
            "    main()",
            #"  File "/repo/scripts/seed_db.py", line 9, in main"#,
            "    total = orders / 0",
            "            ~~~~~~~^~~",
            #"  File "/usr/lib/python3.12/json/__init__.py", line 3, in dumps"#,
            "ZeroDivisionError: division by zero",
        ], files: ["scripts/seed_db.py"]), ["error scripts/seed_db.py:9:- ZeroDivisionError: division by zero"])
        // A syntax error has no "Traceback" line, and a script's own message is not a problem.
        XCTAssertEqual(problems([
            #"  File "/repo/scripts/seed_db.py", line 3"#,
            "    print(",
            "         ^",
            "SyntaxError: '(' was never closed",
            "seeded 20 orders",
        ], files: ["scripts/seed_db.py"]), ["error scripts/seed_db.py:3:- SyntaxError: '(' was never closed"])
    }

    func testPytestSaysWhatFailed() {
        XCTAssertEqual(problems([
            "tests/test_seed.py F                                                     [100%]",
            "______________________________ test_placeholder _______________________________",
            "    def test_placeholder():",
            ">       assert 1 + 2 == 2",
            "E       assert 3 == 2",
            "",
            "tests/test_seed.py:5: AssertionError",
            "FAILED tests/test_seed.py::test_placeholder - assert 3 == 2",
        ], files: ["tests/test_seed.py"]), ["error tests/test_seed.py:5:- AssertionError: assert 3 == 2"])
    }

    func testNodeAndJestTakeTheFirstFrameInTheProject() {
        XCTAssertEqual(problems([
            "/repo/src/index.js:3",
            "console.log(lineTotal(2.5, 4));",
            "        ^",
            "",
            "TypeError: lineTotal is not a function",
            "    at Object.<anonymous> (/repo/node_modules/lib/index.js:1:1)",
            "    at Object.<anonymous> (/repo/src/index.js:3:9)",
            "    at Module._compile (node:internal/modules/cjs/loader:1554:14)",
        ], files: ["src/index.js", "node_modules/lib/index.js"]), ["error src/index.js:3:9 TypeError: lineTotal is not a function"])
        XCTAssertEqual(problems([
            "  ● Cart › sums lines",
            "",
            "    expect(received).toBe(expected) // Object.is equality",
            "",
            "      at Object.<anonymous> (src/cart.test.ts:12:5)",
        ], files: ["src/cart.test.ts"]), ["error src/cart.test.ts:12:5 Cart › sums lines"])
    }

    func testXcodeSwiftTestingKotlinAndESLint() {
        XCTAssertEqual(problems([
            "/repo/Tests/CartTests.swift:12: error: -[CartTests testTotal] : XCTAssertEqual failed: (\"3\") is not equal to (\"2\")",
            "✘ Test sums() recorded an issue at CartTests.swift:20:5: Expectation failed: total == 2",
            "[4/9] Compiling Totals Totals.swift Tests/CartTests.swift:30:1: warning: var never mutated",
            "e: file:///repo/Tests/Main.kt:4:7 Unresolved reference: foo",
        ], files: ["Tests/CartTests.swift", "CartTests.swift", "Tests/Main.kt"]), [
            "error Tests/CartTests.swift:12:- -[CartTests testTotal] : XCTAssertEqual failed: (\"3\") is not equal to (\"2\")",
            "error CartTests.swift:20:5 Expectation failed: total == 2",
            "warning Tests/CartTests.swift:30:1 var never mutated",
            "error Tests/Main.kt:4:7 Unresolved reference: foo",
        ])
        XCTAssertEqual(problems([
            "/repo/src/index.js",
            "  1:8   error    'fs' is defined but never used  no-unused-vars",
            "  3:1   warning  Unexpected console statement    no-console",
            "",
            "✖ 2 problems (1 error, 1 warning)",
        ], files: ["src/index.js"]), [
            "error src/index.js:1:8 'fs' is defined but never used",
            "warning src/index.js:3:1 Unexpected console statement",
        ])
    }

    func testLinksAreOnlyFilesThatExist() {
        let resolver = PathResolver(bases: ["/repo"]) { $0 == "/repo/src/cart.ts" }
        var scanner = OutputScanner(resolve: resolver.resolve)
        // "e.g." could name a file; with none there, it is not a link.
        let line = scanner.scan("src/cart.ts:12:5 and src/gone.ts:1, e.g. http://localhost:8000")
        XCTAssertEqual(line.links.map(\.path), ["/repo/src/cart.ts"])
        XCTAssertEqual(line.links.first?.range, NSRange(location: 0, length: 16))
    }

    func testMessagesAreOneLineAndShort() {
        XCTAssertEqual(OutputScanner.tidy("  a\tb   c "), "a b c")
        XCTAssertEqual(OutputScanner.tidy(String(repeating: "x", count: 500)).count, OutputScanner.messageLimit)
    }

    // MARK: Problems per run configuration

    func testRunningAConfigurationAgainStartsItsProblemsOver() {
        let first = UUID(), second = UUID(), other = UUID()
        let error = Diagnostic(path: "/repo/src/cart.ts", line: 12, column: 5, severity: .error, message: "bad")
        let warning = Diagnostic(path: "/repo/src/cart.ts", line: 3, column: nil, severity: .warning, message: "unused")
        var list = RunProblemList()
        list.start(configuration: "build", title: "build.sh", run: first)
        XCTAssertTrue(list.add([error, warning, error], run: first))
        XCTAssertFalse(list.add([error], run: first), "the same problem counts once")
        XCTAssertEqual(list.groups.first?.summary, "1 error, 1 warning")
        list.start(configuration: "lint", title: "lint.sh", run: other)
        list.add([error], run: other)
        XCTAssertEqual(list.problems(in: "/repo/src/cart.ts"), [warning, error], "by line, and once across groups")
        list.start(configuration: "build", title: "build.sh", run: second)
        XCTAssertEqual(list.groups.map(\.title), ["build.sh", "lint.sh"])
        XCTAssertEqual(list.groups.first?.summary, "No problems")
        XCTAssertFalse(list.add([warning], run: first), "the old run's output goes nowhere")
        XCTAssertEqual(list.problems(in: "/repo/src/cart.ts"), [error])
        XCTAssertTrue(list.problems(in: "/repo/other.ts").isEmpty)
    }

    func testProblemSpans() {
        let text = "let a = 1\n    total = price * qty;\n\n  \n" as NSString
        let starts = LineIndex(text as String).starts
        func span(_ line: Int, _ column: Int?) -> String? {
            ProblemSpan.range(line: line, column: column, starts: starts, in: text).map { text.substring(with: $0) }
        }
        XCTAssertEqual(span(2, 13), "price", "the word at the column")
        XCTAssertEqual(span(2, 19), "*", "punctuation: one character")
        XCTAssertEqual(span(2, nil), "total = price * qty;", "the line less its indentation")
        XCTAssertEqual(span(2, 80), "total = price * qty;", "a column past the end: the line")
        XCTAssertEqual(span(3, nil), "\n", "an empty line keeps its break")
        XCTAssertEqual(span(4, nil), "  \n", "only spaces: the whole line")
        XCTAssertEqual(span(4, 1), " ", "a column on a space: that space")
        XCTAssertNil(span(9, nil), "no such line")
        XCTAssertNil(span(0, nil))
    }

    func testNextAndPreviousProblemGoRound() {
        let places = [10, 40, 90]
        XCTAssertEqual(RunProblemList.next(after: 0, in: places, forward: true), 10)
        XCTAssertEqual(RunProblemList.next(after: 10, in: places, forward: true), 40)
        XCTAssertEqual(RunProblemList.next(after: 95, in: places, forward: true), 10)
        XCTAssertEqual(RunProblemList.next(after: 40, in: places, forward: false), 10)
        XCTAssertEqual(RunProblemList.next(after: 5, in: places, forward: false), 90)
        XCTAssertNil(RunProblemList.next(after: 5, in: [], forward: true))
    }
}
