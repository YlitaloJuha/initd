import Foundation

/// The words in the status bar and the reader's breadcrumb, kept apart from the views so they can be tested.
enum StatusText {
    /// "↑1 ↓2", showing only the parts that are not zero; nil when the branch is level with its remote.
    static func sync(ahead: Int, behind: Int) -> String? {
        let parts = [ahead > 0 ? "↑\(ahead)" : nil, behind > 0 ? "↓\(behind)" : nil].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: " ")
    }

    /// "1 commit to push · 2 to pull". A branch never pushed counts what it has beyond its base.
    static func syncHelp(ahead: Int, behind: Int, hasUpstream: Bool) -> String {
        guard hasUpstream else { return "Never pushed · \(count(ahead, "commit")) beyond the base branch" }
        let parts = [ahead > 0 ? "\(count(ahead, "commit")) to push" : nil, behind > 0 ? "\(behind) to pull" : nil].compactMap { $0 }
        return parts.isEmpty ? "Up to date with the remote" : parts.joined(separator: " · ")
    }

    /// "3 changed"; nil at zero.
    static func changes(_ count: Int) -> String? {
        count > 0 ? "\(count) changed" : nil
    }

    /// "Ln 12, Col 4"; "Ln 12, Col 4 (5 selected)" for a selection inside one line; "Ln 12–18" across lines.
    static func position(_ selection: TextSelection) -> String {
        if selection.endLine > selection.line { return "Ln \(selection.line)–\(selection.endLine)" }
        let base = "Ln \(selection.line), Col \(selection.column)"
        return selection.length > 0 ? base + " (\(selection.length) selected)" : base
    }

    /// The same for VoiceOver: "Line 12, column 4".
    static func positionLabel(_ selection: TextSelection) -> String {
        if selection.endLine > selection.line { return "Lines \(selection.line) to \(selection.endLine)" }
        return "Line \(selection.line), column \(selection.column)"
    }

    /// "1 line", "412 lines".
    static func lines(_ count: Int) -> String {
        count == 1 ? "1 line" : "\(count) lines"
    }

    /// "412 B", "240 KB", "1.5 MB": decimal units, as Finder shows them.
    static func bytes(_ count: Int) -> String {
        if count < 1000 { return "\(count) B" }
        if count < 1_000_000 { return "\(Int((Double(count) / 1000).rounded())) KB" }
        let megabytes = Double(count) / 1_000_000
        return megabytes < 10 ? String(format: "%.1f MB", megabytes) : "\(Int(megabytes.rounded())) MB"
    }

    /// "1280 × 800 · 240 KB" for an image.
    static func image(width: Int, height: Int, bytes: Int) -> String {
        "\(width) × \(height) · " + self.bytes(bytes)
    }

    /// "62 %" of the context window in use.
    static func context(_ fraction: Double) -> String {
        "\(Int((min(max(fraction, 0), 1) * 100).rounded())) %"
    }

    /// "1:12", "12:03", "1:02:03": how long Claude has been working.
    static func elapsed(_ seconds: Int) -> String {
        let s = max(0, seconds)
        return s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) : String(format: "%d:%02d", s / 60, s % 60)
    }

    private static func count(_ n: Int, _ noun: String) -> String {
        n == 1 ? "1 \(noun)" : "\(n) \(noun)s"
    }
}

/// Where the caret or selection is in a text: 1-based line and column, the last line, and the selected length.
struct TextSelection: Equatable {
    let line: Int
    let column: Int
    let endLine: Int
    let length: Int

    /// Measures a selection (UTF-16 location and length, as NSTextView gives them) in `text`.
    init(in text: NSString, location: Int, length: Int) {
        let start = min(max(location, 0), text.length)
        let end = min(start + max(length, 0), text.length)
        let before = Self.newlines(in: text, from: 0, to: start)
        var inside = Self.newlines(in: text, from: start, to: end).count
        // A selection that stops just after a newline ends on the line before it, as in an editor.
        if end > start, text.character(at: end - 1) == 0x0A { inside -= 1 }
        line = before.count + 1
        column = start - (before.last.map { $0 + 1 } ?? 0) + 1
        endLine = line + max(0, inside)
        self.length = end - start
    }

    /// How many newlines lie in `from..<to`, and where the last one is.
    private static func newlines(in text: NSString, from: Int, to: Int) -> (count: Int, last: Int?) {
        var count = 0, last: Int?, index = from
        while index < to {
            let found = text.range(of: "\n", options: .literal, range: NSRange(location: index, length: to - index))
            guard found.location != NSNotFound else { break }
            count += 1
            last = found.location
            index = found.location + 1
        }
        return (count, last)
    }

    /// The same, from the text's line index: a binary search instead of counting line breaks from the top, so the
    /// status bar keeps up with typing in a long file.
    init(in text: NSString, lines: LineIndex, location: Int, length: Int) {
        let start = min(max(location, 0), text.length)
        let end = min(start + max(length, 0), text.length)
        let first = lines.line(containing: start)
        line = first + 1
        column = start - lines.starts[first] + 1
        // A selection that stops just after a newline ends on the line before it, as in an editor.
        let last = end > start && text.character(at: end - 1) == 0x0A ? end - 1 : end
        endLine = max(line, lines.line(containing: last) + 1)
        self.length = end - start
    }

    init(line: Int, column: Int, endLine: Int? = nil, length: Int = 0) {
        self.line = line
        self.column = column
        self.endLine = endLine ?? line
        self.length = length
    }
}

/// What kind of document a file is, and the name of its language for the status bar.
enum DocumentKind: Equatable {
    case text, markdown, image

    static let imageExtensions: Set<String> = ["png", "jpg", "jpeg", "gif", "webp", "heic", "tiff", "tif", "bmp", "ico"]

    static func of(_ fileName: String) -> DocumentKind {
        let ext = (fileName as NSString).pathExtension.lowercased()
        if imageExtensions.contains(ext) { return .image }
        if ["md", "markdown", "mdx"].contains(ext) { return .markdown }
        return .text
    }

    /// "TypeScript", "Python", "Markdown"…; nil when there is nothing better to say than plain text.
    static func language(of fileName: String) -> String? {
        let name = (fileName as NSString).lastPathComponent
        if let known = byName[name] ?? byName[name.lowercased()] { return known }
        return byExtension[(name as NSString).pathExtension.lowercased()]
    }

    private static let byName: [String: String] = [
        "Makefile": "Makefile", "makefile": "Makefile", "GNUmakefile": "Makefile", "Dockerfile": "Dockerfile", "dockerfile": "Dockerfile",
        ".gitignore": "Ignore", ".dockerignore": "Ignore", ".gitattributes": "Git Attributes", ".editorconfig": "EditorConfig",
        "Gemfile": "Ruby", "Podfile": "Ruby", "Rakefile": "Ruby", ".env": "Properties", "Package.swift": "Swift",
    ]

    private static let byExtension: [String: String] = [
        "swift": "Swift", "ts": "TypeScript", "tsx": "TypeScript JSX", "mts": "TypeScript", "cts": "TypeScript",
        "js": "JavaScript", "jsx": "JavaScript JSX", "mjs": "JavaScript", "cjs": "JavaScript",
        "py": "Python", "pyi": "Python", "rb": "Ruby", "go": "Go", "rs": "Rust", "java": "Java", "kt": "Kotlin", "kts": "Kotlin",
        "c": "C", "h": "C", "cpp": "C++", "cc": "C++", "cxx": "C++", "hpp": "C++", "m": "Objective-C", "mm": "Objective-C++",
        "cs": "C#", "php": "PHP", "dart": "Dart", "scala": "Scala", "lua": "Lua", "r": "R", "pl": "Perl", "ex": "Elixir", "exs": "Elixir",
        "sh": "Shell Script", "bash": "Shell Script", "zsh": "Shell Script", "fish": "Fish", "ps1": "PowerShell",
        "md": "Markdown", "markdown": "Markdown", "mdx": "MDX", "rst": "reStructuredText", "txt": "Plain Text",
        "json": "JSON", "jsonc": "JSON with Comments", "yml": "YAML", "yaml": "YAML", "toml": "TOML", "ini": "Ini", "cfg": "Ini",
        "xml": "XML", "plist": "XML", "html": "HTML", "htm": "HTML", "css": "CSS", "scss": "SCSS", "less": "Less", "svg": "SVG",
        "sql": "SQL", "graphql": "GraphQL", "proto": "Protocol Buffers", "csv": "CSV", "tsv": "TSV", "log": "Log",
        "vue": "Vue", "svelte": "Svelte", "tf": "Terraform", "nix": "Nix", "zig": "Zig",
        "png": "PNG", "jpg": "JPEG", "jpeg": "JPEG", "gif": "GIF", "webp": "WebP", "heic": "HEIC", "tiff": "TIFF", "tif": "TIFF",
        "bmp": "BMP", "ico": "Icon",
    ]
}
