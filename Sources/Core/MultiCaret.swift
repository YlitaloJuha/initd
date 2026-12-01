import Foundation

/// Editing at several carets at once, as VS Code and JetBrains IDEs do: each keystroke acts at every caret and is
/// one undo step. The rules here are pure (a text, the carets, what was pressed) so the text view only applies the
/// result. Carets are kept sorted and never overlap; `primary` is the one the view scrolls to and Esc keeps.
enum MultiCaret {
    // MARK: Keeping carets in order

    /// Sorted by where they start, with overlapping selections (and carets at the same place) merged into one.
    /// Two selections that only touch stay apart, so every occurrence of `aa` in `aaaa` can be selected.
    static func normalized(_ carets: [Caret], primary: Int) -> (carets: [Caret], primary: Int) {
        guard carets.count > 1 else { return (carets, 0) }
        let order = carets.indices.sorted { (carets[$0].start, carets[$0].end) < (carets[$1].start, carets[$1].end) }
        var out: [Caret] = []
        var newPrimary = 0
        var primaryPlaced = false
        for index in order {
            let caret = carets[index]
            if let last = out.last, caret.start < last.end || caret.start == last.start || (caret.start == last.end && (caret.isEmpty || last.isEmpty)) {
                let start = min(last.start, caret.start), end = max(last.end, caret.end)
                // The merged selection keeps the direction of the one followed (the primary), else the later one's.
                let keepsLast = index != primary && primaryPlaced && newPrimary == out.count - 1
                let forwards = keepsLast ? last.anchor <= last.head : caret.anchor <= caret.head
                out[out.count - 1] = forwards ? Caret(anchor: start, head: end) : Caret(anchor: end, head: start)
                if index == primary { newPrimary = out.count - 1 }
            } else {
                if index == primary { newPrimary = out.count }
                out.append(caret)
            }
            if index == primary { primaryPlaced = true }
        }
        return (out, newPrimary)
    }

    // MARK: Typing

    /// Types `string` at every caret, replacing what each selects. A single bracket or quote follows `pairs`
    /// (closing, typing over, wrapping); `inStringOrComment` says whether a place is inside a string or comment,
    /// where quotes are not closed.
    static func typing(_ string: String, in text: NSString, carets: [Caret], primary: Int, pairs: PairSet?, inStringOrComment: (Int) -> Bool = { _ in false }) -> EditResult {
        let units = Array(string.utf16)
        let edits = carets.map { caret -> CaretEdit in
            if units.count == 1, let pairs,
               let paired = BracketPairs.typing(units[0], in: text, caret: caret, pairs: pairs, inStringOrComment: inStringOrComment(caret.start)) {
                return paired
            }
            return CaretEdit(replacing: caret.range, with: string)
        }
        return EditResult(edits: edits, primary: primary)
    }

    /// Return at every caret: the line break and the indentation of the line up to the caret; between a pair of
    /// brackets the closer goes to a line of its own and the caret sits indented between them.
    static func newline(in text: NSString, carets: [Caret], primary: Int, indent: IndentStyle, lineEnding: String, pairs: PairSet?) -> EditResult {
        let edits = carets.map { caret -> CaretEdit in
            if caret.isEmpty, let pairs, let split = BracketPairs.newlineBetween(in: text, caret: caret.head, pairs: pairs, indent: indent, lineEnding: lineEnding) {
                return split
            }
            let line = TextLines.bounds(at: caret.start, in: text)
            let before = text.substring(with: NSRange(location: line.start, length: caret.start - line.start))
            return CaretEdit(replacing: caret.range, with: IndentStyle.newline(beforeCaret: before, lineEnding: lineEnding))
        }
        return EditResult(edits: edits, primary: primary)
    }

    /// Tab at every caret: the file's indentation unit (or spaces to the next stop). When a selection spans lines,
    /// every touched line is indented instead, as with one caret.
    static func tab(in text: NSString, carets: [Caret], primary: Int, indent: IndentStyle) -> EditResult {
        if carets.contains(where: { !$0.isEmpty && text.substring(with: $0.range).contains(where: \.isNewline) }) {
            return LineEdits.shift(in: text, carets: carets, primary: primary, inward: true, style: indent) ?? EditResult(carets: carets, primary: primary)
        }
        let edits = carets.map { caret -> CaretEdit in
            let line = TextLines.bounds(at: caret.start, in: text)
            let before = text.substring(with: NSRange(location: line.start, length: caret.start - line.start))
            return CaretEdit(replacing: caret.range, with: indent.tabInsertion(beforeCaret: before))
        }
        return EditResult(edits: edits, primary: primary)
    }

    /// Pastes `string` at every caret. When it has as many lines as there are carets, each caret gets one line
    /// (VS Code's `multiCursorPaste: spread`), so lines copied from several carets go back one per caret.
    static func paste(_ string: String, carets: [Caret], primary: Int) -> EditResult {
        var body = string
        if body.hasSuffix("\r\n") { body.removeLast(1) } else if body.hasSuffix("\n") || body.hasSuffix("\r") { body.removeLast() }
        let lines = body.components(separatedBy: CharacterSet(charactersIn: "\n")).map { $0.hasSuffix("\r") ? String($0.dropLast()) : $0 }
        let spread = carets.count > 1 && lines.count == carets.count
        let edits = carets.enumerated().map { index, caret in CaretEdit(replacing: caret.range, with: spread ? lines[index] : string) }
        return EditResult(edits: edits, primary: primary)
    }

    /// What Copy takes from several carets: each selection on a line of its own; when nothing is selected, each
    /// caret's whole line (as VS Code copies a line from an empty selection).
    static func copied(from text: NSString, carets: [Caret], lineEnding: String) -> String {
        if carets.allSatisfy(\.isEmpty) {
            var seen = Set<Int>()
            return carets.compactMap { caret -> String? in
                let line = TextLines.bounds(at: caret.head, in: text)
                guard seen.insert(line.start).inserted else { return nil }
                return text.substring(with: line.content) + lineEnding
            }.joined()
        }
        return carets.filter { !$0.isEmpty }.map { text.substring(with: $0.range) }.joined(separator: lineEnding)
    }

    // MARK: Deleting

    enum Deletion { case backward, forward, wordBackward, wordForward, toLineStart, toLineEnd }

    /// Deletes at every caret: a selection, else the character (or word, or rest of the line) beside the caret.
    /// Backspace between an empty pair (`(|)`, `"|"`) deletes both.
    static func delete(_ deletion: Deletion, in text: NSString, carets: [Caret], primary: Int, pairs: PairSet?) -> EditResult {
        let edits = carets.map { caret -> CaretEdit in
            if !caret.isEmpty { return CaretEdit(replacing: caret.range, with: "") }
            let at = caret.head
            let range: NSRange
            switch deletion {
            case .backward:
                guard at > 0 else { return .keep(caret) }
                if let pairs, let pair = BracketPairs.deletingPair(in: text, caret: at, pairs: pairs) { return CaretEdit(replacing: pair, with: "") }
                range = text.rangeOfComposedCharacterSequence(at: at - 1)
            case .forward:
                guard at < text.length else { return .keep(caret) }
                range = text.rangeOfComposedCharacterSequence(at: at)
            case .wordBackward:
                let start = wordBoundary(from: at, forward: false, in: text)
                range = NSRange(location: start, length: at - start)
            case .wordForward:
                let end = wordBoundary(from: at, forward: true, in: text)
                range = NSRange(location: at, length: end - at)
            case .toLineStart:
                let line = TextLines.bounds(at: at, in: text)
                range = at == line.start && at > 0 ? text.rangeOfComposedCharacterSequence(at: at - 1) : NSRange(location: line.start, length: at - line.start)
            case .toLineEnd:
                let line = TextLines.bounds(at: at, in: text)
                range = at == line.contentEnd ? NSRange(location: at, length: line.end - at) : NSRange(location: at, length: line.contentEnd - at)
            }
            return range.length == 0 ? .keep(caret) : CaretEdit(replacing: range, with: "")
        }
        return EditResult(edits: edits, primary: primary)
    }

    // MARK: Moving

    enum Motion { case left, right, wordLeft, wordRight, lineStart, lineEnd, up, down, documentStart, documentEnd }

    /// Moves every caret; `extend` moves only the head, growing or shrinking its selection (the ⇧ variants).
    /// Left and right without ⇧ first collapse a selection to its edge. Up and down keep each caret's goal column.
    static func move(_ motion: Motion, in text: NSString, carets: [Caret], primary: Int, extend: Bool, tabWidth: Int) -> EditResult {
        let moved = carets.map { caret -> Caret in
            if !extend, !caret.isEmpty {
                switch motion {
                case .left: return Caret(caret.start)
                case .right: return Caret(caret.end)
                default: break
                }
            }
            var goal: Int?
            let head: Int
            switch motion {
            case .left: head = caret.head > 0 ? text.rangeOfComposedCharacterSequence(at: caret.head - 1).location : 0
            case .right: head = caret.head < text.length ? NSMaxRange(text.rangeOfComposedCharacterSequence(at: caret.head)) : text.length
            case .wordLeft: head = wordBoundary(from: caret.head, forward: false, in: text)
            case .wordRight: head = wordBoundary(from: caret.head, forward: true, in: text)
            case .lineStart: head = TextLines.bounds(at: caret.head, in: text).start
            case .lineEnd: head = TextLines.bounds(at: caret.head, in: text).contentEnd
            case .documentStart: head = 0
            case .documentEnd: head = text.length
            case .up, .down:
                let column = caret.goal ?? TextLines.column(of: caret.head, in: text, tabWidth: tabWidth)
                goal = column
                let line = TextLines.bounds(at: caret.head, in: text)
                if motion == .up {
                    head = line.start == 0 ? 0 : TextLines.location(ofColumn: column, on: TextLines.bounds(at: line.start - 1, in: text), in: text, tabWidth: tabWidth)
                } else {
                    head = line.hasBreak ? TextLines.location(ofColumn: column, on: TextLines.bounds(at: line.end, in: text), in: text, tabWidth: tabWidth) : text.length
                }
            }
            return Caret(anchor: extend ? caret.anchor : head, head: head, goal: goal)
        }
        return EditResult(carets: moved, primary: primary)
    }

    /// Where ⌥← and ⌥→ stop: past any white space, then to the far end of a word or of a run of punctuation.
    static func wordBoundary(from location: Int, forward: Bool, in text: NSString) -> Int {
        var at = location
        if forward {
            while at < text.length, isSpace(text.character(at: at)) { at += 1 }
            guard at < text.length else { return at }
            let word = TextLines.isWord(text.character(at: at))
            while at < text.length, !isSpace(text.character(at: at)), TextLines.isWord(text.character(at: at)) == word { at += 1 }
        } else {
            while at > 0, isSpace(text.character(at: at - 1)) { at -= 1 }
            guard at > 0 else { return at }
            let word = TextLines.isWord(text.character(at: at - 1))
            while at > 0, !isSpace(text.character(at: at - 1)), TextLines.isWord(text.character(at: at - 1)) == word { at -= 1 }
        }
        return at
    }

    private static func isSpace(_ unit: unichar) -> Bool { TextLines.isBlank(unit) || TextLines.isLineBreak(unit) }

    // MARK: Adding carets

    /// A caret added at `location` (⌥-click), or the caret already there taken away, unless it is the last one.
    static func toggling(_ location: Int, carets: [Caret], primary: Int) -> EditResult {
        if carets.count > 1, let index = carets.firstIndex(where: { $0.isEmpty ? $0.head == location : NSLocationInRange(location, $0.range) }) {
            var rest = carets
            rest.remove(at: index)
            return EditResult(carets: rest, primary: min(index == primary ? rest.count - 1 : (primary > index ? primary - 1 : primary), rest.count - 1))
        }
        return EditResult(carets: carets + [Caret(location)], primary: carets.count)
    }

    /// One more caret on the line above or below the primary one, at its goal column (VS Code's ⌥⌘↑ and ⌥⌘↓).
    static func addingLine(below: Bool, in text: NSString, carets: [Caret], primary: Int, tabWidth: Int) -> EditResult {
        guard carets.indices.contains(primary) else { return EditResult(carets: carets, primary: primary) }
        // From the caret furthest in that direction, so pressing again keeps growing the column.
        let from = below ? carets.max { $0.head < $1.head }! : carets.min { $0.head < $1.head }!
        let column = from.goal ?? TextLines.column(of: from.head, in: text, tabWidth: tabWidth)
        let line = TextLines.bounds(at: from.head, in: text)
        let target: TextLines.Bounds
        if below {
            guard line.hasBreak else { return EditResult(carets: carets, primary: primary) }
            target = TextLines.bounds(at: line.end, in: text)
        } else {
            guard line.start > 0 else { return EditResult(carets: carets, primary: primary) }
            target = TextLines.bounds(at: line.start - 1, in: text)
        }
        var added = Caret(TextLines.location(ofColumn: column, on: target, in: text, tabWidth: tabWidth))
        added.goal = column
        return EditResult(carets: carets + [added], primary: carets.count)
    }

    /// A column (box) selection, as an ⌥-drag makes: on every line from the anchor's to the head's, from the anchor's
    /// visual column to the head's (each clamped to the line). Dragging straight down gives a caret on each line.
    static func column(in text: NSString, anchor: Int, anchorColumn: Int, head: Int, headColumn: Int, tabWidth: Int) -> EditResult {
        let lines = TextLines.lines(from: min(anchor, head), to: max(anchor, head), in: text)
        let carets = lines.map { line in
            Caret(anchor: TextLines.location(ofColumn: anchorColumn, on: line, in: text, tabWidth: tabWidth),
                  head: TextLines.location(ofColumn: headColumn, on: line, in: text, tabWidth: tabWidth))
        }
        return EditResult(carets: carets, primary: head >= anchor ? carets.count - 1 : 0)
    }

    // MARK: Occurrences

    /// The word at or just before `location`, if any.
    static func word(at location: Int, in text: NSString) -> NSRange? {
        var start = location, end = location
        while start > 0, TextLines.isWord(text.character(at: start - 1)) { start -= 1 }
        while end < text.length, TextLines.isWord(text.character(at: end)) { end += 1 }
        return end > start ? NSRange(location: start, length: end - start) : nil
    }

    /// JetBrains' ⌃G (VS Code's ⌘D). With an empty caret: the word under every empty caret is selected. Then each
    /// press adds the next occurrence of the primary selection's text after it, wrapping round the end; a whole
    /// word only matches whole words. Case matters. Nil when there is nothing to select or add.
    static func addingNextOccurrence(in text: NSString, carets: [Caret], primary: Int) -> EditResult? {
        guard carets.indices.contains(primary) else { return nil }
        if carets.contains(where: \.isEmpty) {
            let selected = carets.map { caret in caret.isEmpty ? word(at: caret.head, in: text).map(Caret.init) ?? caret : caret }
            return selected == carets ? nil : EditResult(carets: selected, primary: primary)
        }
        let needle = text.substring(with: carets[primary].range)
        let whole = isWholeWord(carets[primary].range, in: text)
        let from = NSMaxRange(carets[primary].range)
        let taken = Set(carets.map(\.start))
        for range in [NSRange(location: from, length: text.length - from), NSRange(location: 0, length: from)] {
            var search = range
            while search.length > 0 {
                let found = text.range(of: needle, options: .literal, range: search)
                guard found.location != NSNotFound else { break }
                if (!whole || isWholeWord(found, in: text)), !taken.contains(found.location) {
                    return EditResult(carets: carets + [Caret(found)], primary: carets.count)
                }
                search = NSRange(location: NSMaxRange(found), length: NSMaxRange(search) - NSMaxRange(found))
            }
        }
        return nil
    }

    /// JetBrains' ⌃⌘G (VS Code's ⇧⌘L): every occurrence of the primary selection's text (or of the word at the
    /// caret) selected. Nil when there is nothing to look for.
    static func selectingAllOccurrences(in text: NSString, carets: [Caret], primary: Int) -> EditResult? {
        guard carets.indices.contains(primary) else { return nil }
        let caret = carets[primary]
        guard let target = caret.isEmpty ? word(at: caret.head, in: text) : caret.range, target.length > 0 else { return nil }
        let needle = text.substring(with: target)
        let whole = isWholeWord(target, in: text)
        var found: [Caret] = []
        var newPrimary = 0
        var search = NSRange(location: 0, length: text.length)
        while search.length > 0 {
            let match = text.range(of: needle, options: .literal, range: search)
            guard match.location != NSNotFound else { break }
            if !whole || isWholeWord(match, in: text) {
                if match.location == target.location { newPrimary = found.count }
                found.append(Caret(match))
            }
            search = NSRange(location: NSMaxRange(match), length: NSMaxRange(search) - NSMaxRange(match))
        }
        return found.isEmpty ? nil : EditResult(carets: found, primary: newPrimary)
    }

    /// True when `range` holds only word characters and has none right outside it: a word on its own.
    static func isWholeWord(_ range: NSRange, in text: NSString) -> Bool {
        guard range.length > 0 else { return false }
        for at in range.location..<NSMaxRange(range) where !TextLines.isWord(text.character(at: at)) { return false }
        if range.location > 0, TextLines.isWord(text.character(at: range.location - 1)) { return false }
        if NSMaxRange(range) < text.length, TextLines.isWord(text.character(at: NSMaxRange(range))) { return false }
        return true
    }
}
