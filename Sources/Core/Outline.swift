import Foundation

/// A heading of a markdown file or a declaration in a code file: what ⌘K's `@` lists.
struct OutlineItem: Equatable {
    enum Kind: String { case heading, type, function, other }

    let title: String
    let kind: Kind
    /// Nesting: heading level 1–6 for markdown, indentation depth (from 1) for code.
    let level: Int
    /// 1-based.
    let line: Int
    /// For markdown headings: the anchor a link to it uses (GitHub's rules: `## Run it` → `run-it`).
    var anchor: String?
}

/// The outline of one file, read with simple line rules (no parser): markdown headings outside code fences and front
/// matter, and per-language declaration lines for code.
enum Outline {
    static func items(in text: String, fileName: String) -> [OutlineItem] {
        let ext = (fileName as NSString).pathExtension.lowercased()
        if ["md", "markdown", "mdx", "mdown"].contains(ext) { return headings(in: text) }
        guard let rules = rules(for: ext, fileName: fileName) else { return [] }
        return symbols(in: text, rules: rules)
    }

    /// True when `@` lists headings for this file rather than symbols.
    static func isMarkdown(_ fileName: String) -> Bool {
        ["md", "markdown", "mdx", "mdown"].contains((fileName as NSString).pathExtension.lowercased())
    }

    // MARK: Markdown

    static func headings(in text: String) -> [OutlineItem] {
        var items: [OutlineItem] = []
        var fence: (marker: Character, length: Int)?
        var slugs: [String: Int] = [:]
        var previous: (text: String, line: Int)?
        let lines = text.components(separatedBy: "\n")
        var index = 0

        // Front matter: a block between "---" lines at the very top.
        if lines.first?.trimmingCharacters(in: .whitespaces) == "---",
           let close = lines.dropFirst().firstIndex(where: { ["---", "..."].contains($0.trimmingCharacters(in: .whitespaces)) }) {
            index = close + 1
        }

        func add(_ title: String, level: Int, line: Int) {
            let clean = plain(title)
            guard !clean.isEmpty else { return }
            var anchor = slug(clean)
            if let seen = slugs[anchor] {
                slugs[anchor] = seen + 1
                anchor += "-\(seen + 1)"
            } else {
                slugs[anchor] = 0
            }
            items.append(OutlineItem(title: clean, kind: .heading, level: level, line: line, anchor: anchor))
        }

        while index < lines.count {
            let raw = lines[index]
            let number = index + 1
            index += 1
            let indent = raw.prefix { $0 == " " }.count
            let body = raw.dropFirst(min(indent, 3))
            if indent < 4, let marker = body.first, marker == "`" || marker == "~" {
                let run = body.prefix { $0 == marker }.count
                if run >= 3 {
                    if let open = fence {
                        if marker == open.marker, run >= open.length, body.dropFirst(run).trimmingCharacters(in: .whitespaces).isEmpty { fence = nil }
                    } else {
                        fence = (marker, run)
                    }
                    previous = nil
                    continue
                }
            }
            if fence != nil { continue }
            let trimmed = raw.trimmingCharacters(in: .whitespaces)
            if indent < 4, body.first == "#" {
                let hashes = body.prefix { $0 == "#" }.count
                let rest = body.dropFirst(hashes)
                if hashes <= 6, rest.isEmpty || rest.first == " " || rest.first == "\t" {
                    var title = rest.trimmingCharacters(in: .whitespaces)
                    // A closing run of #s is not part of the title.
                    if let closing = title.range(of: #"\s+#+$"#, options: .regularExpression) { title.removeSubrange(closing) }
                    if title.allSatisfy({ $0 == "#" }) { title = "" }
                    add(title, level: hashes, line: number)
                    previous = nil
                    continue
                }
            }
            // Setext: a line of = or - under a paragraph line.
            if indent < 4, let above = previous, !trimmed.isEmpty, trimmed.allSatisfy({ $0 == "=" }) || (trimmed.count >= 2 && trimmed.allSatisfy { $0 == "-" }) {
                add(above.text, level: trimmed.first == "=" ? 1 : 2, line: above.line)
                previous = nil
                continue
            }
            previous = isParagraph(trimmed, indent: indent) ? (trimmed, number) : nil
        }
        return items
    }

    /// A line that can sit above a setext underline: plain text, not a list item, quote, table row or blank.
    private static func isParagraph(_ line: String, indent: Int) -> Bool {
        guard indent < 4, let first = line.first else { return false }
        if "-*+>|<".contains(first) { return false }
        if first.isNumber, line.range(of: #"^\d+[.)]\s"#, options: .regularExpression) != nil { return false }
        return true
    }

    /// Heading text without inline markup: `code`, *emphasis*, [links](url), images.
    static func plain(_ title: String) -> String {
        var text = title
        text = text.replacingOccurrences(of: #"!?\[([^\]]*)\]\([^)]*\)"#, with: "$1", options: .regularExpression)
        text = text.replacingOccurrences(of: #"<[^>]+>"#, with: "", options: .regularExpression)
        text = text.replacingOccurrences(of: "`", with: "")
        text = text.replacingOccurrences(of: #"(\*\*|\*)(\S(?:.*?\S)?)\1"#, with: "$2", options: .regularExpression)
        // Underscores mark emphasis only at word edges: snake_case stays as it is.
        text = text.replacingOccurrences(of: #"(?<!\w)(__|_)(\S(?:.*?\S)?)\1(?!\w)"#, with: "$2", options: .regularExpression)
        return text.trimmingCharacters(in: .whitespaces)
    }

    /// GitHub's heading anchors: lower case, punctuation removed (hyphens and underscores stay), spaces to hyphens.
    static func slug(_ heading: String) -> String {
        var out = ""
        for character in heading.lowercased() {
            if character == " " {
                out.append("-")
            } else if character == "-" || character == "_" || character.isLetter || character.isNumber {
                out.append(character)
            }
        }
        return out
    }

    // MARK: Code

    struct Rule {
        let expression: NSRegularExpression
        /// Which capture group holds the name, and which the keyword (0 for none).
        let name: Int
        let keyword: Int
        let kind: (String) -> OutlineItem.Kind
    }

    private static func rule(_ pattern: String, name: Int, keyword: Int = 0, kind: @escaping (String) -> OutlineItem.Kind) -> Rule {
        // The patterns are constants written here; a typo is a programming error caught by the tests.
        Rule(expression: try! NSRegularExpression(pattern: pattern), name: name, keyword: keyword, kind: kind)
    }

    private static func typeOrFunction(_ keyword: String) -> OutlineItem.Kind {
        ["func", "def", "function", "function*", "fn", "fun", "init", "method", "sub"].contains(keyword) ? .function : .type
    }

    private static let swiftRules = [rule(
        #"^(\s*)(?:(?:@\w+(?:\([^)]*\))?|public|private|fileprivate|internal|open|final|static|class|override|mutating|nonisolated|indirect|convenience|required|lazy)\s+)*(func|class|struct|enum|protocol|extension|actor|typealias|init)\b\s*([A-Za-z_][\w.]*)?"#,
        name: 3, keyword: 2, kind: typeOrFunction)]
    private static let pythonRules = [rule(#"^(\s*)(?:async\s+)?(def|class)\s+(\w+)"#, name: 3, keyword: 2, kind: typeOrFunction)]
    private static let scriptRules = [
        rule(#"^(\s*)(?:export\s+)?(?:default\s+)?(?:declare\s+)?(?:abstract\s+)?(?:async\s+)?(function\*?|class|interface|type|enum|namespace)\s+([A-Za-z_$][\w$]*)"#, name: 3, keyword: 2, kind: typeOrFunction),
        rule(#"^(\s*)(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=]+)?=\s*(?:async\s+)?(?:\([^)]*\)|[A-Za-z_$][\w$]*)\s*(?::[^=]+)?=>"#, name: 2, kind: { _ in .function }),
    ]
    private static let goRules = [
        rule(#"^()(func)\s+(?:\([^)]*\)\s*)?(\w+)"#, name: 3, keyword: 2, kind: typeOrFunction),
        rule(#"^()(type)\s+(\w+)"#, name: 3, keyword: 2, kind: typeOrFunction),
    ]
    private static let rustRules = [rule(
        #"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:const\s+)?(?:unsafe\s+)?(fn|struct|enum|trait|mod|type|union|macro_rules!)\s*(\w+)"#,
        name: 3, keyword: 2, kind: typeOrFunction)]
    private static let rubyRules = [rule(#"^(\s*)(def|class|module)\s+([\w.:?!=]+)"#, name: 3, keyword: 2, kind: typeOrFunction)]
    private static let jvmRules = [rule(
        #"^(\s*)(?:(?:public|private|protected|internal|static|final|abstract|open|data|sealed|override|suspend|inline|partial|async|virtual)\s+)*(class|interface|enum|object|fun|record|struct)\s+(\w+)"#,
        name: 3, keyword: 2, kind: typeOrFunction)]
    private static let cRules = [rule(#"^(\s*)(?:typedef\s+)?(struct|class|enum|union|namespace)\s+(\w+)\s*[{:]?\s*$"#, name: 3, keyword: 2, kind: typeOrFunction)]
    private static let shellRules = [rule(#"^(\s*)(?:function\s+)?([A-Za-z_][\w:-]*)\s*\(\)\s*\{?"#, name: 2, kind: { _ in .function })]
    private static let makeRules = [rule(#"^()([A-Za-z0-9_][\w.-]*)\s*:(?!=)"#, name: 2, kind: { _ in .other })]
    private static let yamlRules = [rule(#"^()([A-Za-z_][\w-]*)\s*:"#, name: 2, kind: { _ in .other })]

    static func rules(for ext: String, fileName: String) -> [Rule]? {
        if fileName == "Makefile" || fileName == "makefile" || ext == "mk" { return makeRules }
        switch ext {
        case "swift": return swiftRules
        case "py", "pyi", "pyw": return pythonRules
        case "js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts": return scriptRules
        case "go": return goRules
        case "rs": return rustRules
        case "rb", "rake": return rubyRules
        case "java", "kt", "kts", "scala", "cs", "groovy": return jvmRules
        case "c", "h", "cc", "cpp", "cxx", "hpp", "hh", "m", "mm": return cRules
        case "sh", "bash", "zsh": return shellRules
        case "yml", "yaml": return yamlRules
        default: return nil
        }
    }

    static func symbols(in text: String, rules: [Rule]) -> [OutlineItem] {
        var items: [OutlineItem] = []
        var number = 0
        text.enumerateLines { line, _ in
            number += 1
            let range = NSRange(line.startIndex..., in: line)
            for rule in rules {
                guard let found = rule.expression.firstMatch(in: line, range: range) else { continue }
                let keyword = rule.keyword > 0 ? Range(found.range(at: rule.keyword), in: line).map { String(line[$0]) } ?? "" : ""
                let name = Range(found.range(at: rule.name), in: line).map { String(line[$0]) } ?? keyword
                guard !name.isEmpty else { continue }
                let indent = Range(found.range(at: 1), in: line).map { line[$0].replacingOccurrences(of: "\t", with: "    ").count } ?? 0
                items.append(OutlineItem(title: name, kind: rule.kind(keyword), level: 1 + min(indent / 4, 3), line: number))
                break
            }
        }
        return items
    }
}
