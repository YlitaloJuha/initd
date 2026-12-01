import Foundation

/// One line that uses a name.
struct UsageHit: Equatable, Sendable {
    /// Relative to the repo.
    let path: String
    /// 1-based.
    let line: Int
    let text: String
    /// UTF-16 offset of the name in the line.
    let column: Int
    /// The line declares the name (it is in the symbol index there).
    var isDefinition = false
}

/// The usages in one file, as the Usages tool window lists them.
struct UsageGroup: Equatable, Sendable {
    let path: String
    var hits: [UsageHit]
    var hasDefinition: Bool { hits.contains(where: \.isDefinition) }
}

/// What a usages search found.
struct UsageReport: Equatable, Sendable {
    var word: String
    var groups: [UsageGroup]
    /// The limit was reached: there are more.
    var truncated = false
    var failed = false
    var seconds: Double = 0

    var count: Int { groups.reduce(0) { $0 + $1.hits.count } }
    var hits: [UsageHit] { groups.flatMap(\.hits) }
}

/// Find usages without a language server: every line where the name appears as a whole word (`git grep -w`), in the
/// files git lists (what .gitignore hides stays hidden), grouped by file, the declarations first. It cannot tell two
/// things of the same name apart; it can tell a declaration from a use.
enum Usages {
    /// Lines listed at most.
    static let limit = 2_000
    /// Lines per file at most, so one generated file cannot fill the list.
    static let perFile = 200

    static func arguments(for word: String, skipping: Set<String>) -> [String] {
        var arguments = ["git", "-c", "core.quotepath=off", "grep", "-n", "-z", "-I", "-F", "-w", "--untracked", "--no-color", "--full-name",
                         "--max-count=\(perFile)", "-e", word, "--", "."]
        for name in skipping.sorted() {
            arguments += [":(exclude,glob)**/\(name)", ":(exclude,glob)**/\(name)/**"]
        }
        return arguments
    }

    /// Searches the repo. Blocks: call it off the main thread.
    static func search(_ word: String, in root: URL, skipping: Set<String>, definitions: [SymbolHit], current: String?) -> UsageReport {
        let started = Date()
        let result = Subprocess.run(arguments(for: word, skipping: skipping), in: root)
        var hits: [GrepHit] = []
        var truncated = false
        var start = result.output.startIndex
        while let newline = result.output[start...].firstIndex(of: 10) {
            if let hit = GitGrep.parse(result.output[start..<newline]) {
                if hits.count >= limit { truncated = true; break }
                hits.append(hit)
            }
            start = result.output.index(after: newline)
        }
        var report = UsageReport(word: word, groups: group(hits, word: word, definitions: definitions, current: current), truncated: truncated)
        // 1 only means "no matches".
        report.failed = result.status > 1 || result.status < 0
        report.seconds = Date().timeIntervalSince(started)
        return report
    }

    /// Groups lines by file: files that declare the name first, then the file being read, then the rest by path;
    /// inside a file, the declaration first, then by line.
    static func group(_ hits: [GrepHit], word: String, definitions: [SymbolHit], current: String?) -> [UsageGroup] {
        let declared = Set(definitions.filter { $0.symbol.name == word }.map { "\($0.path):\($0.symbol.line)" })
        var order: [String] = []
        var byFile: [String: [UsageHit]] = [:]
        for hit in hits {
            // git grep's whole word counts `$` and other punctuation as a break; a name in an identifier like
            // `my-name` or `$name` is still its own word there. Keep what a reader would call the same name.
            guard let column = columns(of: word, in: hit.text).first else { continue }
            if byFile[hit.path] == nil { order.append(hit.path) }
            byFile[hit.path, default: []].append(UsageHit(path: hit.path, line: hit.line, text: hit.text, column: column,
                                                          isDefinition: declared.contains("\(hit.path):\(hit.line)")))
        }
        var groups = order.map { path in
            UsageGroup(path: path, hits: byFile[path]!.sorted { a, b in
                if a.isDefinition != b.isDefinition { return a.isDefinition }
                return a.line < b.line
            })
        }
        groups.sort { a, b in
            if a.hasDefinition != b.hasDefinition { return a.hasDefinition }
            let currentA = a.path == current, currentB = b.path == current
            if currentA != currentB { return currentA }
            return a.path.localizedStandardCompare(b.path) == .orderedAscending
        }
        return groups
    }

    /// Where `word` appears in `line` as a whole identifier (not inside a longer one), as UTF-16 offsets.
    static func columns(of word: String, in line: String) -> [Int] {
        let text = line as NSString
        let length = (word as NSString).length
        guard length > 0 else { return [] }
        var found: [Int] = []
        var from = 0
        while from < text.length {
            let range = text.range(of: word, options: .literal, range: NSRange(location: from, length: text.length - from))
            guard range.location != NSNotFound else { break }
            let before = range.location > 0 ? text.character(at: range.location - 1) : 32
            let after = NSMaxRange(range) < text.length ? text.character(at: NSMaxRange(range)) : 32
            if !CodeWords.isIdentifier(before), !CodeWords.isIdentifier(after) { found.append(range.location) }
            from = range.location + max(1, length)
        }
        return found
    }
}

/// Words in code: what counts as a name under the caret or the pointer.
enum CodeWords {
    static func isIdentifier(_ unit: unichar) -> Bool {
        (unit >= 97 && unit <= 122) || (unit >= 65 && unit <= 90) || (unit >= 48 && unit <= 57) || unit == 95 || unit == 36 || unit >= 128
    }

    /// The identifier at a UTF-16 offset, or just before it (the caret right after a word counts). Nil for a number,
    /// punctuation or space.
    static func identifier(at offset: Int, in text: NSString) -> NSRange? {
        guard text.length > 0 else { return nil }
        var index = min(max(0, offset), text.length)
        if index == text.length || !isIdentifier(text.character(at: index)) {
            guard index > 0, isIdentifier(text.character(at: index - 1)) else { return nil }
            index -= 1
        }
        var start = index, end = index + 1
        while start > 0, isIdentifier(text.character(at: start - 1)) { start -= 1 }
        while end < text.length, isIdentifier(text.character(at: end)) { end += 1 }
        let first = text.character(at: start)
        guard !(first >= 48 && first <= 57) else { return nil }
        return NSRange(location: start, length: end - start)
    }

    /// Words that are never anyone's definition: reserved words and literals of the languages navigated. Words that
    /// are keywords only in some places (`type`, `from`, `match`) are left out: they are often names too.
    static func isKeyword(_ word: String) -> Bool { keywords.contains(word) }

    private static let keywords: Set<String> = Set("""
        func class struct enum protocol extension actor typealias associatedtype init deinit subscript var let case \
        if else guard switch default for while repeat do try catch throw throws rethrows return break continue \
        import in is as where self Self super nil true false static private public internal fileprivate \
        final override mutating async await inout defer fallthrough \
        function const export new typeof instanceof void delete this null undefined interface implements extends yield \
        def lambda pass raise except finally with global nonlocal and or not None True False elif del assert \
        go chan goto fn impl trait pub mod use crate mut ref loop move dyn unsafe
        """.split(whereSeparator: { $0 == " " || $0 == "\n" }).map(String.init))
}
