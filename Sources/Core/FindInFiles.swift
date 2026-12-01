import Foundation

/// What Find in Files looks for: the text, how it matches (case, whole words, a regular expression) and in which
/// files (a mask of globs; `!` leaves some out). Git finds the lines, fast and in parallel (`git grep`); the matches
/// inside a line, their highlight and every replacement are worked out here with one `NSRegularExpression`, so what
/// is highlighted is exactly what Replace changes. Matching is line by line, as git's is: a match never spans lines.
struct FindQuery: Equatable, Codable {
    var text = ""
    var matchCase = false
    var wholeWord = false
    var regex = false
    /// "*.swift, !Tests/**": globs separated by commas; empty searches every file.
    var mask = ""

    var isEmpty: Bool { text.isEmpty }

    /// Git's idea of a word character, for whole words: a match may not have one right before or after it.
    private static let wordCharacter = "[A-Za-z0-9_]"

    /// The expression every match is found with. Throws when the text is not a regular expression.
    func expression() throws -> NSRegularExpression {
        var pattern = regex ? text : NSRegularExpression.escapedPattern(for: text)
        if wholeWord { pattern = "(?<!\(Self.wordCharacter))(?:\(pattern))(?!\(Self.wordCharacter))" }
        return try NSRegularExpression(pattern: pattern, options: matchCase ? [] : [.caseInsensitive])
    }

    /// Why the text is not a regular expression, in a few words; nil when it is one (or is not meant as one).
    var problem: String? {
        guard regex, !text.isEmpty else { return nil }
        do { _ = try expression() } catch { return "Not a valid regular expression" }
        return nil
    }

    // MARK: Git

    /// `git grep` for the query in the repo's tracked and untracked files (what .gitignore hides stays hidden, as do
    /// the skipped folders). `filesOnly` lists the files with a match, each ended by a NUL, for Replace All;
    /// otherwise each line is "path NUL number NUL text".
    func gitArguments(skipping: Set<String>, filesOnly: Bool = false, perFile: Int? = nil) -> [String] {
        var arguments = ["git", "-c", "core.quotepath=off", "grep", "-I", "--untracked", "--no-color", "--full-name", "-z"]
        arguments.append(filesOnly ? "-l" : "-n")
        if let perFile, !filesOnly { arguments.append("--max-count=\(perFile)") }
        if !matchCase { arguments.append("-i") }
        if wholeWord { arguments.append("-w") }
        // Perl-style expressions are the nearest to ICU's (\d, \b, lookarounds); plain text is matched as typed.
        arguments.append(regex ? "-P" : "-F")
        arguments += ["-e", text, "--"]
        arguments += Self.pathspecs(mask)
        for name in skipping.sorted() {
            arguments += [":(exclude,glob)**/\(name)", ":(exclude,glob)**/\(name)/**"]
        }
        return arguments
    }

    /// The mask's globs as git pathspecs. A glob without a slash matches a file name in any folder ("*.ts"); one
    /// with a slash matches from the repo's top ("src/**/*.ts"). "!" before a glob leaves those files out.
    static func pathspecs(_ mask: String) -> [String] {
        var includes: [String] = [], excludes: [String] = []
        for glob in globs(mask) {
            let excluded = glob.hasPrefix("!")
            let body = excluded ? String(glob.dropFirst()) : glob
            guard !body.isEmpty else { continue }
            let rooted = body.contains("/") ? String(body.drop { $0 == "/" }) : "**/" + body
            if excluded { excludes.append(":(exclude,glob)" + rooted) } else { includes.append(":(glob)" + rooted) }
        }
        return (includes.isEmpty ? ["."] : includes) + excludes
    }

    private static func globs(_ mask: String) -> [String] {
        mask.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }

    /// Whether the mask lets a file (its path inside the repo) through, as git's pathspecs would. For files searched
    /// here rather than by git: open files with unsaved edits.
    func maskAllows(_ path: String) -> Bool {
        var included: Bool?
        for glob in Self.globs(mask) {
            let excluded = glob.hasPrefix("!")
            let body = excluded ? String(glob.dropFirst()) : glob
            guard !body.isEmpty else { continue }
            let rooted = body.contains("/") ? String(body.drop { $0 == "/" }) : "**/" + body
            let matches = Glob.matches(rooted, path)
            if excluded {
                if matches { return false }
            } else {
                included = (included ?? false) || matches
            }
        }
        return included ?? true
    }
}

/// Git's `:(glob)` pathspec rules for one pattern: `*` and `?` stay within a folder, `**/` is any number of
/// folders, `/**` everything inside.
enum Glob {
    static func matches(_ pattern: String, _ path: String) -> Bool {
        guard let expression = try? NSRegularExpression(pattern: "^" + regex(pattern) + "$") else { return false }
        return expression.firstMatch(in: path, range: NSRange(path.startIndex..., in: path)) != nil
    }

    static func regex(_ pattern: String) -> String {
        var out = ""
        var characters = Array(pattern)[...]
        while let character = characters.first {
            characters = characters.dropFirst()
            switch character {
            case "*":
                if characters.first == "*" {
                    characters = characters.dropFirst()
                    if characters.first == "/" {
                        characters = characters.dropFirst()
                        out += "(?:.*/)?"
                    } else {
                        out += ".*"
                    }
                } else {
                    out += "[^/]*"
                }
            case "?": out += "[^/]"
            default: out += NSRegularExpression.escapedPattern(for: String(character))
            }
        }
        return out
    }
}

/// The query compiled once, for every line and file of a search.
struct FindMatcher {
    let query: FindQuery
    let expression: NSRegularExpression

    init(_ query: FindQuery) throws {
        self.query = query
        expression = try query.expression()
    }

    /// The matches in one line, as UTF-16 ranges of it. Empty matches (`^`, `x*`) are left out: there is nothing
    /// to show or replace.
    func ranges(in line: String) -> [NSRange] {
        ranges(in: line as NSString, within: NSRange(location: 0, length: (line as NSString).length)).map(\.range)
    }

    /// The matches inside `range` of `text`, which is one line: the anchors and lookarounds see the line's ends.
    private func ranges(in text: NSString, within range: NSRange) -> [NSTextCheckingResult] {
        expression.matches(in: text as String, range: range).filter { $0.range.length > 0 }
    }

    /// What one match turns into: the template with `$1` and the like filled in for a regular expression, the
    /// replacement as typed otherwise.
    private func replacement(for match: NSTextCheckingResult, in text: String, template: String) -> String {
        query.regex ? expression.replacementString(for: match, in: text, offset: 0, template: template) : template
    }

    /// A line's matches with what each becomes, for the replace preview.
    func preview(_ line: String, replacement template: String) -> [(range: NSRange, replacement: String)] {
        let text = line as NSString
        return ranges(in: text, within: NSRange(location: 0, length: text.length)).map { ($0.range, replacement(for: $0, in: line, template: template)) }
    }

    /// One change Replace makes: the matched range of the file's text, what goes there, and its line (1-based).
    struct Edit: Equatable {
        let range: NSRange
        let replacement: String
        let line: Int
    }

    /// Every replacement in a file's text, line by line, first to last. `lines` keeps only those lines (one line's
    /// Replace); `excluding` skips lines the user dismissed.
    func edits(in text: String, replacement template: String, lines: Set<Int>? = nil, excluding: Set<Int> = []) -> [Edit] {
        let string = text as NSString
        var edits: [Edit] = []
        var number = 0
        string.enumerateSubstrings(in: NSRange(location: 0, length: string.length), options: [.byLines, .substringNotRequired]) { _, line, _, _ in
            number += 1
            if let lines, !lines.contains(number) { return }
            if excluding.contains(number) || line.length == 0 { return }
            for match in self.ranges(in: string, within: line) {
                edits.append(Edit(range: match.range, replacement: self.replacement(for: match, in: text, template: template), line: number))
            }
        }
        return edits
    }

    /// The lines of a file's text that match, as result rows: for an open file whose unsaved text is searched here
    /// rather than by git. At most `limit` lines.
    func hits(in text: String, path: String, limit: Int) -> [FindHit] {
        var hits: [FindHit] = []
        var number = 0
        (text as NSString).enumerateSubstrings(in: NSRange(location: 0, length: (text as NSString).length), options: .byLines) { line, _, _, stop in
            number += 1
            guard let line else { return }
            let ranges = self.ranges(in: line)
            if !ranges.isEmpty { hits.append(FindHit(path: path, line: number, text: line, ranges: ranges)) }
            if hits.count >= limit { stop.pointee = true }
        }
        return hits
    }

    /// The text with the edits made (they come first to last and never overlap).
    static func apply(_ edits: [Edit], to text: String) -> String {
        let out = NSMutableString(string: text)
        for edit in edits.reversed() { out.replaceCharacters(in: edit.range, with: edit.replacement) }
        return out as String
    }
}

// MARK: - Results

/// One line with a match, as a row of the results.
struct FindHit: Equatable, Identifiable {
    /// Inside the repo.
    let path: String
    /// 1-based.
    let line: Int
    let text: String
    /// The matches in `text`, UTF-16.
    let ranges: [NSRange]

    var id: String { "\(path):\(line)" }
}

/// One file's hits, in line order.
struct FindFile: Equatable, Identifiable {
    let path: String
    var hits: [FindHit]

    var id: String { path }
    var name: String { (path as NSString).lastPathComponent }
    var folder: String { (path as NSString).deletingLastPathComponent }
    var matchCount: Int { hits.reduce(0) { $0 + $1.ranges.count } }
}

/// The results so far, grouped by file in the order the files came in, and the words that sum them up.
struct FindResults: Equatable {
    private(set) var files: [FindFile] = []
    private var index: [String: Int] = [:]
    /// The search stopped at its limit: there are more matches than shown.
    var limited = false

    var isEmpty: Bool { files.isEmpty }
    var hitCount: Int { files.reduce(0) { $0 + $1.hits.count } }
    var matchCount: Int { files.reduce(0) { $0 + $1.matchCount } }

    mutating func add(_ hits: [FindHit]) {
        for hit in hits {
            if let at = index[hit.path] {
                // A file searched again (an open file's unsaved text) replaces a line git found in it.
                if let same = files[at].hits.firstIndex(where: { $0.line == hit.line }) {
                    files[at].hits[same] = hit
                } else {
                    files[at].hits.append(hit)
                }
            } else {
                index[hit.path] = files.count
                files.append(FindFile(path: hit.path, hits: [hit]))
            }
        }
    }

    /// Drops a file's hits (it is searched from its unsaved text instead, or the user dismissed it).
    mutating func remove(path: String) {
        guard let at = index[path] else { return }
        files.remove(at: at)
        index = Dictionary(uniqueKeysWithValues: files.enumerated().map { ($0.element.path, $0.offset) })
    }

    /// Drops one line (dismissed); a file left with none goes too.
    mutating func remove(path: String, line: Int) {
        guard let at = index[path] else { return }
        files[at].hits.removeAll { $0.line == line }
        if files[at].hits.isEmpty { remove(path: path) }
    }

    func file(_ path: String) -> FindFile? { index[path].map { files[$0] } }

    /// "12 matches in 4 files"; "No matches"; with "more than" when the search stopped at its limit.
    var summary: String {
        guard !files.isEmpty else { return "No matches" }
        return (limited ? "More than " : "") + Self.count(matchCount, "match", "matches") + " in " + Self.count(files.count, "file", "files")
    }

    /// "1 file", "1,204 files".
    static func count(_ n: Int, _ one: String, _ many: String) -> String {
        n == 1 ? "1 \(one)" : TipText.grouped(n) + " " + many
    }
}

// MARK: - Excerpts

/// A result line as a row shows it: leading space trimmed, at most `width` characters, starting no more than `lead`
/// characters before the first match so it shows in a narrow panel, and the matches marked. With replacements (the
/// preview), each match shows struck out and what it becomes after it.
struct FindExcerpt: Equatable {
    enum Kind: Equatable { case plain, match, removed, inserted }

    struct Segment: Equatable {
        let text: String
        let kind: Kind
    }

    let segments: [Segment]

    var text: String { segments.map(\.text).joined() }

    /// - Parameters:
    ///   - matches: UTF-16 ranges in `line`, in order.
    ///   - replacements: what each match becomes, one per match, for the preview; nil shows the matches only.
    static func make(_ line: String, matches: [NSRange], replacements: [String]? = nil, width: Int = 160, lead: Int = 24) -> FindExcerpt {
        let text = line as NSString
        let length = text.length
        var start = 0
        while start < length, let scalar = UnicodeScalar(text.character(at: start)), scalar == " " || scalar == "\t" { start += 1 }
        var cutBefore = false
        // Keep the first match in view: start a little before it when it is further in than that.
        if let first = matches.first, first.location - lead > start {
            start = text.rangeOfComposedCharacterSequence(at: first.location - lead).location
            cutBefore = true
        }
        var end = length
        var cutAfter = false
        if end - start > width {
            end = text.rangeOfComposedCharacterSequence(at: start + width - 1).location
            cutAfter = true
        }
        var segments: [Segment] = []
        func add(_ range: NSRange, _ kind: Kind) {
            let clipped = NSIntersectionRange(range, NSRange(location: start, length: max(0, end - start)))
            guard clipped.length > 0 else { return }
            segments.append(Segment(text: text.substring(with: clipped), kind: kind))
        }
        if cutBefore { segments.append(Segment(text: "…", kind: .plain)) }
        var at = start
        for (number, match) in matches.enumerated() where NSMaxRange(match) > start && match.location < end {
            add(NSRange(location: at, length: max(0, match.location - at)), .plain)
            if let replacements, number < replacements.count {
                add(match, .removed)
                if !replacements[number].isEmpty { segments.append(Segment(text: replacements[number], kind: .inserted)) }
            } else {
                add(match, .match)
            }
            at = max(at, NSMaxRange(match))
        }
        add(NSRange(location: at, length: max(0, end - at)), .plain)
        if cutAfter { segments.append(Segment(text: "…", kind: .plain)) }
        return FindExcerpt(segments: segments)
    }
}
