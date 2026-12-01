import XCTest

/// Everyday editing commands in the file editor: toggling comments, duplicating, deleting and moving lines,
/// brackets and quotes, and typing at several carets. Texts are written with their carets in them: `‸` is an empty
/// caret, `«` a selection's anchor and `»` its head (so `»ab«` is selected backwards).
final class CodeEditingTests: XCTestCase {
    // MARK: Helpers

    private func parse(_ marked: String) -> (text: NSString, carets: [Caret]) {
        var text = ""
        var carets: [Caret] = []
        var anchor: Int?
        var head: Int?
        var length = 0
        for scalar in marked.unicodeScalars {
            switch scalar {
            case "‸": carets.append(Caret(length))
            case "«":
                if let h = head { carets.append(Caret(anchor: length, head: h)); head = nil } else { anchor = length }
            case "»":
                if let a = anchor { carets.append(Caret(anchor: a, head: length)); anchor = nil } else { head = length }
            default:
                text.unicodeScalars.append(scalar)
                length += String(scalar).utf16.count
            }
        }
        return (text as NSString, MultiCaret.normalized(carets, primary: carets.count - 1).carets)
    }

    private func render(_ text: String, _ carets: [Caret]) -> String {
        var marks: [(Int, String)] = []
        for caret in carets {
            if caret.isEmpty { marks.append((caret.head, "‸")) } else {
                marks.append((caret.anchor, "«"))
                marks.append((caret.head, "»"))
            }
        }
        let out = NSMutableString(string: text)
        // From the end, so earlier offsets stay right; at one offset a head goes after an anchor.
        for (offset, mark) in marks.sorted(by: { $0.0 != $1.0 ? $0.0 > $1.0 : $0.1 == "«" }) { out.insert(mark, at: offset) }
        return out as String
    }

    private func run(_ marked: String, _ command: (NSString, [Caret]) -> EditResult?) -> String? {
        let (text, carets) = parse(marked)
        guard let result = command(text, carets) else { return nil }
        return render(result.applied(to: text), result.carets)
    }

    private func comment(_ marked: String, _ language: SyntaxLanguage?, fileName: String = "", indent: Int = 4) -> String? {
        run(marked) { text, carets in
            LineComments.toggle(in: text, carets: carets, primary: 0, tokens: { CommentTokens.at($0, in: text, language: language, fileName: fileName) }, tabWidth: 4, indentWidth: indent)
        }
    }

    private func type(_ string: String, _ marked: String, _ language: SyntaxLanguage? = .typescript, inString: Bool = false) -> String {
        run(marked) { text, carets in
            MultiCaret.typing(string, in: text, carets: carets, primary: 0, pairs: PairSet.of(language), inStringOrComment: { _ in inString })
        }!
    }

    // MARK: Edits and carets

    func testPositionsMoveThroughChanges() {
        let changes = [TextChange(range: NSRange(location: 2, length: 0), text: "xx"), TextChange(range: NSRange(location: 5, length: 3), text: "y")]
        XCTAssertEqual(TextChange.map(1, through: changes, after: true), 1)
        XCTAssertEqual(TextChange.map(2, through: changes, after: false), 2, "before an insertion at the same place")
        XCTAssertEqual(TextChange.map(2, through: changes, after: true), 4, "past an insertion at the same place")
        XCTAssertEqual(TextChange.map(6, through: changes, after: false), 7, "inside replaced text: its start")
        XCTAssertEqual(TextChange.map(6, through: changes, after: true), 8, "inside replaced text: the end of what replaced it")
        XCTAssertEqual(TextChange.map(9, through: changes, after: false), 9)
    }

    func testCaretsAreSortedAndOverlapsMerged() {
        let (carets, primary) = MultiCaret.normalized([Caret(5), Caret(1), Caret(5), Caret(anchor: 2, head: 4), Caret(3)], primary: 0)
        XCTAssertEqual(carets, [Caret(1), Caret(anchor: 2, head: 4), Caret(5)])
        XCTAssertEqual(primary, 2, "the primary follows its caret into the merged list")
        let touching = MultiCaret.normalized([Caret(NSRange(location: 0, length: 2)), Caret(NSRange(location: 2, length: 2))], primary: 1)
        XCTAssertEqual(touching.carets.count, 2, "selections that only touch stay apart")
    }

    func testManyChangesMergeIntoOneReplacementWithTheSameText() {
        let (text, carets) = parse("a‸b‸c‸d\ne‸f")
        let result = MultiCaret.typing("XY", in: text, carets: carets, primary: 0, pairs: nil)
        let merged = try! XCTUnwrap(result.merged(in: text))
        XCTAssertEqual(text.replacingCharacters(in: merged.range, with: merged.text), result.applied(to: text))
        XCTAssertEqual(merged.range, NSRange(location: 1, length: 5), "from the first change to the last")
    }

    // MARK: Toggle line comment

    func testALineIsCommentedAtItsIndentationAndTheCaretMovesWithIt() {
        XCTAssertEqual(comment("function f() {\n    ‸return 1;\n}", .typescript), "function f() {\n    // ‸return 1;\n}")
        XCTAssertEqual(comment("function f() {\n    // return‸ 1;\n}", .typescript), "function f() {\n    return‸ 1;\n}")
    }

    func testCommentsLineUpAtTheLeastIndentationAndSkipBlankLines() {
        let before = "«if (a) {\n    b();\n\n}\n»"
        XCTAssertEqual(comment(before, .typescript), "«// if (a) {\n//     b();\n\n// }\n»")
        XCTAssertEqual(comment("    «a\n        b\n    c»", .swift), "    «// a\n    //     b\n    // c»")
    }

    func testAllCommentedLinesAreUncommentedTakingOneSpace() {
        XCTAssertEqual(comment("«# a\n#b\n\n  #  c»", .python), "«a\nb\n\n   c»")
    }

    func testOneUncommentedLineMeansCommentThemAll() {
        XCTAssertEqual(comment("«-- a\nb»", .sql), "«-- -- a\n-- b»")
    }

    func testOnlyBlankLinesAreCommentedWithoutATrailingSpace() {
        XCTAssertEqual(comment("a\n  ‸\nb", .swift), "a\n  //‸\nb")
    }

    func testASelectionEndingAtALineStartLeavesThatLine() {
        XCTAssertEqual(comment("«a\nb\n»c", .ruby), "«# a\n# b\n»c")
    }

    func testTabsAreNotSplitWhenLiningUp() {
        XCTAssertEqual(comment("«\ta\n\t\tb»", .go, indent: 4), "«\t// a\n\t// \tb»")
    }

    func testBlockOnlyLanguagesWrapTheLinesInOneComment() {
        XCTAssertEqual(comment("a {\n  ‸color: red;\n}", .css), "a {\n  /* ‸color: red; */\n}")
        XCTAssertEqual(comment("a {\n  /* color: red; */‸\n}", .css), "a {\n  color: red;‸\n}")
        XCTAssertEqual(comment("«<p>one</p>\n<p>two</p>»", .html), "«<!-- <p>one</p>\n<p>two</p> -->»")
        XCTAssertEqual(comment("«<!-- <p>one</p> -->»", .markdown), "«<p>one</p>»")
    }

    func testEachCaretTogglesItsOwnLines() {
        XCTAssertEqual(comment("a‸\n// b‸\nc", .javascript), "// a‸\nb‸\nc")
    }

    func testTogglingTwiceGivesTheTextBack() {
        let original = "struct A {\n\tlet b = 1\n\n\t// note\n\tlet c = 2\n}\n"
        let carets = [Caret(NSRange(location: 0, length: (original as NSString).length))]
        let tokens: (Int) -> CommentTokens = { _ in CommentTokens.of(.swift) }
        let once = LineComments.toggle(in: original as NSString, carets: carets, primary: 0, tokens: tokens, tabWidth: 4, indentWidth: 4)!
        let commented = once.applied(to: original as NSString) as NSString
        let twice = LineComments.toggle(in: commented, carets: once.carets, primary: 0, tokens: tokens, tabWidth: 4, indentWidth: 4)!
        XCTAssertEqual(twice.applied(to: commented), original)
    }

    func testCommentTokensComeFromEachLanguage() {
        XCTAssertEqual(CommentTokens.of(.swift).line, "//")
        XCTAssertEqual(CommentTokens.of(.python).line, "#")
        XCTAssertEqual(CommentTokens.of(.lua).line, "--")
        XCTAssertEqual(CommentTokens.of(.structuredText).blockOpen, "(*")
        XCTAssertEqual(CommentTokens.of(.yaml).line, "#")
        XCTAssertEqual(CommentTokens.of(.ini, fileName: "php.ini").line, ";")
        XCTAssertEqual(CommentTokens.of(.ini, fileName: ".env").line, "#")
        XCTAssertNil(CommentTokens.of(.css).line)
        XCTAssertEqual(CommentTokens.of(.scss).line, "//")
        XCTAssertTrue(CommentTokens.of(nil).isEmpty)
        XCTAssertTrue(CommentTokens.of(.diff).isEmpty)
        XCTAssertNil(comment("plain ‸text", nil), "a file without comments: nothing to do")
    }

    func testTwinCATUsesStructuredTextInsideCDATAAndXMLOutside() {
        let file = "<POU>\n  <ST><![CDATA[a := 1;\n‸b := 2;]]></ST>\n‸</POU>"
        XCTAssertEqual(comment(file, .twincat), "<POU>\n  <ST><![CDATA[a := 1;\n// ‸b := 2;]]></ST>\n<!-- ‸</POU> -->")
    }

    // MARK: Duplicate, delete, move

    private func lines(_ marked: String, _ command: (NSString, [Caret]) -> EditResult?) -> String? { run(marked, command) }

    func testDuplicateCopiesTheLineBelowAndMovesOntoIt() {
        let duplicate: (NSString, [Caret]) -> EditResult? = { LineEdits.duplicate(in: $0, carets: $1, primary: 0, lineEnding: "\n") }
        XCTAssertEqual(lines("one\nt‸wo\nthree", duplicate), "one\ntwo\nt‸wo\nthree")
        XCTAssertEqual(lines("one\ntw‸o", duplicate), "one\ntwo\ntw‸o", "the last line, without a final break")
        XCTAssertEqual(lines("a «bc» d", duplicate), "a bc«bc» d", "a selection is copied after itself and the copy selected")
        XCTAssertEqual(lines("a‸b‸c\nd", duplicate), "abc\na‸b‸c\nd", "two carets on one line copy it once")
        XCTAssertEqual(lines("a\r\nb‸\r\n", { LineEdits.duplicate(in: $0, carets: $1, primary: 0, lineEnding: "\r\n") }), "a\r\nb\r\nb‸\r\n")
    }

    func testDeleteLineKeepsTheColumnOnTheLineThatMovesUp() {
        let delete: (NSString, [Caret]) -> EditResult? = { LineEdits.delete(in: $0, carets: $1, primary: 0, tabWidth: 4) }
        XCTAssertEqual(lines("one\ntw‸o\nthree", delete), "one\nth‸ree")
        XCTAssertEqual(lines("one\ntwo\nthr‸ee", delete), "one\ntwo‸", "the last line takes the break before it")
        XCTAssertEqual(lines("on‸ly", delete), "‸")
        XCTAssertEqual(lines("a\n«b\nc»\nd", delete), "a\nd‸", "the column of the selection's head")
        XCTAssertEqual(lines("a‸\nb\nc‸\nd", delete), "b‸\nd‸")
        XCTAssertEqual(lines("a\nb\n‸", delete), "a\n‸b", "the empty line after a final break")
    }

    func testMoveLinesSwapsWithTheNeighbourAndCarriesTheCarets() {
        let up: (NSString, [Caret]) -> EditResult? = { LineEdits.move(in: $0, carets: $1, primary: 0, up: true) }
        let down: (NSString, [Caret]) -> EditResult? = { LineEdits.move(in: $0, carets: $1, primary: 0, up: false) }
        XCTAssertEqual(lines("a\nb‸b\nc", up), "b‸b\na\nc")
        XCTAssertEqual(lines("a\nb‸b\nc", down), "a\nc\nb‸b")
        XCTAssertEqual(lines("a\nb‸", up), "b‸\na", "the last line has no break and none is added")
        XCTAssertEqual(lines("a‸\nb", down), "b\na‸")
        XCTAssertEqual(lines("x\n«a\nb»\ny", up), "«a\nb»\nx\ny")
        XCTAssertNil(lines("a‸\nb", up), "already at the top")
        XCTAssertNil(lines("a\nb‸", down), "already at the bottom")
        XCTAssertEqual(lines("a\nb\n‸", up), "a\n‸\nb", "the empty line after a final break moves too")
        XCTAssertEqual(lines("‸a\nb\n‸c\nd", down), "b\n‸a\nd\n‸c", "every caret's line moves")
    }

    func testIndentAndOutdentEveryTouchedLine() {
        let style = IndentStyle(usesTabs: false, width: 2)
        XCTAssertEqual(lines("«a\n\nb»", { LineEdits.shift(in: $0, carets: $1, primary: 0, inward: true, style: style) }), "«  a\n\n  b»")
        XCTAssertEqual(lines("  ‸a\n‸b", { LineEdits.shift(in: $0, carets: $1, primary: 0, inward: false, style: style) }), "‸a\n‸b")
    }

    // MARK: Brackets and quotes

    func testOpenersCloseBeforeTheLineEndOrAClosingCharacter() {
        XCTAssertEqual(type("(", "f‸"), "f(‸)")
        XCTAssertEqual(type("{", "if (a) ‸;"), "if (a) {‸};")
        XCTAssertEqual(type("[", "‸x"), "[‸x", "not right before a word")
    }

    func testClosersAreTypedOverWhenTheLineIsBalanced() {
        XCTAssertEqual(type(")", "f(‸)"), "f()‸")
        XCTAssertEqual(type(")", "f(g(‸)"), "f(g()‸)", "an opener still open: the closer is typed")
        XCTAssertEqual(type("]", "a‸"), "a]‸")
    }

    func testQuotesPairOutsideWordsAndStrings() {
        XCTAssertEqual(type("\"", "x = ‸"), "x = \"‸\"")
        XCTAssertEqual(type("\"", "x = \"ab‸\""), "x = \"ab\"‸", "the closing quote is typed over")
        XCTAssertEqual(type("'", "don‸"), "don'‸", "an apostrophe after a letter")
        XCTAssertEqual(type("\"", "x‸", inString: false), "x\"‸")
        XCTAssertEqual(type("\"", "// a ‸", inString: true), "// a \"‸", "inside a comment")
        XCTAssertEqual(type("'", "let s = ‸", .swift), "let s = '‸", "Swift has no single-quoted strings")
        XCTAssertEqual(type("`", "x = ‸"), "x = `‸`", "template strings")
    }

    func testOpenersWrapASelection() {
        XCTAssertEqual(type("(", "a «b c» d"), "a («b c») d")
        XCTAssertEqual(type("\"", "»word«"), "\"»word«\"")
        XCTAssertEqual(type(")", "«x»"), ")‸", "a closer replaces the selection")
    }

    func testBackspaceDeletesAnEmptyPair() {
        let backspace = { (marked: String) in
            self.run(marked) { MultiCaret.delete(.backward, in: $0, carets: $1, primary: 0, pairs: PairSet.of(.typescript)) }!
        }
        XCTAssertEqual(backspace("f(‸)"), "f‸")
        XCTAssertEqual(backspace("x = \"‸\""), "x = ‸")
        XCTAssertEqual(backspace("\"a\"‸\"b\""), "\"a‸\"b\"", "between two strings only one quote goes")
        XCTAssertEqual(backspace("‸a"), "‸a")
    }

    func testReturnBetweenBracketsOpensAnIndentedLine() {
        let result = run("  f() {‸}") {
            MultiCaret.newline(in: $0, carets: $1, primary: 0, indent: IndentStyle(usesTabs: false, width: 2), lineEnding: "\n", pairs: PairSet.of(.typescript))
        }
        XCTAssertEqual(result, "  f() {\n    ‸\n  }")
    }

    func testTheMatchingBracketSkipsNestedOnesAndStrings() {
        let text = "f(a, [b], \")\", (c))" as NSString
        let inString = NSRange(location: 10, length: 3)
        let code: (Int) -> Bool = { !NSLocationInRange($0, inString) }
        XCTAssertEqual(BracketPairs.match(in: text, at: 2, isCode: code).map { [$0.open, $0.close] }, [1, 18], "after the opener")
        XCTAssertEqual(BracketPairs.match(in: text, at: text.length, isCode: code).map { [$0.open, $0.close] }, [1, 18], "after the closer")
        XCTAssertEqual(BracketPairs.match(in: text, at: 5, isCode: code).map { [$0.open, $0.close] }, [5, 7], "before an opener")
        XCTAssertNil(BracketPairs.match(in: "f(a" as NSString, at: 2, isCode: { _ in true }), "no partner")
        XCTAssertNil(BracketPairs.match(in: text, at: 12, isCode: code), "a bracket inside a string")
        let far = ("(" + String(repeating: "x", count: 500) + ")") as NSString
        XCTAssertNil(BracketPairs.match(in: far, at: 1, limit: 100, isCode: { _ in true }), "past the limit")
    }

    func testPairsFollowTheLanguage() {
        XCTAssertFalse(PairSet.of(.swift).quotes.contains(0x27))
        XCTAssertTrue(PairSet.of(.python).quotes.contains(0x27))
        XCTAssertTrue(PairSet.of(.markdown).quotes.isEmpty)
        XCTAssertEqual(PairSet.of(nil).brackets.count, 3)
        XCTAssertEqual(PairSet.of(.diff), .none)
    }

    // MARK: Several carets

    func testTypingActsAtEveryCaret() {
        XCTAssertEqual(type("x", "a‸\nb‸\nc‸"), "ax‸\nbx‸\ncx‸")
        XCTAssertEqual(type("(", "a‸\nb‸"), "a(‸)\nb(‸)")
        XCTAssertEqual(type("z", "«ab» «cd»"), "z‸ z‸")
    }

    func testDeletingAtEveryCaret() {
        let delete = { (deletion: MultiCaret.Deletion, marked: String) in
            self.run(marked) { MultiCaret.delete(deletion, in: $0, carets: $1, primary: 0, pairs: nil) }!
        }
        XCTAssertEqual(delete(.backward, "ab‸\ncd‸\n‸"), "a‸\nc‸", "carets that meet become one")
        XCTAssertEqual(delete(.forward, "‸ab\n‸cd"), "‸b\n‸d")
        XCTAssertEqual(delete(.wordBackward, "let foo‸ = bar‸"), "let ‸ = ‸")
        XCTAssertEqual(delete(.backward, "a😀‸b"), "a‸b", "a whole emoji, not half of it")
        XCTAssertEqual(delete(.toLineEnd, "a‸bc\nd‸ef"), "a‸\nd‸")
    }

    func testReturnAndTabIndentAtEveryCaret() {
        let style = IndentStyle(usesTabs: false, width: 4)
        XCTAssertEqual(run("    a‸\n  b‸") { MultiCaret.newline(in: $0, carets: $1, primary: 0, indent: style, lineEnding: "\n", pairs: nil) },
                       "    a\n    ‸\n  b\n  ‸")
        XCTAssertEqual(run("‸a\n  ‸b") { MultiCaret.tab(in: $0, carets: $1, primary: 0, indent: style) }, "    ‸a\n    ‸b")
    }

    func testPasteSpreadsOneLinePerCaret() {
        XCTAssertEqual(run("‸\n‸\n‸") { MultiCaret.paste("a\nb\nc\n", carets: $1, primary: 0) }, "a‸\nb‸\nc‸")
        XCTAssertEqual(run("‸,‸") { MultiCaret.paste("x\ny", carets: $1, primary: 0) }, "x‸,y‸")
        XCTAssertEqual(run("‸,‸") { MultiCaret.paste("x\ny\nz", carets: $1, primary: 0) }, "x\ny\nz‸,x\ny\nz‸", "other counts paste it all")
        let (text, carets) = parse("«one» and «two»")
        XCTAssertEqual(MultiCaret.copied(from: text, carets: carets, lineEnding: "\n"), "one\ntwo")
        let (lines, empty) = parse("a‸\nb‸")
        XCTAssertEqual(MultiCaret.copied(from: lines, carets: empty, lineEnding: "\n"), "a\nb\n")
    }

    func testArrowsMoveEveryCaretAndKeepTheGoalColumn() {
        let move = { (motion: MultiCaret.Motion, extend: Bool, marked: String) in
            self.run(marked) { MultiCaret.move(motion, in: $0, carets: $1, primary: 0, extend: extend, tabWidth: 4) }!
        }
        XCTAssertEqual(move(.left, false, "a‸b\nc‸d"), "‸ab\n‸cd")
        XCTAssertEqual(move(.right, false, "«ab» «cd»"), "ab‸ cd‸", "a selection collapses to its end")
        XCTAssertEqual(move(.right, true, "a‸bc\nd‸ef"), "a«b»c\nd«e»f")
        XCTAssertEqual(move(.down, false, "abc‸\nx\nabcd"), "abc\nx‸\nabcd")
        XCTAssertEqual(move(.wordRight, false, "‸foo bar"), "foo‸ bar")
        XCTAssertEqual(move(.lineEnd, false, "‸ab\n‸c"), "ab‸\nc‸")
        XCTAssertEqual(move(.left, false, "‸a‸"), "‸a", "carets that meet become one")
        // The goal column survives a short line.
        let (text, carets) = parse("abcd‸\nx\nabcd")
        let once = MultiCaret.move(.down, in: text, carets: carets, primary: 0, extend: false, tabWidth: 4)
        let twice = MultiCaret.move(.down, in: text, carets: once.carets, primary: 0, extend: false, tabWidth: 4)
        XCTAssertEqual(render(text as String, twice.carets), "abcd\nx\nabcd‸")
        XCTAssertEqual(move(.down, false, "\tab‸\nabcdefgh"), "\tab\nabcdef‸gh", "a tab counts to the next stop")
    }

    func testOptionClickAddsOrRemovesACaret() {
        let (text, carets) = parse("ab‸cd")
        let added = MultiCaret.toggling(4, carets: carets, primary: 0)
        XCTAssertEqual(render(text as String, added.carets), "ab‸cd‸")
        XCTAssertEqual(added.primary, 1)
        let removed = MultiCaret.toggling(2, carets: added.carets, primary: added.primary)
        XCTAssertEqual(render(text as String, removed.carets), "abcd‸")
        XCTAssertEqual(MultiCaret.toggling(4, carets: removed.carets, primary: 0).carets.count, 1, "the last caret stays")
    }

    func testCaretsAddedAboveAndBelow() {
        let (text, carets) = parse("abcdef\nab‸cd\nabc")
        let below = MultiCaret.addingLine(below: true, in: text, carets: carets, primary: 0, tabWidth: 4)
        XCTAssertEqual(render(text as String, below.carets), "abcdef\nab‸cd\nab‸c")
        let above = MultiCaret.addingLine(below: false, in: text, carets: below.carets, primary: below.primary, tabWidth: 4)
        XCTAssertEqual(render(text as String, above.carets), "ab‸cdef\nab‸cd\nab‸c")
    }

    func testColumnSelection() {
        let text = "abcdef\nab\nabcdef" as NSString
        let straight = MultiCaret.column(in: text, anchor: 1, anchorColumn: 1, head: 15, headColumn: 1, tabWidth: 4)
        XCTAssertEqual(render(text as String, straight.carets), "a‸bcdef\na‸b\na‸bcdef")
        let box = MultiCaret.column(in: text, anchor: 1, anchorColumn: 1, head: 15, headColumn: 4, tabWidth: 4)
        XCTAssertEqual(render(text as String, box.carets), "a«bcd»ef\na«b»\na«bcd»ef", "short lines are clamped")
        XCTAssertEqual(box.primary, 2, "the line the drag ended on")
    }

    func testNextOccurrenceSelectsTheWordThenAddsMatches() {
        let next = { (marked: String) in self.run(marked) { MultiCaret.addingNextOccurrence(in: $0, carets: $1, primary: $1.count - 1) } }
        XCTAssertEqual(next("let ca‸rt = cart + carts + cart"), "let «cart» = cart + carts + cart")
        XCTAssertEqual(next("let «cart» = cart + carts + cart"), "let «cart» = «cart» + carts + cart")
        XCTAssertEqual(next("let «cart» = «cart» + carts + cart"), "let «cart» = «cart» + carts + «cart»", "a whole word skips `carts`")
        XCTAssertEqual(next("x «ca»r = car"), "x «ca»r = «ca»r", "a part of a word matches inside words")
        XCTAssertEqual(next("cart = «cart»"), "«cart» = «cart»", "wraps round the end")
        XCTAssertNil(next("«a» b"), "nothing more to add")
        XCTAssertNil(next("‸ + "), "no word at the caret")
    }

    func testAllOccurrences() {
        let (text, carets) = parse("cart, ca‸rt, Cart, carts, cart")
        let result = MultiCaret.selectingAllOccurrences(in: text, carets: carets, primary: 0)!
        XCTAssertEqual(render(text as String, result.carets), "«cart», «cart», Cart, carts, «cart»")
        XCTAssertEqual(result.primary, 1, "the primary stays on the occurrence it was on")
    }

    // MARK: Speed

    /// A 20,000-line file: commenting all of it, every occurrence of a common word, and typing at all of those
    /// carets stay well inside a frame or two of work each.
    func testCommandsStayFastOnALongFile() {
        let line = "    let total = items.reduce(0) { sum, item in sum + item.price } // cart\n"
        let text = String(repeating: line, count: 20_000) as NSString
        let all = [Caret(NSRange(location: 0, length: text.length))]
        var start = Date()
        let commented = LineComments.toggle(in: text, carets: all, primary: 0, tokens: { _ in CommentTokens.of(.swift) }, tabWidth: 4, indentWidth: 4)!
        _ = commented.merged(in: text)
        XCTAssertLessThan(Date().timeIntervalSince(start), 2, "commenting 20,000 lines")
        start = Date()
        let occurrences = MultiCaret.selectingAllOccurrences(in: text, carets: [Caret(location(of: "items", in: text))], primary: 0)!
        XCTAssertEqual(occurrences.carets.count, 20_000)
        let typed = MultiCaret.typing("x", in: text, carets: occurrences.carets, primary: 0, pairs: PairSet.of(.swift))
        let merged = typed.merged(in: text)!
        XCTAssertEqual((merged.text as NSString).length, merged.range.length + 20_000 - 20_000 * 5)
        XCTAssertLessThan(Date().timeIntervalSince(start), 2, "typing at 20,000 carets")
        start = Date()
        _ = BracketPairs.match(in: text, at: 1, isCode: { _ in true })
        XCTAssertLessThan(Date().timeIntervalSince(start), 0.2, "a bracket match search is bounded")
    }

    private func location(of word: String, in text: NSString) -> Int { text.range(of: word).location + 1 }
}
