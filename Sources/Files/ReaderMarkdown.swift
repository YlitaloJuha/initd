import AppKit

/// Fonts and base attributes for rendered markdown. Made on the main thread, because `Theme.attributes` measures
/// line heights with the text system; `ReaderMarkdown.render` then uses them on a background thread.
struct ReaderMarkdownStyle {
    let body: [NSAttributedString.Key: Any]
    let quote: [NSAttributedString.Key: Any]
    /// H1 to H6.
    let headings: [[NSAttributedString.Key: Any]]
    let code: [NSAttributedString.Key: Any]
    let frontMatter: [NSAttributedString.Key: Any]
    let label: [NSAttributedString.Key: Any]
    let note: [NSAttributedString.Key: Any]
    let cell: [NSAttributedString.Key: Any]
    let headerCell: [NSAttributedString.Key: Any]
    let number: [NSAttributedString.Key: Any]
    let codeFont: NSFont

    @MainActor
    static var current: ReaderMarkdownStyle {
        let codeFont = Theme.codeFont()
        let headingSpecs = [TextStyle.title1, TextStyle.title2, TextStyle.title3, TextStyle.reading.weight(.semibold), TextStyle.body.weight(.semibold), TextStyle.body.weight(.semibold)]
        return ReaderMarkdownStyle(
            body: Theme.attributes(TextStyle.reading),
            quote: Theme.attributes(TextStyle.reading, color: Theme.muted),
            headings: headingSpecs.map { Theme.attributes($0, color: Theme.strong) },
            code: Theme.attributes(TextStyle.code, font: codeFont),
            frontMatter: Theme.attributes(TextStyle.mono, color: Theme.muted),
            label: Theme.attributes(TextStyle.caption, color: Theme.muted),
            note: Theme.attributes(TextStyle.callout, color: Theme.muted),
            cell: Theme.attributes(TextStyle.body),
            headerCell: Theme.attributes(TextStyle.body.weight(.semibold), color: Theme.strong),
            number: Theme.attributes(TextStyle.reading, color: Theme.muted, tabular: true),
            codeFont: codeFont
        )
    }
}

/// Markdown for reading, in the manner of VS Code's preview: headings on thin rules, lists with real indents and
/// task boxes, fenced code as coloured blocks, tables with a grid, quotes with a bar, local images inline.
/// Separate from the conversation's renderer (`ChatStyle.markdown`), which stays as it is. Runs on any thread.
enum ReaderMarkdown {
    typealias Attributes = [NSAttributedString.Key: Any]

    /// `folder`: the markdown file's folder, for relative images.
    static func render(_ source: String, style: ReaderMarkdownStyle, folder: URL) -> NSAttributedString {
        let out = NSMutableAttributedString()
        let blocks = MarkdownBlocks.parse(source)
        let codeBlock = BlockStyle(fill: Theme.codeBackground, radius: Radius.m, outdent: 0)

        func append(_ text: NSAttributedString) {
            out.append(text)
            // The newline takes the attributes of the paragraph it ends, so the paragraph style covers it.
            var attributes = text.length > 0 ? text.attributes(at: text.length - 1, effectiveRange: nil) : style.body
            // …but not what belongs to the last word: a code span's fill would run to the edge of the line.
            for key in [NSAttributedString.Key.backgroundColor, .link, .attachment, .toolTip, .inlinePresentationIntent] { attributes[key] = nil }
            out.append(NSAttributedString(string: "\n", attributes: attributes))
        }

        for (index, block) in blocks.enumerated() {
            let first = out.length == 0
            let next = index + 1 < blocks.count ? blocks[index + 1] : nil
            switch block {
            case .frontMatter(let lines):
                append(fenced(label: "Front matter", lines: lines, attributes: style.frontMatter, fence: nil, style: style, block: codeBlock, first: first))
            case .heading(let level, let text):
                let base = style.headings[min(max(level, 1), 6) - 1]
                let spacing: (before: CGFloat, after: CGFloat) = switch level {
                case 1: (Space.x3, Space.xl)
                case 2: (Space.xxl, Space.xl)
                case 3: (Space.xl, Space.s)
                default: (Space.l, Space.xs)
                }
                let attributes = paragraph(base) {
                    $0.paragraphSpacingBefore = first ? 0 : spacing.before
                    $0.paragraphSpacing = spacing.after
                }
                let heading = NSMutableAttributedString(attributedString: inline(text, attributes, style: style))
                if level <= 2 { heading.addAttribute(.rule, value: Theme.border, range: NSRange(location: 0, length: heading.length)) }
                append(heading)
            case .paragraph(let text):
                append(inline(text, paragraph(style.body) { $0.paragraphSpacing = Space.l }, style: style))
            case .image(let alt, let source):
                append(image(alt: alt, source: source, folder: folder, style: style))
            case .listItem(let level, let marker, let task, let text):
                append(listItem(level: level, marker: marker, task: task, text: text, last: !isListItem(next), style: style))
            case .code(let info, let lines):
                append(fenced(label: info.split(separator: " ").first.map(String.init), lines: lines, attributes: style.code, fence: info, style: style, block: codeBlock, first: first))
            case .table(let header, let alignments, let rows):
                out.append(table(header: header, alignments: alignments, rows: rows, style: style))
            case .quote(let paragraphs):
                append(quote(paragraphs, style: style))
            case .rule:
                let attributes = paragraph(style.label) {
                    $0.minimumLineHeight = Space.xs
                    $0.maximumLineHeight = Space.xs
                    $0.paragraphSpacingBefore = Space.xs
                    $0.paragraphSpacing = Space.xxl
                }
                let rule = NSMutableAttributedString(string: "\u{00A0}", attributes: attributes)
                rule.addAttribute(.rule, value: Theme.border, range: NSRange(location: 0, length: rule.length))
                append(rule)
            }
        }
        if out.length > 0, out.mutableString.hasSuffix("\n") { out.deleteCharacters(in: NSRange(location: out.length - 1, length: 1)) }
        return out
    }

    private static func isListItem(_ block: MarkdownBlock?) -> Bool {
        if case .listItem = block { return true }
        return false
    }

    /// A copy of the attributes with its paragraph style changed.
    static func paragraph(_ base: Attributes, _ edit: (NSMutableParagraphStyle) -> Void) -> Attributes {
        var attributes = base
        let style = (base[.paragraphStyle] as? NSParagraphStyle)?.mutableCopy() as? NSMutableParagraphStyle ?? NSMutableParagraphStyle()
        edit(style)
        attributes[.paragraphStyle] = style
        return attributes
    }

    // MARK: Blocks

    /// A list item: the marker in a column of its own, the text hanging beside it, nested by level.
    private static func listItem(level: Int, marker: MarkdownBlock.ListMarker, task: Bool?, text: String, last: Bool, style: ReaderMarkdownStyle) -> NSAttributedString {
        let indent = CGFloat(level + 1) * Space.x3
        let attributes = paragraph(style.body) {
            $0.headIndent = indent
            $0.firstLineHeadIndent = indent - Space.x3 + (marker == .bullet ? Space.s : 0)
            $0.tabStops = [NSTextTab(textAlignment: .left, location: indent)]
            $0.paragraphSpacing = last ? Space.l : Space.xs
        }
        let line = NSMutableAttributedString()
        if let task {
            line.append(symbol(task ? "checkmark.square" : "square", attributes: attributes, label: task ? "Done" : "To do"))
        } else {
            switch marker {
            case .bullet:
                var bullet = attributes
                bullet[.foregroundColor] = Theme.muted
                line.append(NSAttributedString(string: "•", attributes: bullet))
            case .number(let number):
                var numbered = style.number
                numbered[.paragraphStyle] = attributes[.paragraphStyle]
                line.append(NSAttributedString(string: number + ".", attributes: numbered))
            }
        }
        line.append(NSAttributedString(string: "\t", attributes: attributes))
        line.append(inline(text, attributes, style: style))
        return line
    }

    /// An SF Symbol in the text, in `muted`, sitting on the text's middle.
    private static func symbol(_ name: String, attributes: Attributes, label: String) -> NSAttributedString {
        guard let glyph = NSImage(systemSymbolName: name, accessibilityDescription: label)?.withSymbolConfiguration(.init(pointSize: IconSize.status, weight: .regular)) else {
            return NSAttributedString(string: label, attributes: attributes)
        }
        let size = glyph.size
        // Symbols in attachments are drawn as they are: tint a copy so they follow the theme.
        let tinted = NSImage(size: size, flipped: false) { frame in
            glyph.draw(in: frame)
            Theme.muted.set()
            frame.fill(using: .sourceAtop)
            return true
        }
        tinted.accessibilityDescription = label
        let attachment = NSTextAttachment()
        attachment.image = tinted
        let font = attributes[.font] as? NSFont
        let middle = font.map { ($0.capHeight - size.height) / 2 } ?? 0
        attachment.bounds = NSRect(x: 0, y: middle, width: size.width, height: size.height)
        let text = NSMutableAttributedString(attachment: attachment)
        text.addAttributes(attributes, range: NSRange(location: 0, length: text.length))
        return text
    }

    /// A fenced block (or the front matter) as one rounded block: an optional caption line, then the lines, coloured
    /// when the fence names a language the tokeniser knows.
    private static func fenced(label: String?, lines: [String], attributes: Attributes, fence: String?, style: ReaderMarkdownStyle, block: BlockStyle, first: Bool) -> NSAttributedString {
        let out = NSMutableAttributedString()
        func inside(_ base: Attributes) -> Attributes {
            paragraph(base) {
                $0.headIndent = Metric.codeBlockPad
                $0.firstLineHeadIndent = Metric.codeBlockPad
                $0.tailIndent = -Metric.codeBlockPad
                $0.paragraphSpacing = 0
                $0.paragraphSpacingBefore = 0
            }
        }
        // Every block has a caption: its language, if the fence names one, and Copy. The chat and the reader both
        // handle the copy link (`TranscriptLink.copy`), reading the code from `.transcriptCopy`.
        let caption = inside(style.label)
        if let label, !label.isEmpty {
            out.append(NSAttributedString(string: label + "  ·  ", attributes: caption))
        }
        var copy = caption
        copy[.link] = TranscriptLink.copy.url
        copy[.transcriptCopy] = lines.joined(separator: "\n")
        copy[.foregroundColor] = Theme.link
        copy[.toolTip] = "Copy this code"
        out.append(NSAttributedString(string: "Copy", attributes: copy))
        out.append(NSAttributedString(string: "\n", attributes: caption))
        let body = NSMutableAttributedString(string: lines.joined(separator: "\n"), attributes: inside(attributes))
        if let fence { Highlighter.highlight(body, fence: fence) }
        out.append(body)
        let all = NSRange(location: 0, length: out.length)
        out.addAttribute(.block, value: block, range: all)
        // The block grows into the spacing around it; leave room for that and a gap to the text beside it.
        if out.length > 0 {
            let firstParagraph = out.mutableString.paragraphRange(for: NSRange(location: 0, length: 0))
            restyle(out, range: firstParagraph) { $0.paragraphSpacingBefore = first ? Metric.blockPadV : Metric.blockPadV + Space.xs }
            let lastParagraph = out.mutableString.paragraphRange(for: NSRange(location: out.length - 1, length: 0))
            restyle(out, range: lastParagraph) { $0.paragraphSpacing = Metric.blockPadV + Space.l }
        }
        return out
    }

    private static func restyle(_ text: NSMutableAttributedString, range: NSRange, _ edit: @escaping (NSMutableParagraphStyle) -> Void) {
        text.enumerateAttribute(.paragraphStyle, in: range) { value, run, _ in
            let style = (value as? NSParagraphStyle)?.mutableCopy() as? NSMutableParagraphStyle ?? NSMutableParagraphStyle()
            edit(style)
            text.addAttribute(.paragraphStyle, value: style, range: run)
        }
    }

    /// A table as a text table: a hairline grid, the header row on a raised fill, cells padded as in VS Code's preview.
    private static func table(header: [String], alignments: [MarkdownBlock.Alignment], rows: [[String]], style: ReaderMarkdownStyle) -> NSAttributedString {
        let out = NSMutableAttributedString()
        let table = NSTextTable()
        table.numberOfColumns = header.count
        table.collapsesBorders = true
        table.layoutAlgorithm = .automaticLayoutAlgorithm
        // Without a width a text block sizes itself oddly (a table runs past the column, a quote collapses).
        table.setContentWidth(100, type: .percentageValueType)
        let all = [header] + rows
        for (row, cells) in all.enumerated() {
            for (column, cell) in cells.enumerated() {
                let block = NSTextTableBlock(table: table, startingRow: row, rowSpan: 1, startingColumn: column, columnSpan: 1)
                block.setBorderColor(Theme.border)
                block.setWidth(Stroke.hairline, type: .absoluteValueType, for: .border)
                block.setWidth(Space.xs, type: .absoluteValueType, for: .padding, edge: .minY)
                block.setWidth(Space.xs, type: .absoluteValueType, for: .padding, edge: .maxY)
                block.setWidth(Space.m, type: .absoluteValueType, for: .padding, edge: .minX)
                block.setWidth(Space.m, type: .absoluteValueType, for: .padding, edge: .maxX)
                if row == 0 { block.backgroundColor = Theme.raised }
                if row == all.count - 1 { block.setWidth(Space.l, type: .absoluteValueType, for: .margin, edge: .maxY) }
                let alignment: NSTextAlignment = switch alignments.indices.contains(column) ? alignments[column] : .left {
                case .left: .left
                case .centre: .center
                case .right: .right
                }
                let attributes = paragraph(row == 0 ? style.headerCell : style.cell) {
                    $0.textBlocks = [block]
                    $0.alignment = alignment
                    $0.paragraphSpacing = 0
                    $0.paragraphSpacingBefore = 0
                }
                out.append(inline(cell.isEmpty ? "\u{00A0}" : cell, attributes, style: style))
                out.append(NSAttributedString(string: "\n", attributes: attributes))
            }
        }
        return out
    }

    /// A block quote: `muted` text beside a bar, all its paragraphs in one block so the bar runs unbroken.
    private static func quote(_ paragraphs: [String], style: ReaderMarkdownStyle) -> NSAttributedString {
        let block = NSTextBlock()
        block.setContentWidth(100, type: .percentageValueType)
        block.setWidth(Stroke.indicator, type: .absoluteValueType, for: .border, edge: .minX)
        block.setBorderColor(Theme.quoteBar, for: .minX)
        block.setWidth(Space.l, type: .absoluteValueType, for: .padding, edge: .minX)
        block.setWidth(Space.l, type: .absoluteValueType, for: .margin, edge: .maxY)
        let out = NSMutableAttributedString()
        for (index, text) in paragraphs.enumerated() {
            let attributes = paragraph(style.quote) {
                $0.textBlocks = [block]
                $0.paragraphSpacing = index == paragraphs.count - 1 ? 0 : Space.s
            }
            if index > 0 { out.append(NSAttributedString(string: "\n", attributes: attributes)) }
            out.append(inline(text, attributes, style: style))
        }
        return out
    }

    /// A local image, scaled to fit the column; a remote one is never fetched (no outside requests).
    private static func image(alt: String, source: String, folder: URL, style: ReaderMarkdownStyle) -> NSAttributedString {
        let noteStyle = paragraph(style.note) { $0.paragraphSpacing = Space.l }
        if let url = URL(string: source), let scheme = url.scheme?.lowercased(), scheme != "file" {
            return NSAttributedString(string: "Image not loaded: \(url.host ?? source)", attributes: noteStyle)
        }
        let path = source.removingPercentEncoding ?? source
        let file = URL(fileURLWithPath: path, relativeTo: folder).standardizedFileURL
        guard let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= ReaderDocument.maxImageBytes,
              let picture = NSImage(contentsOf: file), picture.size.width > 0, picture.size.height > 0
        else { return NSAttributedString(string: "Image not found: \(source)", attributes: noteStyle) }
        let scale = min(1, Metric.readingWidth / picture.size.width, maxImageHeight / picture.size.height)
        let attachment = NSTextAttachment()
        attachment.image = picture
        attachment.bounds = NSRect(x: 0, y: 0, width: (picture.size.width * scale).rounded(), height: (picture.size.height * scale).rounded())
        picture.accessibilityDescription = alt
        let out = NSMutableAttributedString(attachment: attachment)
        // No fixed line height here: it would clip the picture to one line of text.
        let holder = NSMutableParagraphStyle()
        holder.paragraphSpacing = Space.l
        out.addAttributes([.paragraphStyle: holder, .toolTip: alt], range: NSRange(location: 0, length: out.length))
        return out
    }

    /// The tallest an image is shown, so one picture does not fill the screen.
    private static let maxImageHeight = Metric.readingWidth * 2 / 3

    // MARK: Inline

    private static let bareURL = try! NSRegularExpression(pattern: #"https?://[^\s<>()\[\]`]+[^\s<>()\[\]`.,;:!?'"]"#)

    /// Emphasis, code, links and strikethrough within a block, on the block's own attributes.
    static func inline(_ text: String, _ base: Attributes, style: ReaderMarkdownStyle) -> NSAttributedString {
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        guard let parsed = try? NSAttributedString(markdown: text, options: options, baseURL: nil) else {
            return NSAttributedString(string: text, attributes: base)
        }
        let result = NSMutableAttributedString(attributedString: parsed)
        let full = NSRange(location: 0, length: result.length)
        result.addAttributes(base, range: full)
        let font = base[.font] as? NSFont
        result.enumerateAttribute(.inlinePresentationIntent, in: full) { value, range, _ in
            guard let number = value as? NSNumber else { return }
            let intent = InlinePresentationIntent(rawValue: number.uintValue)
            if intent.contains(.code) {
                let size = font.map { min($0.pointSize, style.codeFont.pointSize) } ?? style.codeFont.pointSize
                result.addAttributes([.font: NSFont(descriptor: style.codeFont.fontDescriptor, size: size) ?? style.codeFont, .backgroundColor: Theme.codeBackground], range: range)
                return
            }
            if intent.contains(.strikethrough) { result.addAttribute(.strikethroughStyle, value: NSUnderlineStyle.single.rawValue, range: range) }
            var traits: NSFontDescriptor.SymbolicTraits = []
            if intent.contains(.stronglyEmphasized) { traits.insert(.bold) }
            if intent.contains(.emphasized) { traits.insert(.italic) }
            if let font, !traits.isEmpty, let styled = NSFont(descriptor: font.fontDescriptor.withSymbolicTraits(traits), size: font.pointSize) {
                result.addAttribute(.font, value: styled, range: range)
            }
        }
        // Bare addresses ("Open http://localhost:8000") become links too, outside code.
        let string = result.string
        for match in bareURL.matches(in: string, range: NSRange(string.startIndex..., in: string)) {
            guard result.attribute(.link, at: match.range.location, effectiveRange: nil) == nil,
                  (result.attribute(.inlinePresentationIntent, at: match.range.location, effectiveRange: nil) as? NSNumber).map({ !InlinePresentationIntent(rawValue: $0.uintValue).contains(.code) }) ?? true,
                  let range = Range(match.range, in: string), let url = URL(string: String(string[range]))
            else { continue }
            result.addAttribute(.link, value: url, range: match.range)
        }
        result.enumerateAttribute(.link, in: NSRange(location: 0, length: result.length)) { value, range, _ in
            if value != nil { result.addAttribute(.foregroundColor, value: Theme.link, range: range) }
        }
        return result
    }
}
