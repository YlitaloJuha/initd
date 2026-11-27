import XCTest

/// Selecting across the conversation's rows, what Copy gives, and the one string find searches.
final class TranscriptSelectionTests: XCTestCase {
    private let rows: [String] = ["Why is it flaky?", "\u{FFFC} 4 steps · 2 files \u{FFFC}", "", "The clock.\nUse a fake one.", "14:32 · 9 s"]

    private func point(_ row: Int, _ offset: Int) -> TranscriptPoint { TranscriptPoint(row: row, offset: offset) }

    func testEachRowShowsItsPartOfTheSelectionWhicheverWayItWasDragged() {
        let down = TranscriptSelection(anchor: point(0, 4), focus: point(3, 5))
        let up = TranscriptSelection(anchor: point(3, 5), focus: point(0, 4))
        for selection in [down, up] {
            XCTAssertEqual(selection.range(inRow: 0, length: 16), NSRange(location: 4, length: 12))
            XCTAssertEqual(selection.range(inRow: 1, length: 20), NSRange(location: 0, length: 20))
            XCTAssertEqual(selection.range(inRow: 3, length: 26), NSRange(location: 0, length: 5))
            XCTAssertEqual(selection.range(inRow: 4, length: 11).length, 0)
        }
        XCTAssertEqual(down.start, point(0, 4))
        XCTAssertEqual(up.end, point(3, 5))
        // A row whose text got shorter (a reply redrawn) never gets a range past its end.
        XCTAssertEqual(TranscriptSelection(anchor: point(2, 3), focus: point(2, 90)).range(inRow: 2, length: 10), NSRange(location: 3, length: 7))
    }

    func testCopyGivesPlainTextInReadingOrderWithoutGlyphs() {
        let selection = TranscriptSelection(anchor: point(3, 10), focus: point(0, 4))
        XCTAssertEqual(selection.plainText { self.rows[$0] }, "is it flaky?\n4 steps · 2 files\nThe clock.")
        let all = TranscriptSelection(anchor: point(0, 0), focus: point(4, .max))
        XCTAssertEqual(all.plainText { self.rows[$0] }, "Why is it flaky?\n4 steps · 2 files\nThe clock.\nUse a fake one.\n14:32 · 9 s")
        XCTAssertEqual(TranscriptSelection(anchor: point(1, 3), focus: point(1, 3)).plainText { self.rows[$0] }, "")
    }

    func testFindSearchesOneStringWhereEveryPlaceBelongsToOneRow() {
        let corpus = TranscriptCorpus(rows: rows.map { $0 as NSString })
        XCTAssertEqual(corpus.string as String, rows.joined(separator: "\n") + "\n")
        let clock = corpus.string.range(of: "clock")
        XCTAssertEqual(corpus.point(at: clock.location), point(3, 4))
        XCTAssertEqual(corpus.selection(of: clock), TranscriptSelection(anchor: point(3, 4), focus: point(3, 9)))
        XCTAssertEqual(corpus.range(of: corpus.selection(of: clock)), clock)
        // The empty row (pictures) still has its place, and a row's newline belongs to it.
        XCTAssertEqual(corpus.range(ofRow: 2), NSRange(location: corpus.starts[3] - 1, length: 0))
        XCTAssertEqual(corpus.row(at: corpus.starts[1] - 1), 0)
        XCTAssertEqual(corpus.row(at: corpus.string.length - 1), 4)
        XCTAssertEqual(corpus.index(of: point(9, 0)), corpus.starts[4], "past the last row reads as the last row")
        XCTAssertEqual(TranscriptCorpus(rows: []).row(at: 3), 0)
    }

    func testGlyphsLeaveNoStraySpaces() {
        XCTAssertEqual(TranscriptSelection.plain("\u{FFFC} 4 steps \u{FFFC}\n\u{FFFC} Read · a.go"), "4 steps\nRead · a.go")
        XCTAssertEqual(TranscriptSelection.plain("no glyphs  here"), "no glyphs  here")
    }
}
