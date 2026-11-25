import Foundation

/// One line of a unified diff, with its numbers on each side and, for a changed line paired with its new version,
/// the ranges of the words that changed (UTF-16 offsets into `text`).
struct DiffLine: Equatable {
    enum Kind: Equatable { case context, added, removed, noNewline }

    var kind: Kind
    /// The line without its leading marker.
    var text: String
    var oldNumber: Int?
    var newNumber: Int?
    /// Changed words, when the line was paired with a similar line on the other side; empty when none are marked.
    var words: [NSRange] = []
}

/// One `@@` hunk.
struct DiffHunk: Equatable {
    var oldStart: Int
    var oldCount: Int
    var newStart: Int
    var newCount: Int
    /// Git's function context after the second `@@`, if any.
    var context: String
    /// The `@@ … @@` line as git wrote it.
    var header: String
    var lines: [DiffLine]

    /// "Lines 15–19": where the hunk sits in the new file (the old one for a pure deletion).
    var title: String {
        let start = newCount == 0 ? oldStart : newStart
        let count = newCount == 0 ? oldCount : newCount
        return count <= 1 ? "Line \(start)" : "Lines \(start)–\(start + count - 1)"
    }

    /// The hunk as patch text: its header and lines with their markers.
    var patchText: String {
        var out = header + "\n"
        for line in lines {
            switch line.kind {
            case .context: out += " " + line.text + "\n"
            case .added: out += "+" + line.text + "\n"
            case .removed: out += "-" + line.text + "\n"
            case .noNewline: out += "\\ No newline at end of file\n"
            }
        }
        return out
    }
}

/// One file of a unified diff.
struct DiffFile: Equatable {
    enum Status: String, Equatable { case modified, added, deleted, renamed }

    /// Repo-relative path on each side; nil for `/dev/null`.
    var oldPath: String?
    var newPath: String?
    var status: Status = .modified
    var binary = false
    /// Everything from `diff --git` to the first hunk, as git wrote it: what a patch for one hunk starts with.
    var headerLines: [String] = []
    var hunks: [DiffHunk] = []

    var path: String { newPath ?? oldPath ?? "" }
    var added: Int { hunks.reduce(0) { $0 + $1.lines.filter { $0.kind == .added }.count } }
    var removed: Int { hunks.reduce(0) { $0 + $1.lines.filter { $0.kind == .removed }.count } }

    /// A patch that holds only one hunk of this file, for `git apply`.
    func patch(for hunk: DiffHunk) -> String {
        headerLines.joined(separator: "\n") + "\n" + hunk.patchText
    }

    /// The git letter: M, A, D or R.
    var letter: String {
        switch status {
        case .modified: "M"
        case .added: "A"
        case .deleted: "D"
        case .renamed: "R"
        }
    }
}

/// Parses `git diff --no-color` output into files, hunks and numbered lines, and marks changed words. Foundation
/// only, so every case (renames, binaries, `\ No newline`, `/dev/null`) is tested.
enum DiffModel {
    static func parse(_ text: String) -> [DiffFile] {
        var files: [DiffFile] = []
        var file: DiffFile?
        var hunk: DiffHunk?
        var oldLine = 0, newLine = 0

        func closeHunk() {
            if let done = hunk { file?.hunks.append(done) }
            hunk = nil
        }
        func closeFile() {
            closeHunk()
            if var done = file {
                done.hunks = done.hunks.map(markWords)
                files.append(done)
            }
            file = nil
        }

        var lines = text.components(separatedBy: "\n")
        if lines.last == "" { lines.removeLast() }
        for line in lines {
            if line.hasPrefix("diff --git ") {
                closeFile()
                var started = DiffFile()
                started.headerLines = [line]
                let (a, b) = gitPaths(line)
                started.oldPath = a
                started.newPath = b
                file = started
                continue
            }
            guard file != nil else { continue }
            if hunk == nil, !line.hasPrefix("@@") {
                // The file's header: everything before its first hunk.
                file?.headerLines.append(line)
                if line.hasPrefix("--- ") { file?.oldPath = side(line.dropFirst(4)) }
                else if line.hasPrefix("+++ ") { file?.newPath = side(line.dropFirst(4)) }
                else if line.hasPrefix("new file mode") { file?.status = .added }
                else if line.hasPrefix("deleted file mode") { file?.status = .deleted }
                else if line.hasPrefix("rename from ") { file?.oldPath = String(line.dropFirst(12)); file?.status = .renamed }
                else if line.hasPrefix("rename to ") { file?.newPath = String(line.dropFirst(10)); file?.status = .renamed }
                else if line.hasPrefix("Binary files ") || line == "GIT binary patch" { file?.binary = true }
                continue
            }
            if line.hasPrefix("@@") {
                closeHunk()
                guard let parsed = hunkHeader(line) else { continue }
                hunk = DiffHunk(oldStart: parsed.oldStart, oldCount: parsed.oldCount, newStart: parsed.newStart, newCount: parsed.newCount,
                                context: parsed.context, header: line, lines: [])
                oldLine = parsed.oldStart
                newLine = parsed.newStart
                continue
            }
            let body = String(line.dropFirst())
            switch line.first {
            case "+":
                hunk?.lines.append(DiffLine(kind: .added, text: body, oldNumber: nil, newNumber: newLine))
                newLine += 1
            case "-":
                hunk?.lines.append(DiffLine(kind: .removed, text: body, oldNumber: oldLine, newNumber: nil))
                oldLine += 1
            case "\\":
                hunk?.lines.append(DiffLine(kind: .noNewline, text: body, oldNumber: nil, newNumber: nil))
            default:
                hunk?.lines.append(DiffLine(kind: .context, text: body, oldNumber: oldLine, newNumber: newLine))
                oldLine += 1
                newLine += 1
            }
        }
        closeFile()
        // A file whose side is /dev/null was added or deleted, whatever the mode lines said.
        return files.map { file in
            var file = file
            if file.oldPath == nil, file.newPath != nil { file.status = .added }
            if file.newPath == nil, file.oldPath != nil { file.status = .deleted }
            return file
        }
    }

    /// `@@ -15,4 +15,5 @@ func x()`: starts, counts (1 when left out) and the function context.
    static func hunkHeader(_ line: String) -> (oldStart: Int, oldCount: Int, newStart: Int, newCount: Int, context: String)? {
        let parts = line.components(separatedBy: "@@")
        guard parts.count >= 3 else { return nil }
        let ranges = parts[1].split(separator: " ")
        guard ranges.count >= 2, ranges[0].hasPrefix("-"), ranges[1].hasPrefix("+") else { return nil }
        func range(_ text: Substring) -> (Int, Int)? {
            let numbers = text.dropFirst().split(separator: ",", omittingEmptySubsequences: false)
            guard let start = Int(numbers[0]) else { return nil }
            let count = numbers.count > 1 ? Int(numbers[1]) ?? 1 : 1
            return (start, count)
        }
        guard let old = range(ranges[0]), let new = range(ranges[1]) else { return nil }
        let context = parts.dropFirst(2).joined(separator: "@@").trimmingCharacters(in: .whitespaces)
        return (old.0, old.1, new.0, new.1, context)
    }

    /// `--- a/src/x.ts` → "src/x.ts"; `/dev/null` → nil.
    private static func side(_ text: Substring) -> String? {
        var path = String(text).trimmingCharacters(in: .whitespaces)
        if path.hasPrefix("\""), path.hasSuffix("\""), path.count >= 2 { path = String(path.dropFirst().dropLast()) }
        if path == "/dev/null" { return nil }
        if path.hasPrefix("a/") || path.hasPrefix("b/") { path.removeFirst(2) }
        return path
    }

    /// The two paths of `diff --git a/x b/x`, for files with no `---` lines (binaries, mode changes).
    private static func gitPaths(_ line: String) -> (String?, String?) {
        let rest = line.dropFirst("diff --git ".count)
        guard let split = rest.range(of: " b/") else { return (nil, nil) }
        var a = String(rest[..<split.lowerBound])
        if a.hasPrefix("a/") { a.removeFirst(2) }
        let b = String(rest[split.upperBound...])
        return (a, b)
    }

    // MARK: Changed words

    /// Within each run of removed lines followed by added lines, pairs them by position and marks the words that
    /// differ, when the two lines are similar enough to be read as one line edited.
    static func markWords(_ hunk: DiffHunk) -> DiffHunk {
        var hunk = hunk
        var index = 0
        let lines = hunk.lines
        while index < lines.count {
            guard lines[index].kind == .removed else { index += 1; continue }
            var removedEnd = index
            while removedEnd < lines.count, lines[removedEnd].kind == .removed { removedEnd += 1 }
            var addedEnd = removedEnd
            while addedEnd < lines.count, lines[addedEnd].kind == .added { addedEnd += 1 }
            let pairs = min(removedEnd - index, addedEnd - removedEnd)
            for offset in 0..<pairs {
                let old = index + offset, new = removedEnd + offset
                if let (a, b) = wordChanges(lines[old].text, lines[new].text) {
                    hunk.lines[old].words = a
                    hunk.lines[new].words = b
                }
            }
            index = max(addedEnd, index + 1)
        }
        return hunk
    }

    /// How alike two lines must be (shared tokens over all tokens) for their changed words to be marked.
    static let similarity = 0.4

    /// The changed ranges in each line (UTF-16), or nil when the lines are too different to pair.
    static func wordChanges(_ old: String, _ new: String) -> ([NSRange], [NSRange])? {
        let a = tokens(old), b = tokens(new)
        guard !a.isEmpty, !b.isEmpty, a.count * b.count <= 250_000 else { return nil }
        // Longest common subsequence of tokens.
        var table = Array(repeating: Array(repeating: 0, count: b.count + 1), count: a.count + 1)
        for i in stride(from: a.count - 1, through: 0, by: -1) {
            for j in stride(from: b.count - 1, through: 0, by: -1) {
                table[i][j] = a[i].text == b[j].text ? table[i + 1][j + 1] + 1 : max(table[i + 1][j], table[i][j + 1])
            }
        }
        var keepA = Set<Int>(), keepB = Set<Int>()
        var i = 0, j = 0
        while i < a.count, j < b.count {
            if a[i].text == b[j].text { keepA.insert(i); keepB.insert(j); i += 1; j += 1 }
            else if table[i + 1][j] >= table[i][j + 1] { i += 1 }
            else { j += 1 }
        }
        let common = keepA.count
        guard Double(2 * common) / Double(a.count + b.count) >= similarity else { return nil }
        return (ranges(a, keeping: keepA), ranges(b, keeping: keepB))
    }

    private struct Token { var text: String; var range: NSRange }

    /// Words (letters, digits, underscore), runs of spaces, and single punctuation marks.
    private static func tokens(_ line: String) -> [Token] {
        let text = line as NSString
        var out: [Token] = []
        var index = 0
        func kind(_ unit: unichar) -> Int {
            guard let scalar = Unicode.Scalar(unit) else { return 1 }
            if CharacterSet.alphanumerics.contains(scalar) || scalar == "_" { return 1 }
            if CharacterSet.whitespaces.contains(scalar) { return 2 }
            return 3
        }
        while index < text.length {
            let first = kind(text.character(at: index))
            var end = index + 1
            if first != 3 { while end < text.length, kind(text.character(at: end)) == first { end += 1 } }
            let range = NSRange(location: index, length: end - index)
            out.append(Token(text: text.substring(with: range), range: range))
            index = end
        }
        return out
    }

    /// The ranges of tokens not kept, with neighbours merged; spaces between two changed words join them.
    private static func ranges(_ tokens: [Token], keeping kept: Set<Int>) -> [NSRange] {
        var out: [NSRange] = []
        for (index, token) in tokens.enumerated() where !kept.contains(index) {
            if let last = out.last, NSMaxRange(last) == token.range.location {
                out[out.count - 1] = NSRange(location: last.location, length: last.length + token.range.length)
            } else {
                out.append(token.range)
            }
        }
        return out
    }
}

// MARK: - Gutter marks

/// Which lines of a file changed since the last commit, from `git diff -U0`: for the reader's gutter.
struct GutterMarks: Equatable {
    enum Kind: Equatable { case added, modified }

    /// 1-based line numbers in the file as it is now.
    var lines: [Int: Kind] = [:]
    /// Lines after which something was deleted (0 means before the first line).
    var deletedAfter: Set<Int> = []
    var added = 0
    var removed = 0

    var isEmpty: Bool { lines.isEmpty && deletedAfter.isEmpty }

    /// From `git diff -U0 --no-color HEAD -- <path>`.
    static func parse(_ diff: String) -> GutterMarks {
        var marks = GutterMarks()
        for line in diff.split(separator: "\n", omittingEmptySubsequences: true) where line.hasPrefix("@@") {
            guard let h = DiffModel.hunkHeader(String(line)) else { continue }
            marks.added += h.newCount
            marks.removed += h.oldCount
            if h.newCount == 0 {
                marks.deletedAfter.insert(h.newStart)
            } else {
                let kind: Kind = h.oldCount == 0 ? .added : .modified
                for number in h.newStart..<(h.newStart + h.newCount) { marks.lines[number] = kind }
            }
        }
        return marks
    }

    /// A file git does not know yet: every line is new.
    static func allAdded(lines count: Int) -> GutterMarks {
        var marks = GutterMarks()
        guard count > 0 else { return marks }
        for number in 1...count { marks.lines[number] = .added }
        marks.added = count
        return marks
    }

    /// "+12 −3" for the breadcrumb; nil when nothing changed.
    var summary: String? {
        guard added > 0 || removed > 0 else { return nil }
        return "+\(added) −\(removed)"
    }
}
