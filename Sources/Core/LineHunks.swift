import Foundation

/// A text as lines, for comparing two versions of it. It is split at `\n` only, so a CRLF line keeps its `\r` and
/// joining the lines with `\n` gives back the very same text; a text that ends with a line break has an empty last
/// line (the one an editor shows after the final break, without a number).
enum VersionLines {
    static func split(_ text: String) -> [String] {
        // NSString splits on UTF-16 units; a Swift `Character` split would read `\r\n` as one character and miss it.
        (text as NSString).components(separatedBy: "\n")
    }

    static func join(_ lines: [String]) -> String {
        lines.joined(separator: "\n")
    }

    /// Where each line starts, in UTF-16 units: one more entry than there are lines (the last is the text's length
    /// plus one, as if a break followed the last line).
    static func starts(_ lines: [String]) -> [Int] {
        var out = [0]
        out.reserveCapacity(lines.count + 1)
        var offset = 0
        for line in lines {
            offset += (line as NSString).length + 1
            out.append(offset)
        }
        return out
    }
}

/// One change to a text, as an editor applies it: replace `range` (UTF-16) with `replacement`. One of these is one
/// undo step.
struct TextEdit: Equatable {
    var range: NSRange
    var replacement: String

    func applied(to text: String) -> String {
        (text as NSString).replacingCharacters(in: range, with: replacement)
    }

    /// The edit that replaces lines `lines` of a text (as `VersionLines.split` gives them) with `new`. Joining the lines
    /// before, `new` and the lines after with `\n` gives the result, byte for byte, whatever the line endings.
    static func replacing(lines: Range<Int>, of text: [String], with new: [String]) -> TextEdit {
        let count = text.count
        let a = min(max(lines.lowerBound, 0), count), b = min(max(lines.upperBound, a), count)
        let starts = VersionLines.starts(text)
        let length = starts[count] - 1
        let joined = VersionLines.join(new)
        if a < b {
            if b < count {
                return TextEdit(range: NSRange(location: starts[a], length: starts[b] - starts[a]), replacement: new.isEmpty ? "" : joined + "\n")
            }
            if !new.isEmpty {
                return TextEdit(range: NSRange(location: starts[a], length: length - starts[a]), replacement: joined)
            }
            // The last lines go: the break before them goes too.
            let from = a > 0 ? starts[a] - 1 : 0
            return TextEdit(range: NSRange(location: from, length: length - from), replacement: "")
        }
        guard !new.isEmpty else { return TextEdit(range: NSRange(location: min(starts[a], length), length: 0), replacement: "") }
        if a < count { return TextEdit(range: NSRange(location: starts[a], length: 0), replacement: joined + "\n") }
        return TextEdit(range: NSRange(location: length, length: 0), replacement: "\n" + joined)
    }
}

/// One place where two versions of a text differ: lines `old` of the old version became lines `new` of the new one
/// (0-based line indexes, as `VersionLines.split` counts them). An empty range is lines added or deleted at that place.
struct LineHunk: Equatable {
    enum Kind: Equatable { case added, deleted, modified }

    var old: Range<Int>
    var new: Range<Int>
    var oldLines: [String]
    var newLines: [String]

    var kind: Kind { old.isEmpty ? .added : new.isEmpty ? .deleted : .modified }

    /// The first line (1-based) of the hunk in the new version; for a deletion, the line after which lines went (0:
    /// before the first line).
    var firstLine: Int { new.isEmpty ? new.lowerBound : new.lowerBound + 1 }
    /// The last line (1-based) of the hunk in the new version; equal to `firstLine` for a deletion.
    var lastLine: Int { new.isEmpty ? new.lowerBound : new.upperBound }

    /// "Line 12", "Lines 12–15"; "After line 12" for lines deleted.
    var title: String {
        switch kind {
        case .deleted: return new.lowerBound == 0 ? "Before line 1" : "After line \(new.lowerBound)"
        case .added, .modified: return new.count == 1 ? "Line \(firstLine)" : "Lines \(firstLine)–\(lastLine)"
        }
    }

    /// "2 lines added", "3 lines changed", "1 line deleted".
    var summary: String {
        func lines(_ n: Int) -> String { n == 1 ? "1 line" : "\(n) lines" }
        switch kind {
        case .added: return lines(new.count) + " added"
        case .deleted: return lines(old.count) + " deleted"
        case .modified: return old.count == new.count ? lines(new.count) + " changed" : "\(lines(old.count)) became \(new.count)"
        }
    }

    /// Whether the hunk shows on a line (1-based) of the new version: its lines, or for a deletion the line it follows
    /// (the first line when it went before it).
    func covers(line: Int) -> Bool {
        if new.isEmpty { return line == max(new.lowerBound, 1) }
        return line >= firstLine && line <= lastLine
    }

    /// Putting the old lines back, in the new version's text: one edit.
    func revert(in text: [String]) -> TextEdit {
        TextEdit.replacing(lines: new, of: text, with: oldLines)
    }
}

/// Line by line comparison of two versions of a text: what changed, as hunks in order. Used for the editor's change
/// marks against the last commit (live, as the file is edited) and for an inline edit's proposal against the lines
/// it replaces.
enum LineDiff {
    /// Past this many lines on each side, once the common start and end are set aside, the middle counts as one
    /// change: comparing two very different long texts line by line costs the square of their length.
    static let detailLimit = 20_000

    static func hunks(old: String, new: String) -> [LineHunk] {
        hunks(old: VersionLines.split(old), new: VersionLines.split(new))
    }

    static func hunks(old: [String], new: [String]) -> [LineHunk] {
        // The common start and end first: an edit usually touches a few lines of a long file.
        var prefix = 0
        while prefix < old.count, prefix < new.count, old[prefix] == new[prefix] { prefix += 1 }
        var suffix = 0
        while suffix < old.count - prefix, suffix < new.count - prefix, old[old.count - 1 - suffix] == new[new.count - 1 - suffix] { suffix += 1 }
        let oldMiddle = Array(old[prefix..<(old.count - suffix)])
        let newMiddle = Array(new[prefix..<(new.count - suffix)])
        if oldMiddle.isEmpty, newMiddle.isEmpty { return [] }
        if oldMiddle.isEmpty || newMiddle.isEmpty || oldMiddle.count + newMiddle.count > detailLimit {
            return [LineHunk(old: prefix..<(prefix + oldMiddle.count), new: prefix..<(prefix + newMiddle.count), oldLines: oldMiddle, newLines: newMiddle)]
        }

        var removed = Set<Int>(), inserted = Set<Int>()
        for change in newMiddle.difference(from: oldMiddle) {
            switch change {
            case .remove(let offset, _, _): removed.insert(offset)
            case .insert(let offset, _, _): inserted.insert(offset)
            }
        }
        var out: [LineHunk] = []
        var i = 0, j = 0
        while i < oldMiddle.count || j < newMiddle.count {
            let oldChanged = i < oldMiddle.count && removed.contains(i)
            let newChanged = j < newMiddle.count && inserted.contains(j)
            if !oldChanged, !newChanged {
                i += 1
                j += 1
                continue
            }
            let oldStart = i, newStart = j
            // Removed and added lines next to each other are one hunk, in whatever order the comparison gave them.
            while (i < oldMiddle.count && removed.contains(i)) || (j < newMiddle.count && inserted.contains(j)) {
                if i < oldMiddle.count, removed.contains(i) { i += 1 } else { j += 1 }
            }
            out.append(LineHunk(old: (prefix + oldStart)..<(prefix + i), new: (prefix + newStart)..<(prefix + j),
                                oldLines: Array(oldMiddle[oldStart..<i]), newLines: Array(newMiddle[newStart..<j])))
        }
        return out
    }

    /// The hunk shown on a line (1-based) of the new version, if any.
    static func hunk(at line: Int, in hunks: [LineHunk]) -> Int? {
        hunks.firstIndex { $0.covers(line: line) }
    }

    /// The next hunk below `line` (wrapping round to the first), or the previous one above it (wrapping to the last).
    static func hunk(after line: Int, in hunks: [LineHunk], forward: Bool) -> Int? {
        guard !hunks.isEmpty else { return nil }
        if forward { return hunks.firstIndex { $0.firstLine > line } ?? 0 }
        return hunks.lastIndex { $0.lastLine < line } ?? hunks.count - 1
    }
}

extension GutterMarks {
    /// The editor's change marks from hunks of the last commit's text against the text being edited.
    init(hunks: [LineHunk]) {
        self.init()
        for hunk in hunks {
            added += hunk.new.count
            removed += hunk.old.count
            switch hunk.kind {
            case .deleted: deletedAfter.insert(hunk.new.lowerBound)
            case .added: for line in hunk.new { lines[line + 1] = .added }
            case .modified: for line in hunk.new { lines[line + 1] = .modified }
            }
        }
    }
}
