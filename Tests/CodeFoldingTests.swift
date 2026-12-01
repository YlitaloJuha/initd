import XCTest

/// Code folding's rules: which regions a file has (brackets, indentation, markdown, region markers), and how the
/// folded ones follow edits, carets and the commands.
final class CodeFoldingTests: XCTestCase {
    // MARK: Helpers

    /// Each region as `first-last kind placeholder` (lines from 1), in order.
    private func regions(_ text: String, _ language: SyntaxLanguage?) -> [String] {
        FoldRegions.find(in: text as NSString, language: language).map { "\($0.startLine + 1)-\($0.endLine + 1) \($0.kind.rawValue) \($0.placeholder)" }
    }

    /// The text as shown with these regions folded: each fold's hidden text replaced by its placeholder.
    private func shown(_ text: String, _ state: FoldState) -> String {
        let out = NSMutableString(string: text)
        for fold in state.outermost.reversed() { out.replaceCharacters(in: fold.hidden, with: fold.placeholder) }
        return out as String
    }

    private func state(_ text: String, _ language: SyntaxLanguage?) -> FoldState {
        FoldState(regions: FoldRegions.find(in: text as NSString, language: language))
    }

    // MARK: Brackets

    private let typescript = """
    export function total(lines: Line[]): number {
      const net = lines.reduce((sum, line) => {
        return sum + line.price;
      }, 0);
      if (net > 0) {
        log("{ not a block");
      } else {
        // a } in a comment
      }
      return net;
    }
    const empty = {};
    """

    func testBracketsSpanningLinesAreRegions() {
        XCTAssertEqual(regions(typescript, .typescript), [
            "1-11 brackets {…}",
            "2-4 brackets {…}",
            "5-7 brackets {…}",
            "7-9 brackets {…}",
        ])
    }

    func testAFoldedBlockShowsItsFirstLineAndThePlaceholder() {
        var folds = state(typescript, .typescript)
        _ = folds.fold(folds.regions[2])
        _ = folds.fold(folds.regions[3])
        XCTAssertEqual(shown(typescript, folds).components(separatedBy: "\n")[4], "  if (net > 0) {…} else {…}")
        // The whole function: what it holds stays folded inside it.
        _ = folds.fold(folds.regions[0])
        XCTAssertEqual(shown(typescript, folds), "export function total(lines: Line[]): number {…}\nconst empty = {};")
        XCTAssertEqual(folds.outermost.count, 1)
        _ = folds.unfold(folds.regions[0].hidden)
        XCTAssertEqual(folds.outermost.count, 2, "the inner folds come back into view, still folded")
    }

    func testOneRegionPerLineTheInnerOfTwoThatEndTogether() {
        let text = "describe(\"cart\", () => {\n  it(\"adds\", () => {\n    expect(1).toBe(1);\n  });\n});\n"
        XCTAssertEqual(regions(text, .typescript), ["1-5 brackets {…}", "2-4 brackets {…}"])
        var folds = state(text, .typescript)
        _ = folds.foldAll()
        XCTAssertEqual(shown(text, folds), "describe(\"cart\", () => {…});\n")
    }

    func testAStrayCloserDoesNotShiftTheRest() {
        let text = "func a() {\n  x)\n}\nfunc b() {\n  y\n}\n"
        XCTAssertEqual(regions(text, .swift), ["1-3 brackets {…}", "4-6 brackets {…}"])
    }

    func testBlockCommentsAndDocstrings() {
        XCTAssertEqual(regions("/**\n * Totals.\n */\nlet a = 1\n", .swift), ["1-3 comment /**…*/"])
        XCTAssertEqual(regions("def f():\n    \"\"\"Says hello.\n\n    Twice.\n    \"\"\"\n    return 1\n", .python), [
            "1-6 indentation …", "2-5 comment \"\"\"…\"\"\"",
        ])
    }

    func testJSONAndCSS() {
        XCTAssertEqual(regions("{\n  \"a\": [\n    1\n  ],\n  \"b}\": 2\n}\n", .json), ["1-6 brackets {…}", "2-4 brackets […]"])
        XCTAssertEqual(regions(".cart {\n  color: red;\n}\n", .css), ["1-3 brackets {…}"])
    }

    // MARK: Indentation

    func testPythonByIndentationWithoutTrailingBlankLines() {
        let text = "class Cart:\n    def total(self):\n        return 1\n\n    def empty(self):\n        pass\n\n\nprint(Cart())\n"
        XCTAssertEqual(regions(text, .python), ["1-6 indentation …", "2-3 indentation …", "5-6 indentation …"])
        var folds = state(text, .python)
        _ = folds.fold(folds.regions[1])
        XCTAssertEqual(shown(text, folds), "class Cart:\n    def total(self):…\n\n    def empty(self):\n        pass\n\n\nprint(Cart())\n")
    }

    func testPythonBracketsReachFurtherThanIndentation() {
        let text = "values = [\n    1,\n    2,\n]\n"
        XCTAssertEqual(regions(text, .python), ["1-4 brackets […]"])
    }

    func testYAMLWithTabsAndCRLF() {
        let text = "server:\r\n  port: 8000\r\n  hosts:\r\n    - a\r\n    - b\r\nname: demo\r\n"
        XCTAssertEqual(regions(text, .yaml), ["1-5 indentation …", "3-5 indentation …"])
        var folds = state(text, .yaml)
        _ = folds.fold(folds.regions[0])
        XCTAssertEqual(shown(text, folds), "server:…\r\nname: demo\r\n")
    }

    // MARK: Markdown

    func testMarkdownHeadingsAndCodeBlocks() {
        let text = """
        ---
        title: # not a heading
        ---
        # Guide

        Intro.

        ## Seed data

        ```sh
        # not a heading either
        make seed
        ```

        ## Run it

        Steps.

        """
        XCTAssertEqual(regions(text, .markdown), [
            "4-17 heading …",
            "8-13 heading …",
            "10-13 fence …",
            "15-17 heading …",
        ])
    }

    // MARK: Region markers

    func testRegionMarkersNestAndMatchCaseInsensitively() {
        let text = "// #region Helpers\nlet a = 1\n// region Inner\nlet b = 2\n// endregion\n//#endregion\n// regional settings\n"
        XCTAssertEqual(regions(text, .typescript), ["1-6 marker …", "3-5 marker …"])
        XCTAssertEqual(regions("#region Setup\nx = 1\n#endregion\n", .python), ["1-3 marker …"])
        XCTAssertEqual(regions("// <editor-fold desc=\"Old\">\nint a;\n// </editor-fold>\n", .java), ["1-3 marker …"])
        XCTAssertEqual(regions("<!-- #region notes -->\ntext\n<!-- #endregion -->\n", .markdown), ["1-3 marker …"])
        // In markdown, `# Region` is a heading.
        XCTAssertEqual(regions("# Region notes\n\ntext\n", .markdown), ["1-3 heading …"])
    }

    func testLevels() {
        let found = FoldRegions.find(in: typescript as NSString, language: .typescript)
        XCTAssertEqual(found.map(\.level), [1, 2, 2, 2])
        var folds = FoldState(regions: found)
        _ = folds.foldLevel(2)
        XCTAssertEqual(folds.folded.count, 3)
        XCTAssertEqual(shown(typescript, folds).components(separatedBy: "\n").first, "export function total(lines: Line[]): number {")
        _ = folds.foldLevel(1)
        XCTAssertEqual(folds.outermost.count, 1)
    }

    func testNoRegionsInDiffs() {
        XCTAssertEqual(regions("@@ -1 +1 @@\n-{\n+{\n", .diff), [])
    }

    // MARK: Edits

    func testEditsMoveFoldsAndOpenTheOnesTheyTouch() {
        let text = "a {\n  b\n}\nc {\n  d\n}\n"
        var folds = state(text, .swift)
        _ = folds.foldAll()
        XCTAssertEqual(shown(text, folds), "a {…}\nc {…}\n")
        // Typing before a fold moves it; typing right after it leaves it whole.
        XCTAssertEqual(folds.edited(NSRange(location: 0, length: 2), changeInLength: 2), [])
        XCTAssertEqual(folds.outermost.map(\.hidden.location), [4, 14])
        XCTAssertEqual(folds.edited(NSRange(location: 11, length: 1), changeInLength: 1), [])
        XCTAssertEqual(folds.outermost.count, 2)
        // Deleting the closing brace of the second (Backspace just after its placeholder) opens it.
        let second = folds.outermost[1].hidden
        let opened = folds.edited(NSRange(location: NSMaxRange(second) - 1, length: 0), changeInLength: -1)
        XCTAssertEqual(opened, [NSRange(location: second.location, length: second.length - 1)])
        XCTAssertEqual(folds.outermost.count, 1)
    }

    func testFoldEditRules() {
        let range = NSRange(location: 10, length: 5)
        XCTAssertEqual(FoldEdit.moved(range, edited: NSRange(location: 10, length: 3), delta: 3), NSRange(location: 13, length: 5), "inserted just before")
        XCTAssertEqual(FoldEdit.moved(range, edited: NSRange(location: 15, length: 3), delta: 3), range, "inserted just after")
        XCTAssertNil(FoldEdit.moved(range, edited: NSRange(location: 12, length: 1), delta: 1), "inserted inside")
        XCTAssertNil(FoldEdit.moved(range, edited: NSRange(location: 10, length: 0), delta: -1), "the first character deleted")
        XCTAssertEqual(FoldEdit.moved(range, edited: NSRange(location: 9, length: 0), delta: -1), NSRange(location: 9, length: 5), "the one before it deleted")
        XCTAssertEqual(FoldEdit.moved(range, edited: NSRange(location: 8, length: 0), delta: -2), NSRange(location: 8, length: 5), "deleted before")
    }

    func testNewRegionsKeepTheFoldsThatAreStillThere() {
        let text = "a {\n  b\n}\nc {\n  d\n}\n"
        var folds = state(text, .swift)
        _ = folds.foldAll()
        let edited = "a {\n  b\n}\nc (\n  d\n}\n" // the second block's opener is gone
        XCTAssertEqual(folds.replaceRegions(FoldRegions.find(in: edited as NSString, language: .swift)), [NSRange(location: 12, length: 7)])
        XCTAssertEqual(folds.outermost.map(\.hidden), [NSRange(location: 2, length: 7)])
    }

    func testATabsFoldsComeBackByTheirFirstLinesAfterTheTextChanged() {
        // Folded on lines 4 (`b`) and 7 (`c`); then two lines came in at the top and `c` was renamed.
        let text = "// new\n// new\na {\n  1\n}\nb {\n  2\n}\nd {\n  3\n}\n" as NSString
        var folds = FoldState(regions: FoldRegions.find(in: text, language: .swift))
        let header: (FoldRegion) -> String = {
            text.substring(with: text.lineRange(for: NSRange(location: $0.lineStart, length: 0))).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        _ = folds.foldHeaders([3: "b {", 6: "c {"], header: header)
        XCTAssertEqual(folds.folded.map(\.startLine), [5], "b moved down two lines and still folds; c is gone, and d is not taken for it")
    }

    // MARK: Carets

    func testCaretsLandingInAFold() {
        let text = "a {\n  b\n}\nc\n"
        var folds = state(text, .swift)
        _ = folds.foldAll()
        let hidden = folds.outermost[0].hidden // 2..<9
        XCTAssertEqual(folds.landing(5, by: .key(forward: true)).location, NSMaxRange(hidden))
        XCTAssertEqual(folds.landing(5, by: .key(forward: false)).location, hidden.location)
        XCTAssertEqual(folds.landing(3, by: .pointer).location, hidden.location)
        XCTAssertEqual(folds.landing(8, by: .pointer).location, NSMaxRange(hidden))
        XCTAssertEqual(folds.landing(5, by: .jump).unfold, [hidden])
        XCTAssertEqual(folds.landing(hidden.location, by: .jump).unfold, [], "the place before a placeholder is in view")
        XCTAssertEqual(folds.landing(NSMaxRange(hidden), by: .jump).unfold, [], "so is the place after it")
        XCTAssertEqual(folds.reveal(5), [hidden])
        XCTAssertTrue(folds.isEmpty)
    }

    func testFoldAndUnfoldAtTheCaret() {
        var folds = state(typescript, .typescript)
        let text = typescript as NSString
        // On `return sum + line.price;`: the arrow function's block.
        let caret = text.range(of: "return sum").location
        XCTAssertEqual(folds.regionToFold(at: caret)?.startLine, 1)
        _ = folds.fold(folds.regionToFold(at: caret)!)
        // Again, from the line it folded onto: the function around it.
        XCTAssertEqual(folds.regionToFold(at: text.range(of: "const net").location)?.startLine, 0)
        XCTAssertEqual(folds.foldToUnfold(at: text.range(of: "const net").location)?.startLine, 1)
        XCTAssertNil(folds.foldToUnfold(at: text.range(of: "return net").location))
    }

    func testFindingRegionsInALargeFileIsQuick() {
        var lines: [String] = []
        for i in 0..<3_000 {
            lines += ["/** Batch \(i). */", "export function batch\(i)(lines: Line[]): number {", "  const net = lines.reduce((a, b) => a + b, 0);",
                      "  if (net > 1_000 && /bulk/i.test(\"x\")) {", "    console.log(`batch ${net}`);", "  }", "  return net;", "}", ""]
        }
        let text = lines.joined(separator: "\n") as NSString
        let start = Date()
        let found = FoldRegions.find(in: text, language: .typescript)
        let seconds = Date().timeIntervalSince(start)
        XCTAssertEqual(found.count, 6_000)
        XCTAssertLessThan(seconds, 1.0, "27,000 lines, tokenised and scanned, off the main thread")
    }
}
