import Foundation

/// A selection with a direction, in UTF-16 offsets: `anchor` stays where the selection began and `head` is the
/// caret that moves. Empty when the two are equal. `goal` is the visual column the up and down arrows aim for,
/// kept while a caret passes through shorter lines.
struct Caret: Equatable {
    var anchor: Int
    var head: Int
    var goal: Int?

    init(_ location: Int) {
        anchor = location
        head = location
    }

    init(anchor: Int, head: Int, goal: Int? = nil) {
        self.anchor = anchor
        self.head = head
        self.goal = goal
    }

    /// A selection running forwards over `range`.
    init(_ range: NSRange) {
        anchor = range.location
        head = NSMaxRange(range)
    }

    var start: Int { min(anchor, head) }
    var end: Int { max(anchor, head) }
    var range: NSRange { NSRange(location: start, length: end - start) }
    var isEmpty: Bool { anchor == head }

    /// The same selection moved by `offset`.
    func shifted(by offset: Int) -> Caret { Caret(anchor: anchor + offset, head: head + offset, goal: goal) }
}

/// One replacement: `range` in the text before the edit, and the text that goes there.
struct TextChange: Equatable {
    var range: NSRange
    var text: String

    /// How much longer the text is after this change.
    var delta: Int { (text as NSString).length - range.length }

    /// Where `position`, in the text before, is after `changes` (sorted, not overlapping). A position where text is
    /// inserted moves past the insertion when `after` is true; a position inside replaced text goes to its start
    /// (or, `after`, to the end of what replaced it).
    static func map(_ position: Int, through changes: [TextChange], after: Bool) -> Int {
        var shift = 0
        for change in changes {
            let start = change.range.location, end = NSMaxRange(change.range)
            if position < start { break }
            if change.range.length == 0 {
                if position > start || after { shift += change.delta }
                continue
            }
            if position == start { return start + shift }
            if position < end { return start + shift + (after ? (change.text as NSString).length : 0) }
            shift += change.delta
        }
        return position + shift
    }
}

/// One caret's part of a command: replace `range` with `text`, then select `selection`, whose offsets count from
/// the start of `range` in the text after the edit (a caret that only moves has an empty range and text).
struct CaretEdit: Equatable {
    var range: NSRange
    var text: String
    var selection: Caret

    /// Replaces `range` and puts the caret after the new text.
    init(replacing range: NSRange, with text: String) {
        self.range = range
        self.text = text
        selection = Caret((text as NSString).length)
    }

    init(range: NSRange, text: String, selection: Caret) {
        self.range = range
        self.text = text
        self.selection = selection
    }

    /// Changes nothing and leaves `caret` where it is.
    static func keep(_ caret: Caret) -> CaretEdit {
        CaretEdit(range: NSRange(location: caret.start, length: 0), text: "", selection: caret.shifted(by: -caret.start))
    }
}

/// What an editing command does: its changes (sorted, never overlapping, as ranges in the text before) and the
/// carets after it, sorted, with `primary` the one the view follows (the last added; the one Esc keeps).
struct EditResult: Equatable {
    var changes: [TextChange]
    var carets: [Caret]
    var primary: Int

    init(changes: [TextChange], carets: [Caret], primary: Int) {
        self.changes = changes
        (self.carets, self.primary) = MultiCaret.normalized(carets, primary: primary)
    }

    /// Only the carets move.
    init(carets: [Caret], primary: Int) {
        self.init(changes: [], carets: carets, primary: primary)
    }

    /// The changes, with every caret carried through them: an empty caret moves past text inserted where it is,
    /// a selection keeps what was inserted at its edges inside it.
    init(changes: [TextChange], mapping carets: [Caret], primary: Int) {
        let mapped = carets.map { caret -> Caret in
            if caret.isEmpty { return Caret(TextChange.map(caret.head, through: changes, after: true)) }
            let start = TextChange.map(caret.start, through: changes, after: false)
            let end = TextChange.map(caret.end, through: changes, after: true)
            return caret.anchor <= caret.head ? Caret(anchor: start, head: end) : Caret(anchor: end, head: start)
        }
        self.init(changes: changes, carets: mapped, primary: primary)
    }

    /// One edit per caret. An edit overlapping one before it is dropped with its caret.
    init(edits: [CaretEdit], primary: Int) {
        let order = edits.indices.sorted { edits[$0].range.location < edits[$1].range.location }
        var changes: [TextChange] = []
        var carets: [Caret] = []
        var newPrimary = 0
        var shift = 0
        var lastEnd = 0
        for index in order {
            let edit = edits[index]
            guard edit.range.location >= lastEnd else { continue }
            if edit.range.length > 0 || !edit.text.isEmpty { changes.append(TextChange(range: edit.range, text: edit.text)) }
            if index == primary { newPrimary = carets.count }
            carets.append(edit.selection.shifted(by: edit.range.location + shift))
            shift += (edit.text as NSString).length - edit.range.length
            lastEnd = NSMaxRange(edit.range)
        }
        self.init(changes: changes, carets: carets, primary: newPrimary)
    }

    /// The text after the changes.
    func applied(to text: NSString) -> String {
        let out = NSMutableString(string: text)
        for change in changes.reversed() { out.replaceCharacters(in: change.range, with: change.text) }
        return out as String
    }

    /// All the changes as one replacement from the first to the last, built in one pass: a thousand edits put into
    /// a long text one at a time would move its tail a thousand times.
    func merged(in text: NSString) -> TextChange? {
        guard let first = changes.first, let last = changes.last else { return nil }
        let span = NSRange(location: first.range.location, length: NSMaxRange(last.range) - first.range.location)
        let out = NSMutableString()
        var at = span.location
        for change in changes {
            out.append(text.substring(with: NSRange(location: at, length: change.range.location - at)))
            out.append(change.text)
            at = NSMaxRange(change.range)
        }
        return TextChange(range: span, text: out as String)
    }
}

/// Lines and columns in a text, the way the commands count them: a line ends at `\n`, `\r\n` or `\r`, and a tab
/// reaches the next multiple of the tab width.
enum TextLines {
    struct Bounds: Equatable {
        /// Where the line starts.
        var start: Int
        /// Where its text ends, before the line break.
        var contentEnd: Int
        /// Where the next line starts (after the break; the text's end on the last line).
        var end: Int

        var content: NSRange { NSRange(location: start, length: contentEnd - start) }
        var whole: NSRange { NSRange(location: start, length: end - start) }
        var hasBreak: Bool { end > contentEnd }
    }

    /// The line holding `location` (the empty line after a final line break when `location` is the text's end).
    static func bounds(at location: Int, in text: NSString) -> Bounds {
        var start = 0, end = 0, contentEnd = 0
        text.getLineStart(&start, end: &end, contentsEnd: &contentEnd, for: NSRange(location: min(max(0, location), text.length), length: 0))
        return Bounds(start: start, contentEnd: contentEnd, end: end)
    }

    /// Every line from the one holding `from` to the one holding `to`.
    static func lines(from: Int, to: Int, in text: NSString) -> [Bounds] {
        var out: [Bounds] = []
        var line = bounds(at: from, in: text)
        while true {
            out.append(line)
            guard line.end <= to, line.hasBreak else { break }
            line = bounds(at: line.end, in: text)
        }
        return out
    }

    /// The line's leading spaces and tabs.
    static func indentation(of line: Bounds, in text: NSString) -> NSRange {
        var at = line.start
        while at < line.contentEnd, isBlank(text.character(at: at)) { at += 1 }
        return NSRange(location: line.start, length: at - line.start)
    }

    /// True when the line holds only spaces and tabs (or nothing).
    static func isBlank(_ line: Bounds, in text: NSString) -> Bool {
        NSMaxRange(indentation(of: line, in: text)) == line.contentEnd
    }

    static func isBlank(_ unit: unichar) -> Bool { unit == 0x20 || unit == 0x09 }

    /// The visual column of `location` on its line, tabs reaching the next tab stop.
    static func column(of location: Int, in text: NSString, tabWidth: Int) -> Int {
        let line = bounds(at: location, in: text)
        var column = 0
        var at = line.start
        while at < min(location, line.contentEnd) {
            column = text.character(at: at) == 0x09 ? column + tabWidth - column % tabWidth : column + 1
            at += 1
        }
        return column
    }

    /// The place on `line` nearest the visual `column` (its end when the line is shorter); a tab or a wide character
    /// the column falls inside goes to whichever edge is nearer.
    static func location(ofColumn target: Int, on line: Bounds, in text: NSString, tabWidth: Int) -> Int {
        var column = 0
        var at = line.start
        while at < line.contentEnd, column < target {
            let unit = text.character(at: at)
            let width = unit == 0x09 ? tabWidth - column % tabWidth : 1
            let step = UTF16.isLeadSurrogate(unit) && at + 1 < line.contentEnd ? 2 : 1
            if column + width > target { return target - column < column + width - target ? at + step : at }
            column += width
            at += step
        }
        return at
    }

    /// Letters, digits and underscores make words, for word motion, occurrences and auto-pairing.
    static func isWord(_ unit: unichar) -> Bool {
        if unit == 0x5F { return true } // _
        if unit < 0x80 { return (0x30...0x39).contains(unit) || (0x41...0x5A).contains(unit) || (0x61...0x7A).contains(unit) }
        guard let scalar = Unicode.Scalar(unit) else { return true } // half of a pair: a letter outside the BMP
        return CharacterSet.alphanumerics.contains(scalar)
    }

    static func isLineBreak(_ unit: unichar) -> Bool { unit == 0x0A || unit == 0x0D }
}
