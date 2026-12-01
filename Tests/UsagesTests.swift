import XCTest

final class UsagesTests: XCTestCase {
    func testArgumentsSearchWholeWordsExactly() {
        let arguments = Usages.arguments(for: "lineTotal", skipping: ["node_modules"])
        XCTAssertTrue(arguments.contains("-w"))
        XCTAssertTrue(arguments.contains("-F"))
        XCTAssertFalse(arguments.contains("-i"), "names are matched in their own case")
        XCTAssertTrue(arguments.contains(":(exclude,glob)**/node_modules/**"))
    }

    func testColumnsAreWholeIdentifiers() {
        XCTAssertEqual(Usages.columns(of: "total", in: "let total = subtotal + total_tax + total"), [4, 35])
        XCTAssertEqual(Usages.columns(of: "x", in: "$x + x"), [5], "a JavaScript $x is another name")
        XCTAssertEqual(Usages.columns(of: "é", in: "aé é"), [3])
    }

    func testGroupsPutDeclarationsFirstThenTheFileBeingRead() {
        let hits = [
            GrepHit(path: "src/api.ts", line: 1, text: "import { lineTotal } from \"./cart\";"),
            GrepHit(path: "src/api.ts", line: 9, text: "  return lineTotal(1, 2);"),
            GrepHit(path: "src/big.ts", line: 4, text: "  lineTotal(line.price, line.quantity)"),
            GrepHit(path: "src/cart.ts", line: 3, text: "  // lineTotal rounds"),
            GrepHit(path: "src/cart.ts", line: 1, text: "export function lineTotal(price: number) {"),
            GrepHit(path: "src/components/Cart.tsx", line: 4, text: "sum + lineTotal(item.price)"),
            GrepHit(path: "src/zz.ts", line: 2, text: "lineTotals()"),
        ]
        let definitions = [SymbolHit(path: "src/cart.ts", symbol: CodeSymbol(name: "lineTotal", kind: .function, line: 1, column: 16), language: .script)]
        let groups = Usages.group(hits, word: "lineTotal", definitions: definitions, current: "src/components/Cart.tsx")
        XCTAssertEqual(groups.map(\.path), ["src/cart.ts", "src/components/Cart.tsx", "src/api.ts", "src/big.ts"],
                       "the declaring file, the file being read, then by path; a longer name is not a use")
        XCTAssertEqual(groups[0].hits.map(\.line), [1, 3])
        XCTAssertTrue(groups[0].hits[0].isDefinition)
        XCTAssertFalse(groups[0].hits[1].isDefinition)
        XCTAssertEqual(groups[0].hits[0].column, 16)
    }

    func testSearchInAGitRepo() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("usages-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createDirectory(at: root.appendingPathComponent("src"), withIntermediateDirectories: true)
        try "export function lineTotal() {}\n".write(to: root.appendingPathComponent("src/cart.ts"), atomically: true, encoding: .utf8)
        try "lineTotal();\nlineTotals();\n".write(to: root.appendingPathComponent("src/use.ts"), atomically: true, encoding: .utf8)
        guard Subprocess.run(["git", "init", "-q"], in: root).status == 0 else { throw XCTSkip("git is not available") }
        let definitions = [SymbolHit(path: "src/cart.ts", symbol: CodeSymbol(name: "lineTotal", kind: .function, line: 1, column: 16), language: .script)]
        let report = Usages.search("lineTotal", in: root, skipping: [], definitions: definitions, current: nil)
        XCTAssertFalse(report.failed)
        XCTAssertEqual(report.count, 2)
        XCTAssertEqual(report.groups.first?.path, "src/cart.ts")
        XCTAssertEqual(report.hits.map(\.line), [1, 1])
        let none = Usages.search("nothingNamedThis", in: root, skipping: [], definitions: [], current: nil)
        XCTAssertFalse(none.failed, "no matches is not a failure")
        XCTAssertEqual(none.count, 0)
    }

    // MARK: Words under the caret

    func testIdentifierAtOffset() {
        let text = "let total = lineTotal(a, 42)" as NSString
        XCTAssertEqual(CodeWords.identifier(at: 13, in: text).map(text.substring), "lineTotal")
        XCTAssertEqual(CodeWords.identifier(at: 21, in: text).map(text.substring), "lineTotal", "right after the word counts")
        XCTAssertEqual(CodeWords.identifier(at: 4, in: text).map(text.substring), "total")
        XCTAssertNil(CodeWords.identifier(at: 26, in: text), "a number is not a name")
        XCTAssertNil(CodeWords.identifier(at: 10, in: text), "punctuation and space")
        XCTAssertNil(CodeWords.identifier(at: 0, in: "" as NSString))
        XCTAssertTrue(CodeWords.isKeyword("func"))
        XCTAssertFalse(CodeWords.isKeyword("type"), "often a name")
    }

    // MARK: History

    func testRememberLeavesAStepForBackWithinOneFile() {
        var state = ReaderState()
        state.open(.file, path: "/r/a.ts", keep: true)
        state.setTopLine(10)
        state.remember() // go to definition, a few lines down: not far enough for `jump` alone to count
        state.jump(to: 14)
        XCTAssertTrue(state.canGoBack)
        XCTAssertEqual(state.goBack()?.line, 10)
        state.remember()
        state.remember()
        XCTAssertFalse(state.canGoForward, "a new step clears Forward")
        XCTAssertEqual(state.goBack()?.line, nil, "the same place is one step, not two")
    }

    // MARK: Recent places and files

    func testRecentPlacesMergeNearbyLines() {
        var places = RecentPlaces()
        let t = Date(timeIntervalSince1970: 0)
        places.note(path: "/r/a.ts", line: 10, edited: false, at: t)
        places.note(path: "/r/a.ts", line: 14, edited: true, at: t)
        places.note(path: "/r/b.ts", line: 3, edited: false, at: t)
        places.note(path: "/r/a.ts", line: 80, edited: false, at: t)
        XCTAssertEqual(places.places.map { "\(($0.path as NSString).lastPathComponent):\($0.line)\($0.edited ? "*" : "")" }, ["a.ts:80", "b.ts:3", "a.ts:14*"])
        XCTAssertEqual(places.list(editedOnly: true).map(\.line), [14])
        XCTAssertEqual(places.list(excluding: ("/r/a.ts", 82)).map(\.line), [3, 14], "where the caret is now is not a place you were")
        for line in 0..<100 { places.note(path: "/r/c.ts", line: line * 100, edited: false, at: t.addingTimeInterval(Double(line) * 2)) }
        XCTAssertEqual(places.places.count, RecentPlaces.limit)
    }

    func testAPlaceOnlyPassedThroughMoves() {
        var places = RecentPlaces()
        let t = Date(timeIntervalSince1970: 0)
        places.note(path: "/r/a.ts", line: 40, edited: false, at: t)
        // The next file opens at its top and the caret goes to line 120 a moment later.
        places.note(path: "/r/big.ts", line: 1, edited: false, at: t.addingTimeInterval(5))
        places.note(path: "/r/big.ts", line: 120, edited: false, at: t.addingTimeInterval(5.2))
        XCTAssertEqual(places.places.map(\.line), [120, 40])
        // Rested there, then went elsewhere in the file: both stay.
        places.note(path: "/r/big.ts", line: 300, edited: false, at: t.addingTimeInterval(20))
        XCTAssertEqual(places.places.map(\.line), [300, 120, 40])
    }

    func testRecentFilesComeFromThePaletteThenOpenTabs() {
        let ids = ["command:Go/Back", "file:/r/src/cart.ts", "file:/other/x.ts", "file:/r/gone.ts", "file:/r/README.md"]
        let paths = RecentFiles.paths(recent: ids, root: "/r", openTabs: ["/r/src/api.ts", "/r/src/cart.ts"], exists: { $0 != "/r/gone.ts" })
        XCTAssertEqual(paths, ["/r/src/cart.ts", "/r/README.md", "/r/src/api.ts"])
        XCTAssertEqual(RecentFiles.initialSelection(paths, front: "/r/src/cart.ts"), 1, "⌘E Return goes back to the file before")
        XCTAssertEqual(RecentFiles.initialSelection(paths, front: "/r/src/api.ts"), 0)
        XCTAssertNil(RecentFiles.initialSelection([], front: nil))
    }
}
