import Foundation

/// A place in the conversation's text: a row, and a character offset (UTF-16) in that row's text as shown.
struct TranscriptPoint: Comparable, Equatable {
    var row: Int
    var offset: Int

    static func < (a: TranscriptPoint, b: TranscriptPoint) -> Bool {
        (a.row, a.offset) < (b.row, b.offset)
    }
}

/// Text selected across the conversation's rows: from where the drag started (`anchor`) to where it is (`focus`),
/// either way round. Each row is its own text view; this is the one selection they all show a part of.
struct TranscriptSelection: Equatable {
    var anchor: TranscriptPoint
    var focus: TranscriptPoint

    init(anchor: TranscriptPoint, focus: TranscriptPoint) {
        self.anchor = anchor
        self.focus = focus
    }

    /// One row's range, as a selection.
    init(row: Int, range: NSRange) {
        anchor = TranscriptPoint(row: row, offset: range.location)
        focus = TranscriptPoint(row: row, offset: NSMaxRange(range))
    }

    var start: TranscriptPoint { min(anchor, focus) }
    var end: TranscriptPoint { max(anchor, focus) }
    var isEmpty: Bool { anchor == focus }

    /// The part of row `row`, whose text is `length` long, inside the selection; empty (at 0) outside it.
    func range(inRow row: Int, length: Int) -> NSRange {
        let start = start, end = end
        guard row >= start.row, row <= end.row else { return NSRange(location: 0, length: 0) }
        let from = row == start.row ? min(max(0, start.offset), length) : 0
        let to = row == end.row ? min(max(0, end.offset), length) : length
        return NSRange(location: from, length: max(0, to - from))
    }

    /// What Copy gives: the selected part of each row, in reading order, one row after another on its own line.
    /// `text(row)` is the row's text as shown (empty for a row of pictures, which is left out).
    func plainText(_ text: (Int) -> String) -> String {
        let start = start, end = end
        var pieces: [String] = []
        for row in start.row...max(start.row, end.row) {
            let shown = text(row) as NSString
            let range = range(inRow: row, length: shown.length)
            guard range.length > 0 else { continue }
            pieces.append(Self.plain(shown.substring(with: range)))
        }
        return pieces.joined(separator: "\n")
    }

    /// Text as shown, without the little pictures (✓, ›) drawn as attachments: a glyph at the start of a line goes
    /// with the space after it, one inside a line with the space before it.
    static func plain(_ text: String) -> String {
        guard text.contains("\u{FFFC}") else { return text }
        return text.components(separatedBy: "\n").map { line in
            var line = line
            while line.hasPrefix("\u{FFFC}") {
                line.removeFirst()
                if line.hasPrefix(" ") { line.removeFirst() }
            }
            return line.replacingOccurrences(of: " \u{FFFC}", with: "").replacingOccurrences(of: "\u{FFFC}", with: "")
        }
        .joined(separator: "\n")
    }
}

/// The conversation's text as one string, for find: each row's text as shown, followed by a newline, so a match
/// never runs from one row into the next and every place in the string belongs to exactly one row.
struct TranscriptCorpus {
    let string: NSString
    /// Where each row's text starts in `string`, and how long it is (without its newline).
    let starts: [Int]
    let lengths: [Int]

    init(rows: [NSString]) {
        let joined = NSMutableString()
        var starts: [Int] = []
        var lengths: [Int] = []
        starts.reserveCapacity(rows.count)
        lengths.reserveCapacity(rows.count)
        for text in rows {
            starts.append(joined.length)
            lengths.append(text.length)
            joined.append(text as String)
            joined.append("\n")
        }
        string = joined.copy() as! NSString // immutable: the find search reads it from another thread
        self.starts = starts
        self.lengths = lengths
    }

    var rowCount: Int { starts.count }

    /// The row a place in `string` belongs to (its newline counts as part of it).
    func row(at index: Int) -> Int {
        guard !starts.isEmpty else { return 0 }
        var low = 0, high = starts.count - 1
        while low < high {
            let middle = (low + high + 1) / 2
            if starts[middle] <= index { low = middle } else { high = middle - 1 }
        }
        return low
    }

    func point(at index: Int) -> TranscriptPoint {
        let row = row(at: index)
        guard starts.indices.contains(row) else { return TranscriptPoint(row: 0, offset: 0) }
        return TranscriptPoint(row: row, offset: min(max(0, index - starts[row]), lengths[row]))
    }

    func index(of point: TranscriptPoint) -> Int {
        guard !starts.isEmpty else { return 0 }
        let row = min(max(0, point.row), starts.count - 1)
        return starts[row] + min(max(0, point.offset), lengths[row])
    }

    /// A row's text in `string`, with its newline when `withNewline`.
    func range(ofRow row: Int, withNewline: Bool = false) -> NSRange {
        guard starts.indices.contains(row) else { return NSRange(location: string.length, length: 0) }
        return NSRange(location: starts[row], length: lengths[row] + (withNewline ? 1 : 0))
    }

    func range(of selection: TranscriptSelection) -> NSRange {
        let from = index(of: selection.start), to = index(of: selection.end)
        return NSRange(location: from, length: to - from)
    }

    func selection(of range: NSRange) -> TranscriptSelection {
        TranscriptSelection(anchor: point(at: range.location), focus: point(at: NSMaxRange(range)))
    }
}
