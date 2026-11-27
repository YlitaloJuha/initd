import XCTest

/// Light editing in the reader: saving keeps a file's format, Tab and Return follow its indentation, changes on
/// disk never overwrite unsaved edits (or the other way round), and typing recolours only what changed.
final class LightEditingTests: XCTestCase {
    private func bytes(_ text: String) -> Data { Data(text.utf8) }

    // MARK: Saving keeps the file's format

    func testAnUnchangedFileIsWrittenBackByteForByte() throws {
        for text in ["", "one", "a\nb\n", "a\r\nb\r\n", "a\rb\r", "a\nb", "mixed\r\nlines\nhere\r\n", "ä ö ü 😀\n"] {
            let data = bytes(text)
            let (read, format) = try XCTUnwrap(TextFileFormat.read(data), text.debugDescription)
            XCTAssertEqual(format.write(read), data, text.debugDescription)
        }
    }

    func testCRLFFilesStayCRLFEvenForPastedLines() throws {
        let (text, format) = try XCTUnwrap(TextFileFormat.read(bytes("let a = 1\r\nlet b = 2\r\n")))
        XCTAssertEqual(format.lineEnding, .crlf)
        XCTAssertFalse(format.mixedLineEndings)
        let edited = text + "let c = 3\nlet d = 4\n" // pasted with LF
        XCTAssertEqual(format.write(edited), bytes("let a = 1\r\nlet b = 2\r\nlet c = 3\r\nlet d = 4\r\n"))
    }

    func testLFFilesTurnPastedCRLFIntoLF() throws {
        let (text, format) = try XCTUnwrap(TextFileFormat.read(bytes("a\nb\n")))
        XCTAssertEqual(format.write(text + "c\r\n"), bytes("a\nb\nc\n"))
    }

    func testMixedLineEndingsAreLeftAsTheyAre() throws {
        let (text, format) = try XCTUnwrap(TextFileFormat.read(bytes("a\r\nb\nc\r\n")))
        XCTAssertTrue(format.mixedLineEndings)
        XCTAssertEqual(format.lineEnding, .crlf, "the ending most lines use is the one Return inserts")
        XCTAssertEqual(format.write(text + "d\n"), bytes("a\r\nb\nc\r\nd\n"), "only what was typed differs")
    }

    func testTheFinalLineBreakIsKeptButNeverAdded() throws {
        let (_, ending) = try XCTUnwrap(TextFileFormat.read(bytes("a\nb\n")))
        XCTAssertEqual(ending.write("a\nb"), bytes("a\nb\n"), "deleting the last line break by accident does not drop it")
        XCTAssertEqual(ending.write(""), Data(), "an emptied file stays empty")
        let (_, none) = try XCTUnwrap(TextFileFormat.read(bytes("a\nb")))
        XCTAssertEqual(none.write("a\nb\nc"), bytes("a\nb\nc"), "a file without one does not get one")
        let (_, crlf) = try XCTUnwrap(TextFileFormat.read(bytes("a\r\n")))
        XCTAssertEqual(crlf.write("a\r\nb"), bytes("a\r\nb\r\n"))
    }

    func testTheByteOrderMarkIsKept() throws {
        let data = Data([0xEF, 0xBB, 0xBF]) + bytes("hello\n")
        let (text, format) = try XCTUnwrap(TextFileFormat.read(data))
        XCTAssertTrue(format.byteOrderMark)
        XCTAssertEqual(text, "hello\n", "the mark is not part of the text")
        XCTAssertEqual(format.write("hello, world\n"), Data([0xEF, 0xBB, 0xBF]) + bytes("hello, world\n"))
    }

    func testFilesThatCannotBeSavedExactlyStayReadOnly() {
        XCTAssertNil(TextFileFormat.read(Data([0x63, 0x61, 0x66, 0xE9, 0x0A])), "Latin-1, not UTF-8")
        XCTAssertNil(TextFileFormat.read(Data([0x61, 0x00, 0x62])), "binary")
        XCTAssertNil(TextFileFormat.read(Data([0xFF, 0xFE, 0x61, 0x00])), "UTF-16")
    }

    // MARK: Indentation

    func testIndentationIsReadFromTheFile() {
        let two = "function a() {\n  if (x) {\n    y()\n  }\n}\n"
        XCTAssertEqual(IndentStyle.detect(in: two), IndentStyle(usesTabs: false, width: 2))
        let four = "def a():\n    if x:\n        y()\n    return 1\n\nclass B:\n    pass\n"
        XCTAssertEqual(IndentStyle.detect(in: four), IndentStyle(usesTabs: false, width: 4))
        let tabs = "func a() {\n\tif x {\n\t\ty()\n\t}\n}\n"
        XCTAssertEqual(IndentStyle.detect(in: tabs), IndentStyle(usesTabs: true, width: 4))
        XCTAssertEqual(IndentStyle.detect(in: "no indentation\nat all\n"), .fallback)
        XCTAssertEqual(IndentStyle.detect(in: ""), .fallback)
    }

    func testDocCommentsDoNotCountAsIndentation() {
        let text = "/**\n * Totals.\n * More.\n */\nfunction a() {\n    return 1\n}\nfunction b() {\n    return 2\n}\n"
        XCTAssertEqual(IndentStyle.detect(in: text), IndentStyle(usesTabs: false, width: 4))
    }

    func testTabGoesToTheNextStop() {
        let four = IndentStyle(usesTabs: false, width: 4)
        XCTAssertEqual(four.tabInsertion(beforeCaret: ""), "    ")
        XCTAssertEqual(four.tabInsertion(beforeCaret: "ab"), "  ")
        XCTAssertEqual(four.tabInsertion(beforeCaret: "\tx"), "   ", "a tab counts to its stop")
        XCTAssertEqual(IndentStyle(usesTabs: true, width: 4).tabInsertion(beforeCaret: "  "), "\t")
    }

    func testReturnKeepsTheIndentationUpToTheCaret() {
        XCTAssertEqual(IndentStyle.newline(beforeCaret: "    let a = 1", lineEnding: "\n"), "\n    ")
        XCTAssertEqual(IndentStyle.newline(beforeCaret: "\t\tx", lineEnding: "\r\n"), "\r\n\t\t")
        XCTAssertEqual(IndentStyle.newline(beforeCaret: "  ", lineEnding: "\n"), "\n  ", "in the middle of the indentation")
        XCTAssertEqual(IndentStyle.newline(beforeCaret: "top", lineEnding: "\n"), "\n")
    }

    func testIndentAndOutdentALine() {
        let two = IndentStyle(usesTabs: false, width: 2)
        XCTAssertEqual(two.indented("x"), "  x")
        XCTAssertEqual(two.indented("   "), "   ", "blank lines stay blank")
        XCTAssertEqual(two.outdented("     x"), "   x")
        XCTAssertEqual(two.outdented(" x"), "x")
        XCTAssertEqual(two.outdented("\t\tx"), "\tx")
    }

    // MARK: Changes on disk

    func testDiskChangesNeverOverwriteUnsavedEdits() {
        let old = bytes("a\n"), claude = bytes("a\nfrom Claude\n"), mine = bytes("a\nmine\n")
        XCTAssertEqual(DiskChange.decide(base: old, disk: old, edited: nil), .none, "our own save, or a touch")
        XCTAssertEqual(DiskChange.decide(base: old, disk: old, edited: mine), .none)
        XCTAssertEqual(DiskChange.decide(base: old, disk: claude, edited: nil), .reload, "nothing unsaved: show it")
        XCTAssertEqual(DiskChange.decide(base: old, disk: claude, edited: mine), .ask, "unsaved edits: the user chooses")
        XCTAssertEqual(DiskChange.decide(base: old, disk: mine, edited: mine), .adopt, "the disk caught up with the editor")
        XCTAssertEqual(DiskChange.decide(base: old, disk: nil, edited: nil), .reload, "deleted, nothing unsaved")
        XCTAssertEqual(DiskChange.decide(base: old, disk: nil, edited: mine), .ask, "deleted with unsaved edits")
        XCTAssertEqual(DiskChange.decide(base: nil, disk: nil, edited: mine), .none, "already kept over a deletion")
    }

    func testSavingWritesOnlyOverWhatWasRead() {
        let old = bytes("a\n")
        XCTAssertEqual(SaveCheck.decide(base: old, disk: old), .write)
        XCTAssertEqual(SaveCheck.decide(base: old, disk: bytes("b\n")), .conflict, "changed since: ask first")
        XCTAssertEqual(SaveCheck.decide(base: old, disk: nil), .conflict, "deleted since: ask first")
        XCTAssertEqual(SaveCheck.decide(base: nil, disk: nil), .write, "the user kept their text over the deletion")
        XCTAssertEqual(SaveCheck.decide(base: bytes("b\n"), disk: bytes("b\n")), .write, "after Keep mine, base is the disk")
    }

    // MARK: Recolouring

    func testEditSpanGrowsAndMovesWithEdits() {
        var span = EditSpan()
        XCTAssertTrue(span.isEmpty)
        span.record(NSRange(location: 10, length: 1), changeInLength: 1) // typed at 10
        span.record(NSRange(location: 11, length: 1), changeInLength: 1) // and at 11
        XCTAssertEqual(span.range, NSRange(location: 10, length: 2))
        XCTAssertEqual(span.delta, 2)
        span.record(NSRange(location: 2, length: 3), changeInLength: 3) // inserted above: the span moves down
        XCTAssertEqual(span.range, NSRange(location: 2, length: 13))
        span.record(NSRange(location: 20, length: 0), changeInLength: -4) // deleted below it
        XCTAssertEqual(span.range, NSRange(location: 2, length: 18))
        XCTAssertEqual(span.delta, 1)

        var inside = EditSpan()
        inside.record(NSRange(location: 5, length: 10), changeInLength: 10)
        inside.record(NSRange(location: 7, length: 0), changeInLength: -2) // deleted inside the span
        XCTAssertEqual(inside.range, NSRange(location: 5, length: 8))
    }

    private func tokens(_ text: String) -> [SyntaxToken] { Tokenizer.tokens(in: text, language: .typescript) }

    /// What `old` became after replacing `range` with `replacement`, with the span of that edit.
    private func edit(_ old: String, _ range: NSRange, _ replacement: String) -> (String, EditSpan) {
        let new = (old as NSString).replacingCharacters(in: range, with: replacement)
        var span = EditSpan()
        let length = (replacement as NSString).length
        span.record(NSRange(location: range.location, length: length), changeInLength: length - range.length)
        return (new, span)
    }

    func testTypingRecoloursOnlyTheEditedLine() throws {
        let old = "const a = 1;\nconst b = \"two\";\nfunction c() { return 3; }\n"
        let at = (old as NSString).range(of: "b =").location
        let (new, span) = edit(old, NSRange(location: at, length: 1), "bee")
        let range = try XCTUnwrap(SyntaxRepaint.range(old: tokens(old), new: tokens(new), span: span, length: (new as NSString).length))
        let line = (new as NSString).lineRange(for: NSRange(location: at, length: 0))
        XCTAssertTrue(NSIntersectionRange(range, line) == range, "stays on the edited line: \(range) in \(line)")
    }

    func testInsertingALineAboveDoesNotRecolourTheRest() throws {
        let old = "let a = 1;\n" + String(repeating: "function f() { return \"x\"; }\n", count: 50)
        let (new, span) = edit(old, NSRange(location: 0, length: 0), "// note\n")
        let range = try XCTUnwrap(SyntaxRepaint.range(old: tokens(old), new: tokens(new), span: span, length: (new as NSString).length))
        XCTAssertLessThanOrEqual(NSMaxRange(range), 8, "only the new line: \(range)")
    }

    func testOpeningACommentRecoloursEverythingAfterIt() throws {
        let old = "let a = 1;\nlet b = 2;\nlet c = \"three\";\n"
        let (new, span) = edit(old, NSRange(location: 0, length: 0), "/* ")
        let length = (new as NSString).length
        let range = try XCTUnwrap(SyntaxRepaint.range(old: tokens(old), new: tokens(new), span: span, length: length))
        XCTAssertEqual(range.location, 0)
        XCTAssertGreaterThanOrEqual(NSMaxRange(range), (new as NSString).range(of: "\"three\"").location + 7, "down to the last token that changed")
    }

    func testNoEditAndTheSameTokensNeedsNoRepaint() {
        let text = "let a = 1;\n"
        XCTAssertNil(SyntaxRepaint.range(old: tokens(text), new: tokens(text), span: EditSpan(), length: (text as NSString).length))
    }

    func testFirstColoursCoverEveryToken() throws {
        let text = "let a = \"x\";\nfunction f() {}\n"
        let new = tokens(text)
        let range = try XCTUnwrap(SyntaxRepaint.range(old: [], new: new, span: EditSpan(), length: (text as NSString).length))
        XCTAssertEqual(range.location, new.first?.location)
        XCTAssertEqual(NSMaxRange(range), new.last?.end)
    }

    // MARK: Line numbers follow typing

    func testTheLineIndexFollowsEditsAsAFullReadWould() {
        var generator = SystemRandomNumberGenerator()
        let pieces = ["a", "bc", "\n", "\r\n", "\r", "  x", "\n\n", "é", "😀"]
        for round in 0..<400 {
            var text = (0..<Int.random(in: 0...12, using: &generator)).map { _ in pieces.randomElement(using: &generator)! }.joined() as NSString
            var index = LineIndex(text as String)
            for _ in 0..<6 {
                let start = Int.random(in: 0...text.length, using: &generator)
                let removed = Int.random(in: 0...(text.length - start), using: &generator)
                let inserted = (0..<Int.random(in: 0...3, using: &generator)).map { _ in pieces.randomElement(using: &generator)! }.joined()
                let next = text.replacingCharacters(in: NSRange(location: start, length: removed), with: inserted) as NSString
                let added = (inserted as NSString).length
                index.update(edited: NSRange(location: start, length: added), changeInLength: added - removed, in: next)
                text = next
                XCTAssertEqual(index.starts, LineIndex(text as String).starts, "round \(round): \((text as String).debugDescription)")
            }
        }
    }

    func testLineAndColumnFromTheIndexMatchTheCount() {
        for text in ["one\ntwo\nthree", "a\r\nbb\r\nccc\r\n", "\n\nx\n", "no break"] as [NSString] {
            let lines = LineIndex(text as String)
            for location in 0...text.length {
                for length in [0, 1, 3] where location + length <= text.length {
                    XCTAssertEqual(TextSelection(in: text, lines: lines, location: location, length: length),
                                   TextSelection(in: text, location: location, length: length), "\(location)+\(length) in \((text as String).debugDescription)")
                }
            }
        }
    }

    // MARK: Writing the file

    private func folder() throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("initd-save-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: url) }
        return url
    }

    func testSavingReplacesTheContentsAndKeepsPermissions() throws {
        let file = try folder().appendingPathComponent("run.sh")
        try bytes("echo one\n").write(to: file)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: file.path)
        try FileSave.write(bytes("echo two\n"), to: file)
        XCTAssertEqual(try Data(contentsOf: file), bytes("echo two\n"))
        let permissions = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? NSNumber
        XCTAssertEqual(permissions?.intValue, 0o755, "a script stays executable")
    }

    func testSavingThroughALinkWritesItsTargetAndKeepsTheLink() throws {
        let dir = try folder()
        let target = dir.appendingPathComponent("AGENTS.md"), link = dir.appendingPathComponent("CLAUDE.md")
        try bytes("old\n").write(to: target)
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: target)
        try FileSave.write(bytes("new\n"), to: link)
        XCTAssertEqual(try Data(contentsOf: target), bytes("new\n"))
        XCTAssertEqual(try FileManager.default.destinationOfSymbolicLink(atPath: link.path), target.path, "still a link")
    }

    func testSavingAFileThatIsGoneCreatesIt() throws {
        let file = try folder().appendingPathComponent("gone.ts")
        try FileSave.write(bytes("back\n"), to: file)
        XCTAssertEqual(try Data(contentsOf: file), bytes("back\n"))
    }
}
