import Foundation

/// A heading in a markdown file: `## Seed data` is level 2, title "Seed data", on its source line.
struct MarkdownHeading: Equatable {
    let level: Int
    let title: String
    /// 1-based line in the markdown source.
    let line: Int
}

/// The headings of a markdown file, and where they land in the rendered text. The reader uses them for the
/// breadcrumb's heading path, for `#anchor` links, and to place a source line in the rendered document.
/// Found from the source, not from fonts in the rendering, so a change to how headings look cannot break it.
enum MarkdownOutline {
    /// ATX headings (`#` to `######`), outside fenced code blocks and front matter. Titles are plain text.
    static func headings(in source: String) -> [MarkdownHeading] {
        var found: [MarkdownHeading] = []
        var fence: String?
        let lines = source.components(separatedBy: "\n")
        var start = 0
        if lines.first?.trimmingCharacters(in: .whitespaces) == "---", let end = lines.dropFirst().firstIndex(where: { $0.trimmingCharacters(in: .whitespaces) == "---" }) {
            start = end + 1 // front matter
        }
        for index in start..<lines.count {
            let trimmed = lines[index].trimmingCharacters(in: .whitespaces)
            if let open = fence {
                if trimmed.hasPrefix(open) { fence = nil }
                continue
            }
            if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                fence = String(trimmed.prefix(3))
                continue
            }
            let hashes = trimmed.prefix { $0 == "#" }.count
            guard (1...6).contains(hashes), lines[index].prefix(while: { $0 == " " }).count < 4 else { continue }
            let rest = trimmed.dropFirst(hashes)
            guard rest.isEmpty || rest.hasPrefix(" ") || rest.hasPrefix("\t") else { continue }
            var title = rest.trimmingCharacters(in: .whitespaces)
            // A closing run of #s is not part of the title.
            if let closing = title.range(of: #"\s+#+$"#, options: .regularExpression) { title.removeSubrange(closing) } else if title.allSatisfy({ $0 == "#" }) { title = "" }
            let text = plain(title)
            guard !text.isEmpty else { continue }
            found.append(MarkdownHeading(level: hashes, title: text, line: index + 1))
        }
        return found
    }

    /// Inline markdown as the reader shows it: emphasis, code marks and link targets removed.
    static func plain(_ inline: String) -> String {
        var text = inline
        // Images and links keep their text: ![alt](src) -> alt, [text](url) -> text.
        text = text.replacingOccurrences(of: #"!?\[([^\]]*)\]\([^)]*\)"#, with: "$1", options: .regularExpression)
        text = text.replacingOccurrences(of: #"(\*\*|__)(.+?)\1"#, with: "$2", options: .regularExpression)
        text = text.replacingOccurrences(of: #"(?<![\w*])[*_](?=\S)(.+?)(?<=\S)[*_](?![\w*])"#, with: "$1", options: .regularExpression)
        text = text.replacingOccurrences(of: "`", with: "")
        return text.trimmingCharacters(in: .whitespaces)
    }

    /// The anchor GitHub gives a heading: lower case, punctuation dropped, spaces as hyphens.
    static func slug(_ title: String) -> String {
        let lowered = plain(title).lowercased()
        var out = ""
        for character in lowered {
            if character.isLetter || character.isNumber || character == "-" || character == "_" {
                out.append(character)
            } else if character == " " {
                out.append("-")
            }
        }
        return out
    }

    /// The heading an anchor names: by slug ("seed-data") or by its title ("Seed data"), with or without `#`.
    static func index(ofAnchor anchor: String, in headings: [MarkdownHeading]) -> Int? {
        let wanted = anchor.hasPrefix("#") ? String(anchor.drop { $0 == "#" }).trimmingCharacters(in: .whitespaces) : anchor
        let key = slug(wanted)
        return headings.firstIndex { slug($0.title) == key || $0.title.caseInsensitiveCompare(wanted) == .orderedSame }
    }

    /// The last heading at or above a source line: where a line of the source sits in the rendered document.
    static func index(containingLine line: Int, in headings: [MarkdownHeading]) -> Int? {
        headings.lastIndex { $0.line <= line }
    }

    /// Where each heading starts in the rendered text (UTF-16 offsets), found in order, as whole lines equal to
    /// the heading's title. A heading the rendering does not show as its own line is nil.
    static func locate(_ headings: [MarkdownHeading], in rendered: String) -> [Int?] {
        let text = rendered as NSString
        var lines: [(start: Int, text: String)] = []
        text.enumerateSubstrings(in: NSRange(location: 0, length: text.length), options: .byLines) { line, range, _, _ in
            lines.append((range.location, (line ?? "").trimmingCharacters(in: .whitespaces)))
        }
        var next = 0
        return headings.map { heading in
            guard let found = lines[next...].firstIndex(where: { $0.text == heading.title }) else { return nil }
            next = found + 1
            return lines[found].start
        }
    }

    /// The chain of headings a rendered offset is under, outermost first: H1 > H2 > H3.
    static func path(at offset: Int, headings: [MarkdownHeading], offsets: [Int?]) -> [MarkdownHeading] {
        var chain: [MarkdownHeading] = []
        for (heading, start) in zip(headings, offsets) {
            guard let start else { continue }
            if start > offset { break }
            chain.removeAll { $0.level >= heading.level }
            chain.append(heading)
        }
        return chain
    }
}
