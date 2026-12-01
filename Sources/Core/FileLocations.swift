import Foundation

/// A place in a file as a compiler, a test runner or a stack trace prints it: the path as written, the line and
/// column when given (1-based), and where in the printed line it is written (UTF-16), which is the part a click opens.
struct FileLocation: Equatable {
    /// How it was written, which says something about the line it is in (a Python frame, a Node stack frame…).
    enum Style: Equatable { case python, paren, colon, bare }

    var path: String
    var line: Int?
    var column: Int?
    var range: NSRange
    var style: Style

    init(path: String, line: Int? = nil, column: Int? = nil, range: NSRange, style: Style) {
        self.path = path
        self.line = line
        self.column = column
        self.range = range
        self.style = style
    }
}

/// An error or a warning a run printed about a line of a file. The path is resolved (absolute, and the file exists).
struct Diagnostic: Hashable {
    enum Severity: String, Hashable { case error, warning }

    var path: String
    var line: Int
    var column: Int?
    var severity: Severity
    var message: String
}

/// Finds the places in files that tools print, in the forms they print them:
///
///   src/cart.ts:12:5: error: …           Swift, clang, gcc, Go, Rust (`--> src/main.rs:2:5`), mypy, ruff, Xcode
///   src/cart.ts(12,5): error TS2322: …   TypeScript, MSVC, C#
///   File "scripts/seed.py", line 12      Python tracebacks
///   at total (src/cart.js:12:5)          Node and Jest stack frames, `file://` ones too
///   tests/test_seed.py::test_total       pytest, and any path on its own
///
/// Nothing here looks at the disk: the caller keeps the places whose file exists (`PathResolver`).
enum FileLocations {
    /// The characters a path written in output is made of: no spaces, quotes, brackets or the separators around it.
    private static let pathCharacters = #"[^\s:()\[\]{}<>"'`,;|*?!=#]"#
    /// A place starts at the start of a word: after a space, a quote, a bracket or `=`.
    private static let wordStart = #"(?<![^\s"'(\[=])"#

    private static let python = try! NSRegularExpression(pattern: #"File "([^"\n]+)", line (\d+)"#)
    private static let paren = try! NSRegularExpression(pattern: wordStart + "(" + pathCharacters + #"+\.[A-Za-z0-9_]+)\((\d+)(?:,\s?(\d+))?\)"#)
    private static let colon = try! NSRegularExpression(pattern: wordStart + "((?:file://)?" + pathCharacters + #"+):(\d+)(?::(\d+))?(?!\d)"#)
    private static let bare = try! NSRegularExpression(pattern: wordStart + "((?:file://)?" + pathCharacters + "+)")
    private static let scheme = try! NSRegularExpression(pattern: #"[A-Za-z][A-Za-z0-9+.-]*://\S+"#)

    /// Every place written in a line, left to right. A line number only counts after something that can be a path:
    /// it has a `/` or a file extension, so "12:30:45" and "localhost:8000" are not places.
    static func find(in line: String) -> [FileLocation] {
        let text = line as NSString
        guard text.length > 0, text.length < 4000 else { return [] }
        let whole = NSRange(location: 0, length: text.length)
        var found: [FileLocation] = []
        // Web addresses are not paths, and neither is anything inside them (`file://` is, when it names a file).
        var taken: [NSRange] = scheme.matches(in: line, range: whole).map(\.range).filter { !text.substring(with: $0).hasPrefix("file://") }

        func free(_ range: NSRange) -> Bool { !taken.contains { NSIntersectionRange($0, range).length > 0 } }
        func number(_ match: NSTextCheckingResult, _ group: Int) -> Int? {
            let range = match.range(at: group)
            return range.location == NSNotFound ? nil : Int(text.substring(with: range))
        }
        func add(_ location: FileLocation) {
            found.append(location)
            taken.append(location.range)
        }

        for match in python.matches(in: line, range: whole) where free(match.range) {
            let path = text.substring(with: match.range(at: 1))
            // `"x.py", line 12`: from the opening quote, so the link reads as the place.
            let start = match.range(at: 1).location - 1
            add(FileLocation(path: path, line: number(match, 2), range: NSRange(location: start, length: NSMaxRange(match.range) - start), style: .python))
        }
        for match in paren.matches(in: line, range: whole) where free(match.range) {
            let path = text.substring(with: match.range(at: 1))
            guard looksLikePath(path) else { continue }
            add(FileLocation(path: path, line: number(match, 2), column: number(match, 3), range: match.range, style: .paren))
        }
        for match in colon.matches(in: line, range: whole) where free(match.range) {
            let path = cleaned(text.substring(with: match.range(at: 1)))
            guard looksLikePath(path) else { continue }
            add(FileLocation(path: path, line: number(match, 2), column: number(match, 3), range: match.range, style: .colon))
        }
        for match in bare.matches(in: line, range: whole) where free(match.range) {
            var range = match.range
            var written = text.substring(with: range)
            // A sentence's full stop, or the colon pytest puts after a test's file, is not part of the path.
            while let last = written.last, ".,:".contains(last) {
                written.removeLast()
                range.length -= 1
            }
            let path = cleaned(written)
            guard looksLikePath(path), !path.hasPrefix("-") else { continue }
            add(FileLocation(path: path, range: range, style: .bare))
        }
        return found.sorted { $0.range.location < $1.range.location }
    }

    /// Something that can name a file: a `/` in it, or a name with an extension ("README.md", not "v1.2" or "e.g").
    static func looksLikePath(_ path: String) -> Bool {
        guard !path.isEmpty, path.count < 400, path.rangeOfCharacter(from: .letters) != nil, !path.hasSuffix(".") else { return false }
        if path.contains("/") { return path != "/" && !path.hasPrefix("//") }
        guard let dot = path.lastIndex(of: "."), dot != path.startIndex else { return false }
        let ext = path[path.index(after: dot)...]
        return (1...10).contains(ext.count) && ext.first!.isLetter && ext.allSatisfy { $0.isLetter || $0.isNumber }
    }

    /// `file:///x/y.js` as the path it names.
    private static func cleaned(_ path: String) -> String {
        guard path.hasPrefix("file://") else { return path }
        let rest = String(path.dropFirst("file://".count))
        return rest.removingPercentEncoding ?? rest
    }
}

/// Where a path printed by a run points: tried as written when absolute, else against each folder in turn (the
/// run's own folder first, then the repo). Only files count, never folders.
struct PathResolver {
    let bases: [String]
    /// True when there is a file (not a folder) at the absolute path.
    let isFile: (String) -> Bool

    func resolve(_ written: String) -> String? {
        var path = written
        if path.hasPrefix("~/") { path = NSHomeDirectory() + path.dropFirst(1) }
        if path.hasPrefix("/") {
            let normal = Self.normal(path)
            return isFile(normal) ? normal : nil
        }
        for base in bases {
            let normal = Self.normal((base as NSString).appendingPathComponent(path))
            if isFile(normal) { return normal }
        }
        return nil
    }

    /// `.` and `..` worked out, without asking the disk.
    static func normal(_ path: String) -> String {
        URL(fileURLWithPath: path).standardizedFileURL.path
    }
}

/// A place in a file as a link: a file URL whose fragment holds the line and column ("L12C5", or "L12").
enum FileLocationLink {
    static func url(path: String, line: Int?, column: Int?) -> URL {
        var components = URLComponents(url: URL(fileURLWithPath: path), resolvingAgainstBaseURL: false)
        if let line { components?.fragment = "L\(line)" + (column.map { "C\($0)" } ?? "") }
        return components?.url ?? URL(fileURLWithPath: path)
    }

    /// The line and column in a file link's fragment ("L12C5", "L12"); nil for a fragment that is something else.
    static func place(_ fragment: String?) -> (line: Int, column: Int?)? {
        guard let fragment, fragment.hasPrefix("L") else { return nil }
        let parts = fragment.dropFirst().split(separator: "C", maxSplits: 1, omittingEmptySubsequences: false)
        guard let line = parts.first.flatMap({ Int($0) }) else { return nil }
        return (line, parts.count > 1 ? Int(parts[1]) : nil)
    }
}

/// Reads a run's output line by line: the places in each line whose file exists, and the errors and warnings, in
/// every form `FileLocations` knows. Some tools say what went wrong on one line and where on another (Rust's
/// `-->`, a Python traceback's last frame, the first frame of a Node stack inside the project, ESLint's file then
/// its rows), so the scanner remembers what it has read so far. One scanner per run, fed in order.
struct OutputScanner {
    struct Line: Equatable {
        /// The places whose file exists, their paths absolute.
        var links: [FileLocation] = []
        var diagnostics: [Diagnostic] = []
    }

    private let resolve: (String) -> String?
    /// Every diagnostic reported so far, so the same one printed twice (once per architecture, say) counts once.
    private var seen = Set<Diagnostic>()
    /// Rust's "error[E0425]: …", waiting for its `-->`.
    private var rustHeader: (Diagnostic.Severity, String)?
    /// The last frame of a Python traceback that is in the project.
    private var pythonFrame: FileLocation?
    private var inTraceback = false
    /// A JavaScript error ("TypeError: …") or a Jest test ("● Cart › sums lines"), waiting for its first frame.
    private var scriptError: String?
    private var scriptErrorAge = 0
    /// The file ESLint's stylish format is listing.
    private var lintFile: String?
    /// pytest's `E   assert 3 == 2` lines, to say what the `file:line: AssertionError` that follows means.
    private var pytestDetail: [String] = []

    static let messageLimit = 400

    /// `resolve` gives the absolute path of a file that exists, or nil (`PathResolver.resolve`, usually cached).
    init(resolve: @escaping (String) -> String?) {
        self.resolve = resolve
    }

    private static let rustHeaderPattern = try! NSRegularExpression(pattern: #"^(error|warning)(?:\[[A-Za-z]*\d+\])?: (.+)$"#)
    private static let scriptErrorPattern = try! NSRegularExpression(pattern: #"^\s*(?:Uncaught\s+)?(?:[A-Z]\w*(?:Error|Exception)|Error)(?:\s*\[[\w-]+\])?:\s*\S.*$"#)
    private static let pythonException = try! NSRegularExpression(pattern: #"^[A-Za-z_][\w.]*(?::\s?.*)?$"#)
    private static let lintRow = try! NSRegularExpression(pattern: #"^\s+(\d+):(\d+)\s+(error|warning)\s+(.+?)(?:\s{2,}\S+)?\s*$"#)

    mutating func scan(_ text: String) -> Line {
        var out = Line()
        for var location in FileLocations.find(in: text) {
            guard let path = resolve(location.path) else { continue }
            location.path = path
            out.links.append(location)
        }
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        let ns = text as NSString
        let whole = NSRange(location: 0, length: ns.length)
        func emit(_ location: FileLocation, _ severity: Diagnostic.Severity, _ message: String) {
            guard let line = location.line else { return }
            let diagnostic = Diagnostic(path: location.path, line: line, column: location.column, severity: severity, message: Self.tidy(message))
            guard !diagnostic.message.isEmpty, seen.insert(diagnostic).inserted else { return }
            out.diagnostics.append(diagnostic)
        }
        let placed = out.links.filter { $0.line != nil }
        let firstPlaced = placed.first

        // Python: frames, then the exception on a line of its own at the left edge.
        if text.hasPrefix("Traceback (most recent call last)") {
            inTraceback = true
            pythonFrame = nil
            return out
        }
        if let frame = out.links.first(where: { $0.style == .python }) {
            inTraceback = true
            if !frame.path.contains("/site-packages/"), !frame.path.contains("/lib/python") { pythonFrame = frame }
            return out
        }
        if inTraceback {
            if text.first?.isWhitespace == true || trimmed.isEmpty { return out } // a frame's code, or its caret
            inTraceback = false
            if let frame = pythonFrame, Self.pythonException.firstMatch(in: text, range: whole) != nil {
                emit(frame, .error, trimmed)
                pythonFrame = nil
                scriptError = nil
                return out
            }
            pythonFrame = nil
        }

        // Rust: the header first, its place on the `-->` line under it.
        if let match = Self.rustHeaderPattern.firstMatch(in: text, range: whole) {
            rustHeader = (ns.substring(with: match.range(at: 1)) == "error" ? .error : .warning, ns.substring(with: match.range(at: 2)))
            return out
        }
        if trimmed.hasPrefix("--> "), let header = rustHeader, let location = firstPlaced {
            emit(location, header.0, header.1)
            rustHeader = nil
            return out
        }

        // ESLint's stylish format: the file on a line of its own, then a row per problem.
        if let only = out.links.first, out.links.count == 1, only.style == .bare, only.range.length == (trimmed as NSString).length {
            lintFile = only.path
            return out
        }
        if trimmed.isEmpty { lintFile = nil }
        if let file = lintFile, let match = Self.lintRow.firstMatch(in: text, range: whole) {
            let location = FileLocation(path: file, line: Int(ns.substring(with: match.range(at: 1))), column: Int(ns.substring(with: match.range(at: 2))),
                                        range: match.range, style: .colon)
            emit(location, ns.substring(with: match.range(at: 3)) == "warning" ? .warning : .error, ns.substring(with: match.range(at: 4)))
            return out
        }

        // pytest says what failed on `E` lines before the place.
        if text.hasPrefix("E  ") {
            let detail = text.dropFirst().trimmingCharacters(in: .whitespaces)
            if !detail.isEmpty, pytestDetail.count < 3 { pytestDetail.append(detail) }
            return out
        }
        if trimmed.hasPrefix("____") { pytestDetail = [] }

        // JavaScript: the error, then its stack; the first frame in the project is where it happened.
        if trimmed.hasPrefix("● ") {
            scriptError = String(trimmed.dropFirst(2)).trimmingCharacters(in: .whitespaces)
            scriptErrorAge = 0
            return out
        }
        if Self.scriptErrorPattern.firstMatch(in: text, range: whole) != nil, firstPlaced == nil {
            scriptError = trimmed
            scriptErrorAge = 0
            return out
        }
        if trimmed.hasPrefix("at "), let error = scriptError {
            if let frame = placed.first(where: { !$0.path.contains("/node_modules/") }) {
                emit(frame, .error, error)
                scriptError = nil
            }
            return out
        }
        if scriptError != nil {
            scriptErrorAge += 1
            if scriptErrorAge > 40 { scriptError = nil }
        }

        // Kotlin: "e: file:///x/Main.kt:12:5 Unresolved reference: foo" ("w: " for a warning).
        if trimmed.hasPrefix("e: ") || trimmed.hasPrefix("w: "), let location = firstPlaced {
            emit(location, trimmed.hasPrefix("e") ? .error : .warning, ns.substring(from: NSMaxRange(location.range)))
            return out
        }

        // One line with the place first: `path:12:5: error: …`, `path(12,5): error …`, `path:12:5 - error …`.
        let indent = ns.length - String(text.drop { $0 == " " || $0 == "\t" }).utf16.count
        if let location = firstPlaced, location.range.location == indent {
            let rest = ns.substring(from: NSMaxRange(location.range))
            if let (severity, message) = Self.afterPlace(rest, style: location.style) {
                emit(location, severity, enriched(message))
            }
            return out
        }
        // A place further along with the severity spelt out (a build log's prefix before it), or Swift Testing's
        // "recorded an issue at File.swift:12:5: …".
        for location in placed {
            let rest = ns.substring(from: NSMaxRange(location.range))
            for word in ["error", "warning"] where rest.hasPrefix(": \(word): ") || rest.hasPrefix(": fatal \(word): ") {
                emit(location, word == "error" ? .error : .warning, String(rest[rest.range(of: "\(word): ")!.upperBound...]))
                return out
            }
            if text.contains("recorded an issue at"), rest.hasPrefix(": ") {
                emit(location, .error, String(rest.dropFirst(2)))
                return out
            }
        }
        return out
    }

    /// What follows a place at the start of a line: its severity and message, or nil when it is not a problem
    /// (a note, nothing, or a place on its own such as Node's first line of a crash).
    private static func afterPlace(_ rest: String, style: FileLocation.Style) -> (Diagnostic.Severity, String)? {
        switch style {
        case .colon:
            if rest.hasPrefix(" - ") { // tsc --pretty: "src/x.ts:12:5 - error TS2322: …"
                let words = rest.dropFirst(3)
                for word in ["error", "warning"] where words.hasPrefix(word + " ") {
                    return (word == "error" ? .error : .warning, String(words.dropFirst(word.count + 1)))
                }
                return nil
            }
            guard rest.hasPrefix(":") else { return nil }
            let after = rest.dropFirst().trimmingCharacters(in: .whitespaces)
            for (word, severity) in [("fatal error:", Diagnostic.Severity.error), ("error:", .error), ("warning:", .warning)] where after.hasPrefix(word) {
                return (severity, String(after.dropFirst(word.count)))
            }
            if after.hasPrefix("note:") || after.hasPrefix("remark:") || after.hasPrefix("info:") { return nil }
            // Go, pytest, flake8 and ruff say only what is wrong: an error.
            return after.isEmpty ? nil : (.error, after)
        case .paren:
            guard rest.hasPrefix(":") else { return nil }
            let after = rest.dropFirst().trimmingCharacters(in: .whitespaces)
            for word in ["error", "warning"] where after.hasPrefix(word + " ") || after.hasPrefix(word + ":") {
                return (word == "error" ? .error : .warning, after.dropFirst(word.count + 1).trimmingCharacters(in: .whitespaces))
            }
            return nil
        case .python, .bare:
            return nil
        }
    }

    /// pytest's "tests/x.py:5: AssertionError" says only the kind; the `E` lines before it say what.
    private mutating func enriched(_ message: String) -> String {
        defer { pytestDetail = [] }
        let word = message.trimmingCharacters(in: .whitespaces)
        guard !pytestDetail.isEmpty, !word.contains(" "), word.hasSuffix("Error") || word.hasSuffix("Exception") else { return message }
        return word + ": " + pytestDetail.joined(separator: " ")
    }

    /// One line, spaces run together, cut at `messageLimit`.
    static func tidy(_ message: String) -> String {
        let words = message.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        return words.count > messageLimit ? String(words.prefix(messageLimit - 1)) + "…" : words
    }
}
