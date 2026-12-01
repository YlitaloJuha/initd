import Foundation

/// Putting one hunk of a diff back as it was, in the text of the file as it is now, without git: so the result can
/// go through the editor's save rules (`SaveCheck`, `FileSave`) or into an open tab's unsaved text as one undo step,
/// instead of git writing the file behind the editor's back.
///
/// The hunk's new side (its context and added lines) must still be in the text, at its place or near it, as
/// `git apply` would look for it; otherwise the lines changed again since and nothing is reverted.
enum HunkRevert {
    /// How far from where the diff says it is the new side may have moved (lines added or removed above it since).
    static let searchReach = 2_000

    /// The two sides of a hunk as lines, and whether each ends without a line break at the end of the file.
    struct Sides: Equatable {
        var old: [String]
        var new: [String]
        var oldEndsFile = false
        var newEndsFile = false
    }

    static func sides(_ hunk: DiffHunk) -> Sides {
        var sides = Sides(old: [], new: [])
        var last: DiffLine.Kind?
        for line in hunk.lines {
            switch line.kind {
            case .context:
                sides.old.append(line.text)
                sides.new.append(line.text)
            case .removed: sides.old.append(line.text)
            case .added: sides.new.append(line.text)
            case .noNewline:
                // Says the line before it has no break after it: the end of the file on that line's side.
                if last == .removed || last == .context { sides.oldEndsFile = true }
                if last == .added || last == .context { sides.newEndsFile = true }
            }
            last = line.kind
        }
        return sides
    }

    /// The edit that reverts `hunk` in a text split by `VersionLines.split`, or nil when its lines are not there.
    static func edit(_ hunk: DiffHunk, in text: [String]) -> TextEdit? {
        let sides = sides(hunk)
        // git numbers an empty side by the line before it: "+4,0" is after line 4, which is index 4.
        let expected = sides.new.isEmpty ? hunk.newStart : hunk.newStart - 1
        guard let at = find(sides.new, endsFile: sides.newEndsFile, near: expected, in: text) else { return nil }
        var range = at..<(at + sides.new.count)
        var replacement = sides.old
        if sides.newEndsFile, !sides.oldEndsFile {
            // The old side ended with a line break where the new one ends the file without one.
            replacement.append("")
        } else if sides.oldEndsFile, !sides.newEndsFile {
            // The new side's last line ends with a break; the old one ended the file without it. Only the empty last
            // line may follow.
            guard range.upperBound == text.count - 1, text.last == "" else { return nil }
            range = at..<text.count
        }
        return TextEdit.replacing(lines: range, of: text, with: replacement)
    }

    /// The text with `hunk` reverted, or nil when its lines are not there any more.
    static func revert(_ hunk: DiffHunk, in text: String) -> String? {
        edit(hunk, in: VersionLines.split(text)).map { $0.applied(to: text) }
    }

    enum WriteBack: Equatable {
        case written
        /// The hunk's lines are not in the file any more: it changed again since.
        case changedSince
        /// Not text the editor could write back byte for byte (`TextFileFormat`).
        case notText
        /// The file changed on disk while it was being reverted; nothing was written.
        case conflict
        case failed(String)
    }

    /// Reverts one hunk in a file on disk as the editor saves: read, revert, and write only over what was read
    /// (`SaveCheck`), in one step (`FileSave`), in the file's own encoding and line endings (`TextFileFormat`). Call it
    /// off the main thread, and only when no open tab has unsaved edits to the file: those go into the tab instead.
    static func writeBack(_ hunk: DiffHunk, to url: URL) -> WriteBack {
        guard let base = try? Data(contentsOf: url) else { return .failed("The file is not there.") }
        guard let (text, format) = TextFileFormat.read(base) else { return .notText }
        guard let reverted = revert(hunk, in: text) else { return .changedSince }
        let data = format.write(reverted)
        guard SaveCheck.decide(base: base, disk: try? Data(contentsOf: url)) == .write else { return .conflict }
        do { try FileSave.write(data, to: url) } catch { return .failed(error.localizedDescription) }
        return .written
    }

    /// Where `lines` sit in `text`, looking at `expected` first, then ever further above and below it. Lines that end
    /// the file must be the last lines of the text.
    static func find(_ lines: [String], endsFile: Bool, near expected: Int, in text: [String]) -> Int? {
        func matches(_ at: Int) -> Bool {
            guard at >= 0, at + lines.count <= text.count else { return false }
            if endsFile, at + lines.count != text.count { return false }
            // A run of lines that does not end the file is followed by at least the empty line after its last break.
            if !endsFile, at + lines.count >= text.count { return false }
            for (offset, line) in lines.enumerated() where text[at + offset] != line { return false }
            return true
        }
        let start = min(max(expected, 0), max(text.count - 1, 0))
        if matches(start) { return start }
        for distance in 1...max(searchReach, 1) {
            let above = start - distance, below = start + distance
            if above < 0, below >= text.count { break }
            if matches(below) { return below }
            if matches(above) { return above }
        }
        return nil
    }
}

/// A diff's change blocks as hunks of their own: each run of removed and added lines with a few unchanged lines
/// around it, as `git diff -U3` would print them if they were far apart. The editor's diff asks git for the whole file
/// as one hunk; reverting or accepting one change of it needs just that change.
enum DiffHunks {
    static func changeBlocks(_ file: DiffFile, context: Int = 3) -> [DiffHunk] {
        file.hunks.flatMap { changeBlocks($0, context: context) }
    }

    static func changeBlocks(_ hunk: DiffHunk, context: Int = 3) -> [DiffHunk] {
        let lines = hunk.lines
        var out: [DiffHunk] = []
        var index = 0
        func isChange(_ at: Int) -> Bool { lines[at].kind == .added || lines[at].kind == .removed }
        while index < lines.count {
            guard isChange(index) else { index += 1; continue }
            var end = index
            // A "\ No newline" note belongs with the line before it.
            while end < lines.count, isChange(end) || lines[end].kind == .noNewline { end += 1 }
            var from = index, to = end, before = 0, after = 0
            while from > 0, before < context, lines[from - 1].kind == .context { from -= 1; before += 1 }
            while to < lines.count, after < context, lines[to].kind == .context || lines[to].kind == .noNewline {
                if lines[to].kind == .context { after += 1 }
                to += 1
            }
            if to < lines.count, lines[to].kind == .noNewline { to += 1 }
            let part = Array(lines[from..<to])
            let oldStart = part.first { $0.oldNumber != nil }?.oldNumber ?? max(0, (part.first?.newNumber ?? 1) - 1)
            let newStart = part.first { $0.newNumber != nil }?.newNumber ?? max(0, (part.first?.oldNumber ?? 1) - 1)
            // A side with no lines starts at the line before the change, as git writes it (the fallbacks above).
            let oldCount = part.filter { $0.kind == .context || $0.kind == .removed }.count
            let newCount = part.filter { $0.kind == .context || $0.kind == .added }.count
            out.append(DiffHunk(oldStart: oldStart, oldCount: oldCount, newStart: newStart, newCount: newCount, context: hunk.context,
                                header: "@@ -\(oldStart),\(oldCount) +\(newStart),\(newCount) @@", lines: part))
            index = end
        }
        return out
    }

    /// The same change wherever it moves in the file: its file and its lines, not their numbers. Accepting a change
    /// holds until it changes again.
    static func key(path: String, hunk: DiffHunk) -> String {
        OneShot.digest(["hunk", path] + hunk.lines.map { line in
            switch line.kind {
            case .context: " " + line.text
            case .added: "+" + line.text
            case .removed: "-" + line.text
            case .noNewline: "\\"
            }
        })
    }
}
