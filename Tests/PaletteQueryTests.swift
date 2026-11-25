import XCTest

/// The ⌘K prefixes, and how a row asks the reader to open a file at a line or a heading.
final class PaletteQueryTests: XCTestCase {
    func testPlainTextSearchesEverything() {
        XCTAssertEqual(PaletteQuery.parse(""), .search(""))
        XCTAssertEqual(PaletteQuery.parse("  cart "), .search("cart"))
        XCTAssertEqual(PaletteQuery.parse("why is the cart total wrong?"), .search("why is the cart total wrong?"))
        // A colon or an at sign inside a sentence keeps it a search (and something to ask Claude).
        XCTAssertEqual(PaletteQuery.parse("explain this: totals"), .search("explain this: totals"))
        XCTAssertEqual(PaletteQuery.parse("mail tess@example.com"), .search("mail tess@example.com"))
        XCTAssertEqual(PaletteQuery.parse("see http://localhost/x"), .search("see http://localhost/x"))
    }

    func testPrefixesChooseAMode() {
        XCTAssertEqual(PaletteQuery.parse(">push"), .commands("push"))
        XCTAssertEqual(PaletteQuery.parse("> "), .commands(""))
        XCTAssertEqual(PaletteQuery.parse("#lineTotal"), .text("lineTotal"))
        XCTAssertEqual(PaletteQuery.parse("# two words"), .text("two words"))
        XCTAssertEqual(PaletteQuery.parse("@"), .symbols(file: nil, filter: ""))
        XCTAssertEqual(PaletteQuery.parse("@ run it"), .symbols(file: nil, filter: "run it"))
        XCTAssertEqual(PaletteQuery.parse(":42"), .line(file: nil, line: 42))
        XCTAssertEqual(PaletteQuery.parse(":"), .line(file: nil, line: nil))
        XCTAssertEqual(PaletteQuery.parse(":x"), .line(file: nil, line: nil))
        XCTAssertEqual(PaletteQuery.parse(":0"), .line(file: nil, line: nil))
    }

    func testAFileNameCanComeBeforeTheLineOrTheAt() {
        XCTAssertEqual(PaletteQuery.parse("cart:42"), .line(file: "cart", line: 42))
        XCTAssertEqual(PaletteQuery.parse("src/cart.ts:42:7"), .line(file: "src/cart.ts", line: 42))
        XCTAssertEqual(PaletteQuery.parse("cart:"), .line(file: "cart", line: nil))
        XCTAssertEqual(PaletteQuery.parse("readme@run"), .symbols(file: "readme", filter: "run"))
        XCTAssertEqual(PaletteQuery.parse("readme@"), .symbols(file: "readme", filter: ""))
        XCTAssertEqual(PaletteQuery.parse("cart:abc"), .search("cart:abc"))
    }

    func testModesHaveNames() {
        XCTAssertEqual(PaletteQuery.parse("x").mode, "search")
        XCTAssertEqual(PaletteQuery.parse(">").mode, "commands")
        XCTAssertEqual(PaletteQuery.parse(":1").mode, "line")
        XCTAssertEqual(PaletteQuery.parse("@").mode, "symbols")
        XCTAssertEqual(PaletteQuery.parse("#ab").mode, "text")
    }

    // MARK: The contract with the reader

    func testOpeningAtALineOrAHeadingUsesTheAgreedKeys() {
        XCTAssertNil(PaletteOpen.userInfo())
        let line = PaletteOpen.userInfo(line: 42)
        XCTAssertEqual(line?["line"] as? Int, 42)
        XCTAssertNil(line?["anchor"])
        let heading = PaletteOpen.userInfo(anchor: "run-it")
        XCTAssertEqual(heading?["anchor"] as? String, "run-it")
        XCTAssertNil(heading?["line"])
    }
}
