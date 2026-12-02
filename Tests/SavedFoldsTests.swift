import XCTest

/// Folds kept between launches: the same text gets them back as they were; a text that changed gets back the ones
/// still found with confidence by their lines, and no fold lands on the wrong region.
final class SavedFoldsTests: XCTestCase {
    // MARK: Helpers

    private func regions(_ text: String, _ language: SyntaxLanguage? = .swift) -> [FoldRegion] {
        FoldRegions.find(in: text as NSString, language: language)
    }

    /// Keeps the folds of the regions starting on these lines (from 1) of `before`.
    private func keep(_ before: String, folding lines: [Int], _ language: SyntaxLanguage? = .swift) -> SavedFolds {
        let all = regions(before, language)
        let folded = all.filter { lines.contains($0.startLine + 1) }
        XCTAssertEqual(folded.count, lines.count, "every line given starts a region")
        return FoldMemory.save(folded: folded, regions: all, in: before as NSString)!
    }

    /// The lines (from 1) folded in `after` once the folds kept in `before` come back.
    private func carried(_ before: String, folding lines: [Int], into after: String, _ language: SyntaxLanguage? = .swift) -> [Int] {
        let saved = keep(before, folding: lines, language)
        let found = regions(after, language)
        return FoldMemory.restore(saved.folds, regions: found, in: after as NSString).map { found[$0].startLine + 1 }
    }

    private let swift = """
    import Foundation

    /// The basket.
    struct Cart {
        var lines: [Line] = []

        func total() -> Double {
            lines.reduce(0) { $0 + $1.price }
        }

        func count() -> Int {
            lines.count
        }
    }

    enum Rounding {
        case up, down
    }
    """

    // MARK: The same text

    func testTheSameTextGetsEveryFoldBackAsItWas() {
        let saved = keep(swift, folding: [7, 16])
        XCTAssertEqual(saved.folds.map(\.region.startLine), [6, 15])
        XCTAssertEqual(saved.folds.map(\.header), ["func total() -> Double {", "enum Rounding {"])
        XCTAssertEqual(saved.folds.map(\.before), ["var lines: [Line] = []", "}"], "blank lines are passed over")
        XCTAssertEqual(saved.folds.map(\.first), ["lines.reduce(0) { $0 + $1.price }", "case up, down"])
        XCTAssertEqual(saved.length, (swift as NSString).length)
        XCTAssertEqual(saved.fingerprint, FoldMemory.fingerprint(swift as NSString))
        // The editor puts these back as they are, without finding the regions first.
        let regions = saved.folds.map(\.region)
        var state = FoldState(regions: regions, folded: regions)
        XCTAssertEqual(state.outermost.count, 2)
        XCTAssertEqual(state.unfoldAll().count, 2)
        // And found again by their lines, they are the same regions.
        XCTAssertEqual(carried(swift, folding: [7, 16], into: swift), [7, 16])
    }

    func testTheFingerprintTellsTextsApart() {
        XCTAssertEqual(FoldMemory.fingerprint("a {\n}\n"), FoldMemory.fingerprint("a {\n}\n"))
        XCTAssertNotEqual(FoldMemory.fingerprint("a {\n}\n"), FoldMemory.fingerprint("a {\n }\n"))
        XCTAssertEqual(FoldMemory.fingerprint("").count, 32)
    }

    // MARK: A text that changed

    func testLinesAddedAboveMoveTheFolds() {
        let edited = "// a header comment\n// over three\n// lines\n" + swift
        XCTAssertEqual(carried(swift, folding: [7, 16], into: edited), [10, 19])
        // And lines taken away, between them.
        let shorter = swift.replacingOccurrences(of: "    func count() -> Int {\n        lines.count\n    }\n", with: "")
        XCTAssertEqual(carried(swift, folding: [7, 16], into: shorter), [7, 13])
    }

    func testAFoldWhoseFirstLineChangedStaysOpen() {
        let renamed = swift.replacingOccurrences(of: "func total() -> Double {", with: "func sum() -> Double {")
        XCTAssertEqual(carried(swift, folding: [7, 16], into: renamed), [16], "total() became sum(): its fold is dropped, Rounding's stays")
    }

    func testARegionThatIsGoneIsNotFoldedElsewhere() {
        // Folded on lines 1 (`b`) and 4 (`c`); then two lines came in at the top and `c` was renamed `d`.
        let before = "b {\n  2\n}\nc {\n  3\n}\n"
        let after = "// new\n// new\na {\n  1\n}\nb {\n  2\n}\nd {\n  3\n}\n"
        XCTAssertEqual(carried(before, folding: [1, 4], into: after), [6], "b moved down and still folds; c is gone, and d is not taken for it")
        // Nor is a block in the same place whose first line reads the same but whose other two do not: `if ok {` in
        // `b`, where the folded one was in `a`.
        let two = "func a() {\n    if ok {\n        one()\n    }\n}\n"
        let moved = "func b() {\n    if ok {\n        two()\n    }\n}\n" + String(repeating: "// filler\n", count: 20) + "func a() {\n}\n"
        XCTAssertEqual(carried(two, folding: [2], into: moved), [], "only its first line is the same")
    }

    func testAnEditInsideKeepsItsFoldWhenTheBlockIsNearby() {
        // The block's first line inside changed and a line came in above: its first line and the line above still agree.
        let edited = swift.replacingOccurrences(of: "lines.reduce(0) { $0 + $1.price }", with: "lines.map(\\.price).reduce(0, +)")
            .replacingOccurrences(of: "import Foundation\n", with: "import Foundation\nimport Combine\n")
        XCTAssertEqual(carried(swift, folding: [7], into: edited), [8])
    }

    func testTheFirstLineAloneIsNotEnough() {
        // `if ok {` with both its other lines changed, in the same place: perhaps the same block rewritten, perhaps
        // another; it stays open.
        let before = "x()\nif ok {\n    a()\n}\n"
        XCTAssertEqual(carried(before, folding: [2], into: "y()\nif ok {\n    b()\n}\n"), [])
        XCTAssertEqual(carried(before, folding: [2], into: "x()\nif ok {\n    b()\n}\n"), [2], "with the line above it as it was, it folds")
    }

    func testAFarMoveNeedsAllThreeLinesOrAFirstLineNoOtherHas() {
        let before = "x()\nif ok {\n    a()\n}\nif ok {\n    c()\n}\n"
        let far = String(repeating: "z()\n", count: 300)
        // The first block's body changed and 300 lines came in above it; the other `if ok {` still starts a block.
        let after = far + "x()\nif ok {\n    b()\n}\nif ok {\n    c()\n}\n"
        XCTAssertEqual(carried(before, folding: [2], into: after), [], "two lines of three, too far from where it was")
        // Without the other block, its first line is the only one of its kind in the file.
        XCTAssertEqual(carried("x()\nif ok {\n    a()\n}\n", folding: [2], into: far + "x()\nif ok {\n    b()\n}\n"), [302])
    }

    /// `x()` and a block, three times: copies alike in all three lines.
    private let copies = String(repeating: "x()\nif a {\n    b()\n}\n", count: 3)

    func testCopiesAreToldApartByTheirOrder() {
        XCTAssertEqual(regions(copies).map { $0.startLine + 1 }, [2, 6, 10])
        // The second copy is folded; four lines come in at the top, so the first copy is now where the second was.
        let after = "a()\nb()\nc()\nd()\n" + copies
        XCTAssertEqual(carried(copies, folding: [6], into: after), [10], "still the second copy, not the one in its old place")
    }

    func testACopyGoneLeavesTheNearestToWhereItWasExpected() {
        // Two folds: a function found surely, and the third copy. Then twenty lines come in at the top and the first
        // copy goes: three copies are two, so order no longer tells them apart, and the copy nearest to where the sure
        // fold says it moved to (twenty lines down) is taken: the last, not the one nearer its old place.
        let head = "func head() {\n    y()\n}\n"
        XCTAssertEqual(regions(head + copies).map { $0.startLine + 1 }, [1, 5, 9, 13])
        let after = String(repeating: "\n", count: 20) + head + String(repeating: "x()\nif a {\n    b()\n}\n", count: 2)
        XCTAssertEqual(regions(after).map { $0.startLine + 1 }, [21, 25, 29])
        XCTAssertEqual(carried(head + copies, folding: [1, 13], into: after), [21, 29])
    }

    func testAGuessBetweenTwoEquallyNearCopiesStaysOpen() {
        // The second copy is folded; then it goes, and lines come in so that the two left are as near as each other
        // to where it was.
        let after = "x()\nif a {\n    b()\n}\n" + String(repeating: "x()\n", count: 5) + "if a {\n    b()\n}\n"
        XCTAssertEqual(regions(after).map { $0.startLine }, [1, 9])
        XCTAssertEqual(carried(copies, folding: [6], into: after), [])
    }

    func testFoldsInsideFoldsComeBack() {
        let edited = "// moved\n" + swift
        let saved = keep(swift, folding: [4, 7, 11])
        let found = regions(edited)
        var state = FoldState(regions: found)
        let chosen = FoldMemory.restore(saved.folds, regions: found, in: edited as NSString).map { found[$0] }
        _ = state.restore(chosen)
        XCTAssertEqual(state.folded.map { $0.startLine + 1 }, [5, 8, 12])
        XCTAssertEqual(state.outermost.map { $0.startLine + 1 }, [5], "the struct's fold hides the two inside it, still folded")
    }

    func testAMarkdownSectionFollowsItsHeadingFarDown() {
        let before = "# Guide\n\n## Usage\n\nRun it.\n\n## Notes\n\nNone.\n"
        let after = String(repeating: "Preface.\n\n", count: 300) + before.replacingOccurrences(of: "None.", with: "Many.")
        XCTAssertEqual(carried(before, folding: [3, 7], into: after, .markdown), [603, 607])
    }

    func testAnotherKindOfRegionIsNotTaken() {
        var saved = keep(swift, folding: [7])
        saved.folds[0].region.kind = .indentation
        let found = regions(swift)
        XCTAssertEqual(FoldMemory.restore(saved.folds, regions: found, in: swift as NSString), [])
    }

    func testPastTheLimitTheOutermostFoldsAreKept() {
        let function = "func f() {\n    if a {\n        b()\n    }\n}\n"
        let text = String(repeating: function, count: 600)
        let all = regions(text)
        XCTAssertEqual(all.count, 1_200)
        let saved = FoldMemory.save(folded: all, regions: all, in: text as NSString)!
        XCTAssertEqual(saved.folds.count, FoldMemory.foldLimit)
        XCTAssertEqual(saved.folds.filter { $0.region.level == 1 }.count, 600, "every function, and 400 of the blocks inside them")
        XCTAssertEqual(saved.folds.map(\.region.hidden.location), saved.folds.map(\.region.hidden.location).sorted())
        XCTAssertEqual(saved.folds[1].occurrence, 0)
        XCTAssertEqual(saved.folds[1].occurrences, 600, "the 600 copies of `if a {` are told apart by their order")
    }

    func testNothingFoldedKeepsNothing() {
        XCTAssertNil(FoldMemory.save(folded: [], regions: regions(swift), in: swift as NSString))
    }

    // MARK: Where they are kept

    private func folds(saved: TimeInterval) -> SavedFolds {
        var folds = keep(swift, folding: [7])
        folds.saved = Date(timeIntervalSinceReferenceDate: saved)
        return folds
    }

    func testTheBookKeepsTheFilesFoldedLatest() {
        var book = FoldBook()
        XCTAssertTrue(book.set("/r/a", folds(saved: 1), limit: 3))
        XCTAssertTrue(book.set("/r/b", folds(saved: 2), limit: 3))
        XCTAssertTrue(book.set("/r/c", folds(saved: 3), limit: 3))
        XCTAssertFalse(book.set("/r/c", folds(saved: 3), limit: 3), "the same again changes nothing")
        XCTAssertTrue(book.set("/r/a", folds(saved: 4), limit: 3), "a is folded again: now the latest")
        XCTAssertTrue(book.set("/r/d", folds(saved: 5), limit: 3))
        XCTAssertEqual(book.files.keys.sorted(), ["/r/a", "/r/c", "/r/d"], "b, kept longest ago, went")
        var empty = folds(saved: 6)
        empty.folds = []
        XCTAssertTrue(book.set("/r/a", empty, limit: 3))
        XCTAssertTrue(book.set("/r/c", nil, limit: 3))
        XCTAssertEqual(book.files.keys.sorted(), ["/r/d"], "nothing folded is nothing to keep")
        XCTAssertFalse(book.set("/r/x", nil, limit: 3))
    }

    func testTheStoreWritesTheBookAndReadsItBack() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("folds-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let url = folder.appendingPathComponent("folds.json")
        let store = FoldStore(url: url, writeDelay: 60)
        XCTAssertNil(store.folds(for: "/r/a"))
        let kept = folds(saved: 100) // whole seconds: the file keeps dates to the second
        store.update("/r/a") { kept }
        XCTAssertEqual(store.folds(for: "/r/a"), kept, "asked for at once, they wait for being worked out")
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.path), "written a moment later, not at once")
        store.flush()
        XCTAssertEqual(FoldStore(url: url).folds(for: "/r/a"), kept)
        store.update("/r/a") { nil }
        store.flush()
        XCTAssertEqual(FoldStore(url: url).fileCount, 0)
    }
}
