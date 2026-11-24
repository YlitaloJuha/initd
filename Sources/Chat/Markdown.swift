import AppKit

/// Text styles for the conversation, and a small markdown renderer for finished replies.
/// While a reply streams it is shown as plain text; when a block ends it is re-rendered once.
enum ChatStyle {
    /// Claude's replies: the system font, or the system serif when the user prefers it.
    static var bodyFont: NSFont {
        let system = NSFont.systemFont(ofSize: 13.5)
        guard UserDefaults.standard.bool(forKey: Settings.serifReplies),
              let serif = system.fontDescriptor.withDesign(.serif), let font = NSFont(descriptor: serif, size: 14.5)
        else { return system }
        return font
    }

    /// Code: the chosen fixed-width family, or the system monospaced font.
    static var codeFont: NSFont {
        let family = UserDefaults.standard.string(forKey: Settings.codeFont) ?? ""
        if !family.isEmpty, let font = NSFontManager.shared.font(withFamily: family, traits: [], weight: 5, size: 12.5) { return font }
        return NSFont.monospacedSystemFont(ofSize: 12.5, weight: .regular)
    }

    private static func paragraph(before: CGFloat = 0, after: CGFloat = 8, line: CGFloat = 3, indent: CGFloat = 0, firstIndent: CGFloat? = nil) -> NSMutableParagraphStyle {
        let p = NSMutableParagraphStyle()
        p.paragraphSpacingBefore = before
        p.paragraphSpacing = after
        p.lineSpacing = line
        p.headIndent = indent
        p.firstLineHeadIndent = firstIndent ?? indent
        if indent > 0 { p.tabStops = [NSTextTab(textAlignment: .left, location: indent)] }
        return p
    }

    static var prompt: [NSAttributedString.Key: Any] {
        [.font: NSFont.systemFont(ofSize: 15, weight: .semibold), .foregroundColor: Theme.strong, .paragraphStyle: paragraph(before: 24, after: 8, line: 2)]
    }

    static var body: [NSAttributedString.Key: Any] {
        [.font: bodyFont, .foregroundColor: Theme.text, .paragraphStyle: paragraph()]
    }

    static var step: [NSAttributedString.Key: Any] {
        let p = paragraph(after: 3, line: 0)
        p.lineBreakMode = .byTruncatingTail
        return [.font: NSFont.monospacedSystemFont(ofSize: 11.5, weight: .regular), .foregroundColor: Theme.muted, .paragraphStyle: p]
    }

    static var note: [NSAttributedString.Key: Any] {
        [.font: NSFont.systemFont(ofSize: 12), .foregroundColor: Theme.muted, .paragraphStyle: paragraph(before: 4, after: 6)]
    }

    static var error: [NSAttributedString.Key: Any] {
        var attributes = body
        attributes[.foregroundColor] = NSColor.systemRed
        return attributes
    }

    // MARK: Markdown

    static func markdown(_ raw: String) -> NSAttributedString {
        let out = NSMutableAttributedString()
        var code: [String]?
        var table: [String] = []

        func add(_ text: NSAttributedString) {
            out.append(text)
            out.append(NSAttributedString(string: "\n", attributes: body))
        }

        for line in raw.components(separatedBy: "\n") {
            let trimmed = line.trimmingCharacters(in: .whitespaces)

            if trimmed.hasPrefix("```") {
                if let lines = code {
                    add(codeBlock(lines.joined(separator: "\n")))
                    code = nil
                } else {
                    code = []
                }
                continue
            }
            if code != nil {
                code?.append(line)
                continue
            }
            // Consecutive lines starting with | form a table; render it when the run ends.
            if trimmed.hasPrefix("|") {
                table.append(trimmed)
                continue
            }
            if !table.isEmpty {
                add(renderTable(table))
                table = []
            }
            if trimmed.isEmpty { continue }

            let indentLevel = CGFloat(line.prefix { $0 == " " }.count / 2)

            if let level = headingLevel(trimmed) {
                let sizes: [CGFloat] = [20, 17, 15, 13.5]
                let font = NSFont.systemFont(ofSize: sizes[level - 1], weight: .semibold)
                let text = String(trimmed.dropFirst(level + 1))
                add(inline(text, font: font, paragraph: paragraph(before: level < 3 ? 14 : 8, after: 6, line: 2)))
            } else if trimmed.hasPrefix("- ") || trimmed.hasPrefix("* ") || trimmed.hasPrefix("+ ") {
                let indent = 18 + indentLevel * 18
                add(inline("•\t" + trimmed.dropFirst(2), font: bodyFont, paragraph: paragraph(after: 4, indent: indent, firstIndent: indent - 14)))
            } else if let (number, rest) = numbered(trimmed) {
                let indent = 24 + indentLevel * 18
                add(inline("\(number).\t" + rest, font: bodyFont, paragraph: paragraph(after: 4, indent: indent, firstIndent: indent - 20)))
            } else if trimmed.hasPrefix(">") {
                let text = trimmed.dropFirst().trimmingCharacters(in: .whitespaces)
                add(inline(text, font: bodyFont, paragraph: paragraph(indent: 14), color: Theme.muted))
            } else {
                add(inline(trimmed, font: bodyFont, paragraph: paragraph()))
            }
        }
        if let lines = code { add(codeBlock(lines.joined(separator: "\n"))) }
        if !table.isEmpty { add(renderTable(table)) }

        if out.length > 0 { out.deleteCharacters(in: NSRange(location: out.length - 1, length: 1)) }
        return out
    }

    /// A markdown table as aligned monospaced columns with a bold header.
    private static func renderTable(_ lines: [String]) -> NSAttributedString {
        let rows: [[String]] = lines.map { line in
            line.trimmingCharacters(in: CharacterSet(charactersIn: "|")).components(separatedBy: "|").map { $0.trimmingCharacters(in: .whitespaces) }
        }.filter { row in !row.allSatisfy { !$0.isEmpty && $0.allSatisfy { "-: ".contains($0) } } } // drop the |---| rule
        let columns = rows.map(\.count).max() ?? 0
        let widths = (0..<columns).map { column in rows.map { $0.count > column ? $0[column].count : 0 }.max() ?? 0 }
        let out = NSMutableAttributedString()
        let style = paragraph(after: 2, line: 2)
        style.lineBreakMode = .byClipping
        for (index, row) in rows.enumerated() {
            let cells = (0..<columns).map { column -> String in
                let cell = row.count > column ? row[column] : ""
                return cell.padding(toLength: widths[column], withPad: " ", startingAt: 0)
            }
            let font = index == 0 ? NSFontManager.shared.convert(codeFont, toHaveTrait: .boldFontMask) : codeFont
            out.append(NSAttributedString(
                string: cells.joined(separator: "   ") + (index == rows.count - 1 ? "" : "\n"),
                attributes: [.font: font, .foregroundColor: index == 0 ? Theme.strong : Theme.text, .paragraphStyle: style]
            ))
        }
        return out
    }

    private static func headingLevel(_ line: String) -> Int? {
        let hashes = line.prefix { $0 == "#" }.count
        guard (1...4).contains(hashes), line.dropFirst(hashes).hasPrefix(" ") else { return nil }
        return hashes
    }

    private static func numbered(_ line: String) -> (String, String)? {
        let digits = line.prefix { $0.isNumber }
        guard !digits.isEmpty, digits.count <= 3 else { return nil }
        let rest = line.dropFirst(digits.count)
        guard rest.hasPrefix(". ") || rest.hasPrefix(") ") else { return nil }
        return (String(digits), String(rest.dropFirst(2)))
    }

    private static func codeBlock(_ text: String) -> NSAttributedString {
        let p = paragraph(before: 0, after: 0, line: 2, indent: 12)
        return NSAttributedString(string: text, attributes: [
            .font: codeFont,
            .foregroundColor: Theme.text,
            .backgroundColor: Theme.codeBackground,
            .paragraphStyle: p,
        ])
    }

    /// Bold, italic, inline code and links within one line.
    private static func inline(_ text: String, font: NSFont, paragraph: NSParagraphStyle, color: NSColor = Theme.text) -> NSAttributedString {
        let base: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color, .paragraphStyle: paragraph]
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        guard let parsed = try? NSAttributedString(markdown: text, options: options, baseURL: nil) else {
            return NSAttributedString(string: text, attributes: base)
        }
        let result = NSMutableAttributedString(attributedString: parsed)
        let full = NSRange(location: 0, length: result.length)
        result.addAttributes(base, range: full)
        result.enumerateAttribute(.inlinePresentationIntent, in: full) { value, range, _ in
            guard let number = value as? NSNumber else { return }
            let intent = InlinePresentationIntent(rawValue: number.uintValue)
            if intent.contains(.code) {
                result.addAttributes([.font: codeFont, .backgroundColor: Theme.codeBackground], range: range)
                return
            }
            var styled = font
            if intent.contains(.stronglyEmphasized) { styled = NSFontManager.shared.convert(styled, toHaveTrait: .boldFontMask) }
            if intent.contains(.emphasized) { styled = NSFontManager.shared.convert(styled, toHaveTrait: .italicFontMask) }
            result.addAttribute(.font, value: styled, range: range)
        }
        return result
    }
}
