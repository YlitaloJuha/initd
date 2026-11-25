import Foundation

/// What a run of source text is, for colouring. The classes follow VS Code's Dark+ / Light+ token rules
/// (the ones Dark Modern and Light Modern inherit), not a full grammar: each maps to one theme colour.
enum SyntaxKind: UInt8, CaseIterable {
    case comment
    case string
    /// `\n`, `\u{…}`, `$N` inside a string.
    case escape
    case regex
    case number
    /// Control flow and imports: if, return, import, export, await.
    case keyword
    /// Declarations, modifiers and word operators: func, let, class, public, new, typeof, and.
    case storage
    /// true, false, nil, null, self, this.
    case constant
    case function
    case type
    /// Python and TypeScript decorators; coloured like functions.
    case decorator
    /// Shell, make and SCSS variables.
    case variable
    /// JSON keys.
    case key
    /// HTML and JSX attribute names, CSS property names.
    case property
    /// HTML, XML and JSX tag names; YAML keys.
    case tag
    /// The angle brackets around tags.
    case tagPunctuation
    /// CSS selectors.
    case selector
    /// CSS values and colours.
    case value
    /// HTML and XML attribute values, YAML plain values.
    case attributeValue
    /// `${` `}` and `\(` `)` around code inside a string.
    case interpolation
    /// Markdown.
    case heading, strong, emphasis, listMarker
}

/// One coloured run, in UTF-16 offsets so it can be used as an `NSRange` directly.
struct SyntaxToken: Equatable {
    let location: Int
    let length: Int
    let kind: SyntaxKind

    var range: NSRange { NSRange(location: location, length: length) }
    var end: Int { location + length }
}

/// The languages the tokeniser knows. Detection is by file name (or a shebang line), or by a markdown fence's info string.
enum SyntaxLanguage: String, CaseIterable {
    case swift, python, javascript, typescript, tsx, json, yaml, toml, ini, shell, makefile, dockerfile, markdown
    case css, scss, html, xml
    /// TwinCAT's XML files (`.TcPOU`, `.TcGVL`, `.TcDUT` …), whose CDATA sections hold Structured Text.
    case twincat
    /// IEC 61131-3 Structured Text.
    case structuredText
    case go, rust, c, cpp, objc, java, kotlin, csharp, ruby, php, sql, lua, diff
    /// Comments only: `.gitignore` and friends.
    case hashComments

    /// The language of a file, from its name; `firstLine` lets extensionless scripts be recognised by their shebang.
    static func detect(fileName: String, firstLine: String? = nil) -> SyntaxLanguage? {
        let name = fileName.lowercased()
        if let language = byName[name] { return language }
        if name.hasPrefix(".env") { return .ini }
        if name.hasPrefix("dockerfile") || name.hasSuffix(".dockerfile") { return .dockerfile }
        if name.hasPrefix("makefile") { return .makefile }
        if let dot = name.lastIndex(of: ".") {
            if let language = byExtension[String(name[name.index(after: dot)...])] { return language }
            if dot != name.startIndex { return nil } // an extension we don't know: leave it plain
        }
        guard let line = firstLine, line.hasPrefix("#!") else { return nil }
        if line.contains("python") { return .python }
        if line.contains("node") || line.contains("deno") || line.contains("bun") { return .javascript }
        if line.contains("ruby") { return .ruby }
        if line.contains("sh") { return .shell }
        return nil
    }

    /// The language a markdown fence names (```` ```ts ````), using the usual aliases.
    static func fromFence(_ info: String) -> SyntaxLanguage? {
        let word = info.trimmingCharacters(in: .whitespaces).split(whereSeparator: { $0 == " " || $0 == "{" || $0 == "," }).first.map { String($0).lowercased() } ?? ""
        guard !word.isEmpty else { return nil }
        if let language = fenceAliases[word] ?? SyntaxLanguage(rawValue: word) ?? byExtension[word] { return language }
        return nil
    }

    private static let byName: [String: SyntaxLanguage] = [
        "makefile": .makefile, "gnumakefile": .makefile, "dockerfile": .dockerfile, "containerfile": .dockerfile,
        ".gitignore": .hashComments, ".dockerignore": .hashComments, ".gitattributes": .hashComments, ".npmignore": .hashComments,
        "codeowners": .hashComments, ".bashrc": .shell, ".zshrc": .shell, ".bash_profile": .shell, ".zprofile": .shell,
        ".profile": .shell, ".envrc": .shell, ".editorconfig": .ini, ".gitconfig": .ini, ".npmrc": .ini, "gemfile": .ruby,
        "rakefile": .ruby, "podfile": .ruby, "package.swift": .swift, ".babelrc": .json, ".prettierrc": .json, ".eslintrc": .json,
    ]

    private static let byExtension: [String: SyntaxLanguage] = [
        "swift": .swift,
        "py": .python, "pyw": .python, "pyi": .python,
        "js": .javascript, "mjs": .javascript, "cjs": .javascript, "jsx": .javascript,
        "ts": .typescript, "mts": .typescript, "cts": .typescript, "tsx": .tsx,
        "json": .json, "jsonc": .json, "json5": .json, "jsonl": .json, "ipynb": .json, "webmanifest": .json, "code-workspace": .json,
        "yaml": .yaml, "yml": .yaml,
        "toml": .toml, "ini": .ini, "cfg": .ini, "conf": .ini, "properties": .ini,
        "sh": .shell, "bash": .shell, "zsh": .shell, "ksh": .shell, "command": .shell,
        "mk": .makefile, "make": .makefile,
        "md": .markdown, "markdown": .markdown, "mdx": .markdown,
        "css": .css, "scss": .scss, "less": .scss,
        "html": .html, "htm": .html, "xhtml": .html, "vue": .html, "svelte": .html,
        "xml": .xml, "plist": .xml, "svg": .xml, "xaml": .xml, "csproj": .xml, "props": .xml, "targets": .xml, "resx": .xml,
        "storyboard": .xml, "xib": .xml, "entitlements": .xml, "tsproj": .xml, "plcproj": .xml, "xsd": .xml, "xsl": .xml,
        "tcpou": .twincat, "tcgvl": .twincat, "tcdut": .twincat, "tcio": .twincat, "tctto": .twincat, "tcvis": .twincat,
        "st": .structuredText, "iecst": .structuredText, "scl": .structuredText, "exp": .structuredText,
        "go": .go, "rs": .rust,
        "c": .c, "h": .c, "cc": .cpp, "cpp": .cpp, "cxx": .cpp, "hpp": .cpp, "hh": .cpp, "hxx": .cpp, "ino": .cpp,
        "m": .objc, "mm": .objc,
        "java": .java, "kt": .kotlin, "kts": .kotlin, "gradle": .kotlin, "cs": .csharp,
        "rb": .ruby, "php": .php, "sql": .sql, "lua": .lua,
        "diff": .diff, "patch": .diff,
    ]

    private static let fenceAliases: [String: SyntaxLanguage] = [
        "py": .python, "python3": .python, "js": .javascript, "jsx": .javascript, "node": .javascript, "ts": .typescript,
        "yml": .yaml, "sh": .shell, "bash": .shell, "zsh": .shell, "shell": .shell, "console": .shell, "shellscript": .shell,
        "make": .makefile, "md": .markdown, "less": .scss, "htm": .html, "svg": .xml, "plist": .xml, "jsonc": .json,
        "st": .structuredText, "iecst": .structuredText, "iec61131": .structuredText, "structured-text": .structuredText,
        "structuredtext": .structuredText, "scl": .structuredText, "twincat": .structuredText, "rs": .rust, "golang": .go,
        "c++": .cpp, "objective-c": .objc, "objectivec": .objc, "cs": .csharp, "c#": .csharp, "rb": .ruby, "kt": .kotlin,
        "docker": .dockerfile, "patch": .diff, "dotenv": .ini, "env": .ini,
    ]
}

/// Splits source text into coloured runs in one left-to-right pass. Comments and strings are recognised as the scan
/// reaches them, so nothing inside them is ever re-coloured (a `//` inside `"http://…"` stays part of the string).
/// Foundation only, and safe to call from any thread.
enum Tokenizer {
    /// Tokens sorted by location, never overlapping. Text the language leaves plain has no token.
    static func tokens(in text: String, language: SyntaxLanguage) -> [SyntaxToken] {
        let units = Array(text.utf16)
        return units.withUnsafeBufferPointer { buffer in
            var lexer = Lexer(buffer)
            lexer.scan(language)
            return lexer.tokens
        }
    }

    /// The same for text held in an `NSString` (an attributed string's `mutableString`, a text storage): its
    /// UTF-16 is copied in one call, which is far faster than walking a bridged string's `utf16` view.
    static func tokens(in text: NSString, language: SyntaxLanguage) -> [SyntaxToken] {
        var units = [UInt16](repeating: 0, count: text.length)
        text.getCharacters(&units, range: NSRange(location: 0, length: text.length))
        return units.withUnsafeBufferPointer { buffer in
            var lexer = Lexer(buffer)
            lexer.scan(language)
            return lexer.tokens
        }
    }

    /// Tokens for a file, or none when the language is unknown.
    static func tokens(in text: String, fileName: String) -> [SyntaxToken] {
        let firstLine = text.hasPrefix("#!") ? text.prefix(while: { $0 != "\n" }).description : nil
        guard let language = SyntaxLanguage.detect(fileName: fileName, firstLine: firstLine) else { return [] }
        return tokens(in: text, language: language)
    }
}
