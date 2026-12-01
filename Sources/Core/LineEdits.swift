import Foundation

/// Commands on whole lines, at every caret: duplicate (JetBrains' ⌘D), delete (⌘⌫), move up and down (⌥⇧↑ ↓) and
/// indent. Each returns the changes and the carets after, for the text view to apply as one undo step.
enum LineEdits {
    // MARK: Which lines

    /// The whole lines a selection covers, from the start of its first line to the start of the line after its last.
    /// A selection that ends at the very start of a later line does not take that line (as in VS Code).
    static func span(of caret: Caret, in text: NSString) -> NSRange {
        let first = TextLines.bounds(at: caret.start, in: text)
        var last = caret.end
        if !caret.isEmpty, last > first.start, TextLines.bounds(at: last, in: text).start == last { last -= 1 }
        let end = TextLines.bounds(at: max(last, first.start), in: text).end
        return NSRange(location: first.start, length: end - first.start)
    }

    /// The line spans of every caret, sorted, with overlapping ones merged (and, `touching`, ones that meet).
    static func groups(_ carets: [Caret], in text: NSString, touching: Bool) -> [NSRange] {
        let spans = carets.map { span(of: $0, in: text) }.sorted { $0.location < $1.location }
        var out: [NSRange] = []
        for span in spans {
            if let last = out.last, span.location < NSMaxRange(last) || (touching && span.location == NSMaxRange(last)) || span.location == last.location {
                out[out.count - 1] = NSUnionRange(last, span)
            } else {
                out.append(span)
            }
        }
        return out
    }

    /// The lines in a span, one after another (the empty line after a final break when the span is empty there).
    static func lines(in span: NSRange, of text: NSString) -> [TextLines.Bounds] {
        var out: [TextLines.Bounds] = []
        var at = span.location
        repeat {
            let line = TextLines.bounds(at: at, in: text)
            out.append(line)
            guard line.end > at else { break }
            at = line.end
        } while at < NSMaxRange(span)
        return out
    }

    // MARK: Duplicate

    /// JetBrains' Duplicate Line or Selection: an empty caret copies its line below and moves onto the copy at the
    /// same column; a selection is copied right after itself and the copy selected, so pressing again keeps adding.
    static func duplicate(in text: NSString, carets: [Caret], primary: Int, lineEnding: String) -> EditResult {
        var inserts: [Int: String] = [:]
        var order: [Int] = []
        func insert(_ string: String, at location: Int) {
            if inserts[location] == nil { order.append(location) }
            inserts[location, default: ""] += string
        }
        var copiedLines = Set<Int>()
        for caret in carets {
            if caret.isEmpty {
                let line = TextLines.bounds(at: caret.head, in: text)
                guard copiedLines.insert(line.start).inserted else { continue }
                let ending = line.hasBreak ? text.substring(with: NSRange(location: line.contentEnd, length: line.end - line.contentEnd)) : lineEnding
                insert(ending + text.substring(with: line.content), at: line.contentEnd)
            } else {
                insert(text.substring(with: caret.range), at: caret.end)
            }
        }
        let changes = order.sorted().map { TextChange(range: NSRange(location: $0, length: 0), text: inserts[$0]!) }
        let moved = carets.map { caret -> Caret in
            if caret.isEmpty {
                let line = TextLines.bounds(at: caret.head, in: text)
                let ending = line.hasBreak ? line.end - line.contentEnd : (lineEnding as NSString).length
                return Caret(TextChange.map(line.contentEnd, through: changes, after: false) + ending + caret.head - line.start)
            }
            let start = TextChange.map(caret.end, through: changes, after: false)
            return caret.anchor <= caret.head ? Caret(anchor: start, head: start + caret.range.length) : Caret(anchor: start + caret.range.length, head: start)
        }
        return EditResult(changes: changes, carets: moved, primary: primary)
    }

    // MARK: Delete

    /// Deletes every line a caret is on or a selection touches. The caret lands on the line that moves up, at the
    /// same visual column; deleting the last line takes the line break before it, and the caret goes up a line.
    static func delete(in text: NSString, carets: [Caret], primary: Int, tabWidth: Int) -> EditResult {
        let groups = groups(carets, in: text, touching: true)
        var changes: [TextChange] = []
        // Where each group's caret goes: a line in the text before, and the column wanted on it.
        var targets: [(line: TextLines.Bounds, column: Int)] = []
        for group in groups {
            let firstCaret = carets.first { NSLocationInRange($0.start, group) || $0.start == group.location } ?? Caret(group.location)
            let column = TextLines.column(of: firstCaret.head, in: text, tabWidth: tabWidth)
            let last = lines(in: group, of: text).last!
            if last.hasBreak {
                changes.append(TextChange(range: group, text: ""))
                targets.append((TextLines.bounds(at: NSMaxRange(group), in: text), column))
            } else if group.location > 0 {
                let previous = TextLines.bounds(at: group.location - 1, in: text)
                changes.append(TextChange(range: NSRange(location: previous.contentEnd, length: NSMaxRange(group) - previous.contentEnd), text: ""))
                targets.append((previous, column))
            } else {
                changes.append(TextChange(range: group, text: ""))
                targets.append((TextLines.Bounds(start: 0, contentEnd: 0, end: 0), 0))
            }
        }
        // Two groups can now meet at a line break taken from both sides: keep the changes apart.
        var merged: [TextChange] = []
        for change in changes where change.range.length > 0 {
            if let last = merged.last, change.range.location < NSMaxRange(last.range) {
                merged[merged.count - 1].range = NSUnionRange(last.range, change.range)
            } else {
                merged.append(change)
            }
        }
        let moved = targets.map { target -> Caret in
            let offset = TextLines.location(ofColumn: target.column, on: target.line, in: text, tabWidth: tabWidth) - target.line.start
            return Caret(TextChange.map(target.line.start, through: merged, after: false) + offset)
        }
        return EditResult(changes: merged, carets: moved, primary: min(primary, moved.count - 1))
    }

    // MARK: Move

    /// Swaps the lines each caret is on (or each selection touches) with the line above or below, carrying the
    /// carets along. Line breaks stay where they were, so a last line without one stays without one. A block
    /// already at the top (or bottom) stays; nil when nothing can move.
    static func move(in text: NSString, carets: [Caret], primary: Int, up: Bool) -> EditResult? {
        let groups = groups(carets, in: text, touching: true)
        var changes: [TextChange] = []
        // For each caret position inside a moved block: its line in the block and that line's new start.
        var relocate: [(old: NSRange, newStarts: [Int], lines: [TextLines.Bounds])] = []
        for group in groups {
            var lines = lines(in: group, of: text)
            if up {
                guard group.location > 0 else { continue }
                lines.insert(TextLines.bounds(at: group.location - 1, in: text), at: 0)
            } else {
                guard let last = lines.last, last.hasBreak else { continue }
                lines.append(TextLines.bounds(at: last.end, in: text))
            }
            let region = NSRange(location: lines.first!.start, length: lines.last!.end - lines.first!.start)
            // New order of the contents; the breaks keep their slots.
            let order = up ? Array(1..<lines.count) + [0] : [lines.count - 1] + Array(0..<(lines.count - 1))
            var out = ""
            var newStarts = [Int](repeating: 0, count: lines.count)
            var at = 0
            for (slot, source) in order.enumerated() {
                newStarts[source] = at
                let content = text.substring(with: lines[source].content)
                let ending = text.substring(with: NSRange(location: lines[slot].contentEnd, length: lines[slot].end - lines[slot].contentEnd))
                out += content + ending
                at += (content as NSString).length + (ending as NSString).length
            }
            changes.append(TextChange(range: region, text: out))
            relocate.append((region, newStarts, lines))
        }
        guard !changes.isEmpty else { return nil }
        func place(_ position: Int) -> Int {
            guard let block = relocate.first(where: { NSLocationInRange(position, $0.old) || (position == NSMaxRange($0.old) && !$0.lines.last!.hasBreak) }) else {
                return TextChange.map(position, through: changes, after: false)
            }
            let index = block.lines.lastIndex { $0.start <= position }!
            let line = block.lines[index]
            let base = TextChange.map(block.old.location, through: changes, after: false)
            return base + block.newStarts[index] + min(position - line.start, line.contentEnd - line.start)
        }
        let moved = carets.map { caret in Caret(anchor: place(caret.anchor), head: place(caret.head), goal: caret.goal) }
        return EditResult(changes: changes, carets: moved, primary: primary)
    }

    // MARK: Indent

    /// Every line a caret touches one level in (or out), as one step; blank lines stay as they are.
    static func shift(in text: NSString, carets: [Caret], primary: Int, inward: Bool, style: IndentStyle) -> EditResult? {
        var changes: [TextChange] = []
        for group in groups(carets, in: text, touching: true) {
            for line in lines(in: group, of: text) {
                let content = text.substring(with: line.content)
                if inward {
                    guard !TextLines.isBlank(line, in: text) else { continue }
                    changes.append(TextChange(range: NSRange(location: line.start, length: 0), text: style.unit))
                } else {
                    let removed = (content as NSString).length - (style.outdented(content) as NSString).length
                    if removed > 0 { changes.append(TextChange(range: NSRange(location: line.start, length: removed), text: "")) }
                }
            }
        }
        guard !changes.isEmpty else { return nil }
        return EditResult(changes: changes, mapping: carets, primary: primary)
    }
}
