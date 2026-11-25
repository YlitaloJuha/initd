import Foundation

/// One block of a markdown document as the reader shows it. Inline markup (emphasis, code, links) is left in the
/// text for the renderer; this only decides what kind of block each run of lines is.
enum MarkdownBlock: Equatable {
    enum ListMarker: Equatable {
        case bullet
        /// The number as written, "3" for `3.` or `3)`.
        case number(String)
    }

    enum Alignment: Equatable { case left, centre, right }

    /// The YAML between a `---` on the first line and the next `---`.
    case frontMatter([String])
    case heading(level: Int, text: String)
    /// Lines joined with a space: soft-wrapped source reads as one paragraph.
    case paragraph(String)
    /// A paragraph that is only an image: `![alt](source)`.
    case image(alt: String, source: String)
    /// `level` counts from 0; `task` is nil for an ordinary item, else whether its box is ticked.
    case listItem(level: Int, marker: ListMarker, task: Bool?, text: String)
    /// A fenced block: the info string after the fence (the language), and the lines inside.
    case code(info: String, lines: [String])
    case table(header: [String], alignments: [Alignment], rows: [[String]])
    /// The paragraphs of a block quote.
    case quote([String])
    case rule
}

/// Splits markdown into blocks, one left-to-right pass over the lines. CommonMark-shaped, not complete: it covers
/// what READMEs, guides and instruction files use (ATX and setext headings, fences, lists with task boxes, tables,
/// quotes, rules, front matter, images on their own line). Foundation only, safe on any thread.
enum MarkdownBlocks {
    static func parse(_ source: String) -> [MarkdownBlock] {
        let lines = source.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
        var blocks: [MarkdownBlock] = []
        var index = 0

        // Front matter only counts on the very first line.
        if lines.first?.trimmingCharacters(in: .whitespaces) == "---",
           let end = lines.indices.dropFirst().first(where: { lines[$0].trimmingCharacters(in: .whitespaces) == "---" }) {
            blocks.append(.frontMatter(Array(lines[1..<end])))
            index = end + 1
        }

        var paragraph: [String] = []
        /// The indents of the open list levels, outermost first: nesting follows the source's own indent unit.
        var listIndents: [Int] = []

        func flushParagraph() {
            guard !paragraph.isEmpty else { return }
            if paragraph.count == 1, let image = image(paragraph[0]) {
                blocks.append(image)
            } else {
                blocks.append(.paragraph(paragraph.joined(separator: " ")))
            }
            paragraph = []
        }

        while index < lines.count {
            let line = lines[index]
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            let indent = Self.indent(of: line)
            if trimmed.isEmpty {
                flushParagraph()
                index += 1
                continue
            }
            if let fence = fenceOpening(trimmed) {
                flushParagraph()
                var body: [String] = []
                index += 1
                while index < lines.count {
                    let inner = lines[index]
                    if isFenceClosing(inner.trimmingCharacters(in: .whitespaces), fence: fence.marker) { index += 1; break }
                    body.append(dropIndent(inner, upTo: indent))
                    index += 1
                }
                blocks.append(.code(info: fence.info, lines: body))
                continue
            }
            if indent < 4, let heading = atxHeading(trimmed) {
                flushParagraph()
                listIndents = []
                blocks.append(heading)
                index += 1
                continue
            }
            if !paragraph.isEmpty, indent < 4, let level = setextLevel(trimmed) {
                blocks.append(.heading(level: level, text: paragraph.joined(separator: " ")))
                paragraph = []
                index += 1
                continue
            }
            if indent < 4, isRule(trimmed) {
                flushParagraph()
                listIndents = []
                blocks.append(.rule)
                index += 1
                continue
            }
            if trimmed.contains("|"), index + 1 < lines.count, let alignments = separatorRow(lines[index + 1]) {
                flushParagraph()
                listIndents = []
                let header = cells(trimmed)
                var rows: [[String]] = []
                index += 2
                while index < lines.count {
                    let row = lines[index].trimmingCharacters(in: .whitespaces)
                    guard !row.isEmpty, row.contains("|") else { break }
                    rows.append(cells(row))
                    index += 1
                }
                let width = max(header.count, alignments.count)
                blocks.append(.table(header: pad(header, to: width), alignments: Array((alignments + Array(repeating: .left, count: width)).prefix(width)), rows: rows.map { pad($0, to: width) }))
                continue
            }
            if trimmed.hasPrefix(">") {
                flushParagraph()
                listIndents = []
                var paragraphs: [String] = []
                var current: [String] = []
                while index < lines.count {
                    let quoted = lines[index].trimmingCharacters(in: .whitespaces)
                    guard quoted.hasPrefix(">") else { break }
                    var text = quoted.dropFirst()
                    if text.hasPrefix(" ") { text = text.dropFirst() }
                    let content = text.trimmingCharacters(in: .whitespaces)
                    if content.isEmpty {
                        if !current.isEmpty { paragraphs.append(current.joined(separator: " ")) }
                        current = []
                    } else {
                        current.append(content)
                    }
                    index += 1
                }
                if !current.isEmpty { paragraphs.append(current.joined(separator: " ")) }
                blocks.append(.quote(paragraphs))
                continue
            }
            if let item = listItem(line) {
                flushParagraph()
                while let last = listIndents.last, last > item.indent { listIndents.removeLast() }
                if listIndents.last.map({ $0 < item.indent }) ?? true { listIndents.append(item.indent) }
                var text = item.text
                index += 1
                // Continuation lines belong to the item until a blank line or another block starts.
                while index < lines.count {
                    let next = lines[index]
                    let nextTrimmed = next.trimmingCharacters(in: .whitespaces)
                    guard !nextTrimmed.isEmpty, !startsBlock(next, following: index + 1 < lines.count ? lines[index + 1] : nil) else { break }
                    text += " " + nextTrimmed
                    index += 1
                }
                var task: Bool?
                if text.hasPrefix("[ ] ") || text == "[ ]" {
                    task = false
                    text = String(text.dropFirst(3)).trimmingCharacters(in: .whitespaces)
                } else if text.lowercased().hasPrefix("[x] ") || text.lowercased() == "[x]" {
                    task = true
                    text = String(text.dropFirst(3)).trimmingCharacters(in: .whitespaces)
                }
                blocks.append(.listItem(level: listIndents.count - 1, marker: item.marker, task: task, text: text))
                continue
            }
            if indent == 0 { listIndents = [] }
            paragraph.append(trimmed)
            index += 1
        }
        flushParagraph()
        return blocks
    }

    // MARK: Lines

    /// Leading spaces, a tab counting as four.
    static func indent(of line: String) -> Int {
        var count = 0
        for character in line {
            if character == " " { count += 1 } else if character == "\t" { count += 4 } else { break }
        }
        return count
    }

    private static func dropIndent(_ line: String, upTo count: Int) -> String {
        var dropped = 0
        var rest = Substring(line)
        while dropped < count, let first = rest.first, first == " " {
            rest = rest.dropFirst()
            dropped += 1
        }
        return String(rest)
    }

    private static func fenceOpening(_ trimmed: String) -> (marker: String, info: String)? {
        for character in ["`", "~"] {
            let run = trimmed.prefix { String($0) == character }.count
            guard run >= 3 else { continue }
            let info = trimmed.dropFirst(run).trimmingCharacters(in: .whitespaces)
            if character == "`", info.contains("`") { return nil }
            return (String(repeating: character, count: run), info)
        }
        return nil
    }

    private static func isFenceClosing(_ trimmed: String, fence: String) -> Bool {
        guard let character = fence.first else { return false }
        return trimmed.hasPrefix(fence) && trimmed.allSatisfy { $0 == character }
    }

    private static func atxHeading(_ trimmed: String) -> MarkdownBlock? {
        let hashes = trimmed.prefix { $0 == "#" }.count
        guard (1...6).contains(hashes) else { return nil }
        let rest = trimmed.dropFirst(hashes)
        guard rest.isEmpty || rest.hasPrefix(" ") || rest.hasPrefix("\t") else { return nil }
        var title = rest.trimmingCharacters(in: .whitespaces)
        if let closing = title.range(of: #"\s+#+$"#, options: .regularExpression) { title.removeSubrange(closing) } else if title.allSatisfy({ $0 == "#" }) { title = "" }
        return .heading(level: hashes, text: title)
    }

    private static func setextLevel(_ trimmed: String) -> Int? {
        if trimmed.allSatisfy({ $0 == "=" }) { return 1 }
        if trimmed.count >= 2, trimmed.allSatisfy({ $0 == "-" }) { return 2 }
        return nil
    }

    /// `---`, `***`, `___`, spaces allowed between.
    private static func isRule(_ trimmed: String) -> Bool {
        let marks = trimmed.filter { $0 != " " }
        guard marks.count >= 3, let first = marks.first, "-*_".contains(first) else { return false }
        return marks.allSatisfy { $0 == first }
    }

    private static func image(_ text: String) -> MarkdownBlock? {
        let pattern = #"^!\[([^\]]*)\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)$"#
        guard let regex = try? NSRegularExpression(pattern: pattern),
              let match = regex.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)),
              let alt = Range(match.range(at: 1), in: text), let source = Range(match.range(at: 2), in: text)
        else { return nil }
        return .image(alt: String(text[alt]), source: String(text[source]))
    }

    private struct Item {
        let indent: Int
        let marker: MarkdownBlock.ListMarker
        let text: String
    }

    private static func listItem(_ line: String) -> Item? {
        let indent = Self.indent(of: line)
        let body = line.drop { $0 == " " || $0 == "\t" }
        if let first = body.first, "-*+".contains(first) {
            let rest = body.dropFirst()
            guard rest.isEmpty || rest.first == " " || rest.first == "\t" else { return nil }
            return Item(indent: indent, marker: .bullet, text: rest.trimmingCharacters(in: .whitespaces))
        }
        let digits = body.prefix { $0.isASCII && $0.isNumber }
        guard !digits.isEmpty, digits.count <= 9 else { return nil }
        let rest = body.dropFirst(digits.count)
        guard let delimiter = rest.first, delimiter == "." || delimiter == ")" else { return nil }
        let after = rest.dropFirst()
        guard after.isEmpty || after.first == " " || after.first == "\t" else { return nil }
        return Item(indent: indent, marker: .number(String(digits)), text: after.trimmingCharacters(in: .whitespaces))
    }

    /// True when a line opens a block of its own, so it cannot continue a list item.
    private static func startsBlock(_ line: String, following: String?) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        if listItem(line) != nil || fenceOpening(trimmed) != nil || trimmed.hasPrefix(">") { return true }
        if indent(of: line) < 4, atxHeading(trimmed) != nil || isRule(trimmed) { return true }
        if trimmed.contains("|"), let following, separatorRow(following) != nil { return true }
        return false
    }

    // MARK: Tables

    /// `| --- | :-: | --: |`: the column alignments, or nil when the line is not a table's separator row.
    static func separatorRow(_ line: String) -> [MarkdownBlock.Alignment]? {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard trimmed.contains("-"), trimmed.contains("|") || trimmed.contains(":") else { return nil }
        let parts = cells(trimmed)
        guard !parts.isEmpty else { return nil }
        var alignments: [MarkdownBlock.Alignment] = []
        for part in parts {
            let cell = part.trimmingCharacters(in: .whitespaces)
            guard !cell.isEmpty, cell.allSatisfy({ $0 == "-" || $0 == ":" }), cell.contains("-") else { return nil }
            let left = cell.hasPrefix(":"), right = cell.hasSuffix(":")
            alignments.append(left && right ? .centre : right ? .right : .left)
        }
        return alignments
    }

    /// A row's cells: outer pipes dropped, `\|` kept as a pipe, pipes inside `code` not splitting.
    static func cells(_ row: String) -> [String] {
        var text = Substring(row.trimmingCharacters(in: .whitespaces))
        if text.hasPrefix("|") { text = text.dropFirst() }
        if text.hasSuffix("|"), !text.hasSuffix("\\|") { text = text.dropLast() }
        var cells: [String] = []
        var current = ""
        var inCode = false
        var escaped = false
        for character in text {
            if escaped {
                current.append(character)
                escaped = false
            } else if character == "\\" {
                escaped = true
            } else if character == "`" {
                inCode.toggle()
                current.append(character)
            } else if character == "|", !inCode {
                cells.append(current.trimmingCharacters(in: .whitespaces))
                current = ""
            } else {
                current.append(character)
            }
        }
        if escaped { current.append("\\") }
        cells.append(current.trimmingCharacters(in: .whitespaces))
        return cells
    }

    private static func pad(_ row: [String], to width: Int) -> [String] {
        Array((row + Array(repeating: "", count: max(0, width - row.count))).prefix(width))
    }
}

/// Where a link in a rendered markdown file goes. Decided here so the rules can be tested; the reader acts on it.
enum ReaderLink: Equatable {
    /// `#seed-data`: a heading in the same document.
    case anchor(String)
    /// A file on disk (an absolute path), and the heading to scroll to, if any.
    case file(path: String, anchor: String?)
    /// A local server: the side browser.
    case browser(URL)
    /// The web and mail: the default app.
    case external(URL)
    /// A relative link to a file that is not there, as written.
    case missing(String)

    /// Hosts that mean "this Mac": the same rule the script runner uses to open its output in the side browser.
    static let localHosts: Set<String> = ["localhost", "127.0.0.1", "0.0.0.0"]

    /// `document`: the absolute path of the markdown file the link is in. `exists` checks a path on disk.
    static func resolve(_ url: URL, document: String, exists: (String) -> Bool) -> ReaderLink? {
        switch url.scheme?.lowercased() {
        case "http", "https":
            guard let host = url.host?.lowercased() else { return nil }
            guard localHosts.contains(host) else { return .external(url) }
            if host == "0.0.0.0", var parts = URLComponents(url: url, resolvingAgainstBaseURL: false) {
                parts.host = "localhost"
                return .browser(parts.url ?? url)
            }
            return .browser(url)
        case "mailto":
            return .external(url)
        case "file":
            return exists(url.path) ? .file(path: url.path, anchor: url.fragment) : .missing(url.path)
        case nil:
            let path = url.path
            if path.isEmpty {
                guard let fragment = url.fragment, !fragment.isEmpty else { return nil }
                return .anchor(fragment)
            }
            let base = URL(fileURLWithPath: document).deletingLastPathComponent()
            let target = URL(fileURLWithPath: path, relativeTo: base).standardizedFileURL.path
            return exists(target) ? .file(path: target, anchor: url.fragment) : .missing(path)
        default:
            return .external(url)
        }
    }
}
