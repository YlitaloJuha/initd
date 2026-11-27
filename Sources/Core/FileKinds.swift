import Foundation

/// What a file or folder is, as far as its icon goes: a glyph and a tint. Decided from the name alone (nothing is read
/// from disk), so it is cheap for a tree of thousands of rows and testable without AppKit. `FileIcon` (Sources/Files)
/// draws it.
///
/// The rules, in order: Claude's own files, then well-known names (README, licence, lockfiles, manifests, Dockerfile,
/// Makefile, git and config files), then the last extension (`foo.test.ts` is TypeScript), then a plain page.
/// Matching ignores case. Only Claude's own files are in the accent; folders are neutral.
struct FileKind: Hashable {
    enum Glyph: Hashable {
        /// An SF Symbol, drawn in the tint with hierarchical rendering. Every name must exist on macOS 14.4.
        case symbol(String)
        /// One or two letters cut out of a tile filled with the tint (languages without a neutral symbol).
        case letters(String)
        /// A folder, closed or open.
        case folder(open: Bool)
    }

    /// One of the `icon…` colours in `Theme`. `accent` is only for Claude's own files.
    enum Tint: String, CaseIterable {
        case blue, yellow, amber, purple, red, green, pink, slate, neutral, accent
    }

    let glyph: Glyph
    let tint: Tint
    /// What it is, in a word or two: "Python", "Folder", "Licence". For accessibility, a status bar and the palette.
    let label: String
    /// The language its text is written in, when it is one ("Python", "TypeScript", "Markdown"); nil for images,
    /// archives, folders and the like.
    var language: String?

    var symbol: String? { if case .symbol(let name) = glyph { return name } else { return nil } }
    var letters: String? { if case .letters(let text) = glyph { return text } else { return nil } }

    /// The kind of an item called `name`. `parent` is the name of the folder it sits in, if known: it marks the
    /// skills folder inside `.claude`.
    static func of(name: String, isDirectory: Bool, isExpanded: Bool = false, parent: String? = nil) -> FileKind {
        let lower = name.lowercased()
        if isDirectory {
            let claude = lower == ".claude" || (lower == "skills" && parent?.lowercased() == ".claude")
            return FileKind(glyph: .folder(open: isExpanded), tint: claude ? .accent : .neutral, label: claude ? "Claude folder" : "Folder")
        }
        let (stem, ext) = split(lower)
        let byType = ext.flatMap { byExtension[$0] }
        guard let special = byName[lower] ?? byPrefix(lower: lower, stem: stem, ext: ext, typed: byType != nil) else { return byType ?? unknown }
        // A special name keeps the language its extension says: README.md is Markdown, package.json is JSON.
        guard special.language == nil, let language = byType?.language else { return special }
        var kind = special
        kind.language = language
        return kind
    }

    /// `of(name:…)` for a path ("src/app/Cart.tsx"); the folder it sits in comes from the path.
    static func of(path: String, isDirectory: Bool, isExpanded: Bool = false) -> FileKind {
        let parts = path.split(separator: "/", omittingEmptySubsequences: true)
        let parent = parts.count > 1 ? String(parts[parts.count - 2]) : nil
        return of(name: parts.last.map(String.init) ?? path, isDirectory: isDirectory, isExpanded: isExpanded, parent: parent)
    }

    static let unknown = FileKind(glyph: .symbol("doc"), tint: .neutral, label: "File")

    // MARK: - Rules

    /// The name before the last dot and the last extension. A leading dot does not start an extension: `.env` has none,
    /// `.eslintrc.json` has `json`.
    static func split(_ lower: String) -> (stem: String, ext: String?) {
        guard let dot = lower.lastIndex(of: "."), dot != lower.startIndex else { return (lower, nil) }
        let ext = String(lower[lower.index(after: dot)...])
        return ext.isEmpty ? (lower, nil) : (String(lower[..<dot]), ext)
    }

    /// Families of names that share a start: README.md and readme.txt, LICENSE-MIT, Dockerfile.dev, .env.local.
    /// `typed` says the extension is a known type: then `readme_test.go` stays Go and `history.py` stays Python.
    private static func byPrefix(lower: String, stem: String, ext: String?, typed: Bool) -> FileKind? {
        let prose = !typed || ["md", "markdown", "txt", "rst", "adoc", "org"].contains(ext)
        if prose, lower.hasPrefix("readme") { return readme }
        if prose, ["license", "licence", "copying", "unlicense"].contains(where: lower.hasPrefix) { return licence }
        if prose, lower.hasPrefix("changelog") || ["changes", "history", "news"].contains(stem) { return changelog }
        if lower == ".env" || lower.hasPrefix(".env.") || lower == ".envrc" || ext == "env" { return env }
        if lower.hasPrefix("dockerfile") || lower.hasPrefix("containerfile") || ext == "dockerfile" { return docker }
        if (lower.hasPrefix("docker-compose") || lower.hasPrefix("compose.")) && (ext == "yml" || ext == "yaml") { return docker }
        if lower.hasPrefix("requirements") && ext == "txt" { return manifest(.blue, "Python") }
        if lower.hasPrefix("tsconfig") || lower.hasPrefix("jsconfig") { return config }
        if [".eslintrc", ".prettierrc", ".stylelintrc", ".babelrc", "eslint.config.", "prettier.config.", "babel.config.", "vite.config.",
            "vitest.config.", "webpack.config.", "jest.config.", "tailwind.config.", "postcss.config.", "next.config.", "rollup.config."]
            .contains(where: lower.hasPrefix) { return config }
        return nil
    }

    // MARK: - Kinds

    private static func symbol(_ name: String, _ tint: Tint, _ label: String, language: String? = nil) -> FileKind {
        FileKind(glyph: .symbol(name), tint: tint, label: label, language: language)
    }

    private static func tile(_ letters: String, _ tint: Tint, _ language: String) -> FileKind {
        FileKind(glyph: .letters(letters), tint: tint, label: language, language: language)
    }

    private static func manifest(_ tint: Tint, _ ecosystem: String) -> FileKind {
        symbol("shippingbox", tint, "\(ecosystem) manifest", language: nil)
    }

    static let claude = symbol("sparkle", .accent, "Claude instructions", language: "Markdown")
    static let skill = symbol("sparkle", .accent, "Claude skill", language: "Markdown")
    static let readme = symbol("info.circle", .blue, "Readme", language: "Markdown")
    static let licence = symbol("checkmark.seal", .yellow, "Licence")
    static let changelog = symbol("clock.arrow.circlepath", .blue, "Changelog", language: "Markdown")
    static let env = symbol("key", .slate, "Environment")
    static let docker = symbol("square.stack.3d.up", .blue, "Docker")
    static let build = symbol("hammer", .amber, "Build file")
    static let git = symbol("arrow.triangle.branch", .slate, "Git")
    static let config = symbol("gearshape", .slate, "Configuration")
    static let lockfile = symbol("lock", .neutral, "Lockfile")
    static let shell = symbol("terminal", .green, "Shell script", language: "Shell")
    static let xcode = symbol("hammer", .blue, "Xcode project")

    /// Whole names, lowercased. These win over the extension.
    private static let byName: [String: FileKind] = {
        var names: [String: FileKind] = [:]
        func add(_ kind: FileKind, _ list: [String]) { for name in list { names[name] = kind } }
        add(claude, ["claude.md", "claude.local.md", "agents.md"])
        add(skill, ["skill.md"])
        add(build, ["makefile", "gnumakefile", "justfile", "cmakelists.txt", "meson.build", "build", "build.bazel", "workspace", "rakefile"])
        add(git, [".gitignore", ".gitattributes", ".gitmodules", ".gitkeep", ".gitconfig", ".git-blame-ignore-revs", ".mailmap"])
        add(docker, [".dockerignore"])
        add(lockfile, ["package-lock.json", "npm-shrinkwrap.json", "pnpm-lock.yaml", "package.resolved", "go.sum", "bun.lockb", "flake.lock"])
        add(config, [".editorconfig", ".swiftlint.yml", ".swift-format", ".swiftformat", ".clang-format", ".clang-tidy", "ruff.toml", ".ruff.toml",
                     "setup.cfg", "tox.ini", "pytest.ini", "mypy.ini", ".flake8", ".pylintrc", ".pre-commit-config.yaml", ".python-version",
                     ".nvmrc", ".node-version", ".tool-versions", ".npmrc", ".yarnrc", ".yarnrc.yml", ".prettierignore", ".eslintignore"])
        add(shell, [".zshrc", ".zprofile", ".zshenv", ".bashrc", ".bash_profile", ".profile"])
        add(xcode, ["project.pbxproj", "contents.xcworkspacedata"])
        add(manifest(.yellow, "npm"), ["package.json"])
        add(manifest(.amber, "Swift"), ["package.swift"])
        add(manifest(.blue, "Python"), ["pyproject.toml", "setup.py", "pipfile"])
        add(manifest(.amber, "Rust"), ["cargo.toml"])
        add(manifest(.blue, "Go"), ["go.mod"])
        add(manifest(.red, "Ruby"), ["gemfile", "podfile"])
        add(manifest(.purple, "PHP"), ["composer.json"])
        add(manifest(.red, "Java"), ["pom.xml", "build.gradle", "build.gradle.kts", "settings.gradle", "settings.gradle.kts"])
        return names
    }()

    /// Last extensions, lowercased.
    private static let byExtension: [String: FileKind] = {
        var map: [String: FileKind] = [:]
        func add(_ kind: FileKind, _ list: [String]) { for ext in list { map[ext] = kind } }

        // Languages drawn as letter tiles
        add(tile("Py", .blue, "Python"), ["py", "pyi", "pyw", "pyx"])
        add(tile("TS", .blue, "TypeScript"), ["ts", "mts", "cts"])
        add(tile("JS", .yellow, "JavaScript"), ["js", "mjs", "cjs"])
        add(tile("MD", .blue, "Markdown"), ["md", "markdown", "mdx", "mdc"])
        add(tile("C", .blue, "C"), ["c"])
        add(tile("C+", .blue, "C++"), ["cpp", "cc", "cxx", "c++"])
        add(tile("H", .purple, "C header"), ["h", "hpp", "hh", "hxx"])
        add(tile("M", .yellow, "Objective-C"), ["m", "mm"])
        add(tile("C#", .purple, "C#"), ["cs"])
        add(tile("Go", .blue, "Go"), ["go"])
        add(tile("Rs", .amber, "Rust"), ["rs"])
        add(tile("Rb", .red, "Ruby"), ["rb", "erb", "rake", "gemspec"])
        add(tile("Kt", .purple, "Kotlin"), ["kt", "kts"])
        add(tile("P", .purple, "PHP"), ["php"])
        add(tile("Lu", .blue, "Lua"), ["lua"])
        add(tile("R", .blue, "R"), ["r"])
        add(tile("Dt", .blue, "Dart"), ["dart"])
        add(tile("Sc", .red, "Scala"), ["scala", "sc"])
        add(tile("Ex", .purple, "Elixir"), ["ex", "exs"])
        add(tile("Hs", .purple, "Haskell"), ["hs"])
        add(tile("Zg", .amber, "Zig"), ["zig"])
        add(tile("V", .green, "Vue"), ["vue"])
        add(tile("S", .red, "Svelte"), ["svelte"])
        add(tile("TF", .purple, "Terraform"), ["tf", "tfvars"])
        add(tile("GQ", .pink, "GraphQL"), ["graphql", "gql"])

        // Languages and formats with a fitting symbol
        add(symbol("swift", .amber, "Swift", language: "Swift"), ["swift"])
        add(symbol("atom", .blue, "TypeScript React", language: "TypeScript"), ["tsx"])
        add(symbol("atom", .yellow, "JavaScript React", language: "JavaScript"), ["jsx"])
        add(symbol("cup.and.saucer", .red, "Java", language: "Java"), ["java"])
        add(symbol("book.pages", .amber, "Jupyter notebook", language: "Python"), ["ipynb"])
        add(symbol("curlybraces", .yellow, "JSON", language: "JSON"), ["json", "jsonc", "json5", "jsonl", "ndjson"])
        add(symbol("list.bullet.indent", .purple, "YAML", language: "YAML"), ["yml", "yaml"])
        add(symbol("gearshape", .slate, "TOML", language: "TOML"), ["toml"])
        add(symbol("gearshape", .slate, "Configuration", language: "INI"), ["ini", "cfg", "conf", "properties", "xcconfig"])
        add(symbol("chevron.left.forwardslash.chevron.right", .amber, "HTML", language: "HTML"), ["html", "htm", "xhtml"])
        add(symbol("chevron.left.slash.chevron.right", .amber, "XML", language: "XML"), ["xml", "plist", "xib", "storyboard", "xsd", "xsl", "xslt", "entitlements"])
        add(symbol("paintbrush", .blue, "CSS", language: "CSS"), ["css"])
        add(symbol("paintbrush", .pink, "Sass", language: "SCSS"), ["scss", "sass", "less", "styl"])
        add(shell, ["sh", "bash", "zsh", "fish", "ksh", "command"])
        add(symbol("terminal", .blue, "PowerShell", language: "PowerShell"), ["ps1", "psm1", "psd1", "bat", "cmd"])
        add(symbol("cylinder", .pink, "SQL", language: "SQL"), ["sql"])
        add(symbol("cylinder", .pink, "Database"), ["sqlite", "sqlite3", "db"])
        add(symbol("plusminus", .green, "Patch", language: "Diff"), ["diff", "patch"])
        add(symbol("character.bubble", .blue, "Translations"), ["strings", "xcstrings", "stringsdict", "po", "pot"])
        add(build, ["mk", "cmake"])
        add(lockfile, ["lock"])

        // TwinCAT 3 and IEC 61131-3: Beckhoff red for the whole family
        add(tile("ST", .red, "Structured Text"), ["st", "tcpou"])
        add(symbol("globe", .red, "Global variables", language: "Structured Text"), ["tcgvl"])
        add(symbol("list.bullet.rectangle", .red, "Data type", language: "Structured Text"), ["tcdut"])
        add(symbol("timer", .red, "PLC task"), ["tctto"])
        add(symbol("cpu", .red, "TwinCAT project"), ["tsproj", "tspproj", "plcproj", "tnzip", "xti", "tcio"])
        add(symbol("cpu", .slate, "TwinCAT module"), ["tmc", "tpy"])
        add(symbol("books.vertical", .red, "PLC library"), ["library", "compiled-library", "tclibrary"])

        // Documents and media
        add(symbol("doc.plaintext", .neutral, "Text", language: "Plain text"), ["txt", "text", "log", "out"])
        add(symbol("doc.text", .neutral, "Document"), ["rst", "adoc", "org", "rtf"])
        add(symbol("doc.richtext", .red, "PDF"), ["pdf"])
        add(symbol("tablecells", .green, "Table", language: "CSV"), ["csv", "tsv"])
        add(symbol("tablecells", .green, "Spreadsheet"), ["xlsx", "xls", "numbers", "ods"])
        add(symbol("photo", .purple, "Image"), ["png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "bmp", "tif", "tiff", "ico", "icns", "avif"])
        add(symbol("photo.artframe", .purple, "SVG image", language: "XML"), ["svg"])
        add(symbol("film", .pink, "Video"), ["mp4", "mov", "m4v", "webm", "mkv", "avi"])
        add(symbol("waveform", .pink, "Audio"), ["mp3", "wav", "m4a", "aac", "flac", "ogg", "aif", "aiff"])
        add(symbol("doc.zipper", .slate, "Archive"), ["zip", "tar", "gz", "tgz", "bz2", "xz", "zst", "7z", "rar", "jar", "war", "whl", "dmg", "pkg"])
        add(symbol("lock.shield", .yellow, "Certificate"), ["pem", "key", "p12", "pfx", "cer", "crt", "csr", "der"])
        add(symbol("textformat", .neutral, "Font"), ["ttf", "otf", "woff", "woff2"])
        return map
    }()

    /// Every symbol name the rules can return, for tests.
    static var allSymbols: Set<String> {
        let kinds = Array(byName.values) + Array(byExtension.values) + [unknown, readme, licence, changelog, env, docker, config, manifest(.blue, "")]
        return Set(kinds.compactMap(\.symbol))
    }

    /// Every letter tile the rules can return, for tests.
    static var allLetters: Set<String> { Set(byExtension.values.compactMap(\.letters)) }
}
