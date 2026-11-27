import Foundation

/// The part of a text that edits have touched since its colours were last worked out in full, in today's offsets,
/// and how much longer or shorter the text has become. Everything before `range` is as it was; everything after it
/// is the old text moved by `delta`.
struct EditSpan: Equatable {
    private(set) var range: NSRange?
    private(set) var delta = 0

    var isEmpty: Bool { range == nil }

    /// One edit as the text system reports it: the range that now holds the new text, and the change in length.
    mutating func record(_ edited: NSRange, changeInLength change: Int) {
        delta += change
        guard let current = range else {
            range = edited
            return
        }
        let replacedEnd = NSMaxRange(edited) - change // where the replaced text ended, before this edit
        var start = current.location
        var end = NSMaxRange(current)
        // The span's ends move with the text around them; an end inside the replaced text goes to its edge.
        if start >= replacedEnd { start += change } else if start > edited.location { start = edited.location }
        if end >= replacedEnd { end += change } else if end > edited.location { end = NSMaxRange(edited) }
        start = min(start, edited.location)
        end = max(end, NSMaxRange(edited))
        range = NSRange(location: start, length: end - start)
    }
}

/// Which colours to put on again after edits, so typing recolours a line rather than the whole file.
enum SyntaxRepaint {
    /// The range whose colours changed, given the tokens from before the edits in `span` and the tokens of the
    /// text now (`length` long). Always covers the edited text; reaches further only where tokens differ, as when
    /// a `/*` turns the rest of the file into a comment, or a word after the edit changes the one before it
    /// (`type Foo`). Nil when nothing was edited and no token changed.
    static func range(old: [SyntaxToken], new: [SyntaxToken], span: EditSpan, length: Int) -> NSRange? {
        let editStart = span.range?.location ?? length
        let editEnd = span.range.map(NSMaxRange) ?? 0
        let delta = span.delta

        // The same tokens, at the same places, from the top down to the edit.
        var head = 0
        while head < old.count, head < new.count, old[head] == new[head], new[head].end <= editStart { head += 1 }
        // The same tokens, moved by the edits, from the bottom up to the edit.
        var tail = 0
        while tail < old.count - head, tail < new.count - head {
            let before = old[old.count - 1 - tail], after = new[new.count - 1 - tail]
            guard before.location + delta == after.location, before.length == after.length, before.kind == after.kind,
                  after.location >= editEnd else { break }
            tail += 1
        }

        var start = editStart
        var end = editEnd
        let oldRest = old[head..<(old.count - tail)]
        let newRest = new[head..<(new.count - tail)]
        if let first = oldRest.first { start = min(start, first.location) }
        if let first = newRest.first { start = min(start, first.location) }
        if let last = oldRest.last { end = max(end, last.end + delta) }
        if let last = newRest.last { end = max(end, last.end) }

        start = max(0, min(start, length))
        end = max(0, min(end, length))
        guard start < end || span.range != nil else { return nil }
        return NSRange(location: start, length: max(0, end - start))
    }
}
