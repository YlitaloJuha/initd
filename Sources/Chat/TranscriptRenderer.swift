import AppKit

/// Turns transcript entries into text for the conversation's text view. Each entry becomes one or more paragraphs
/// ending in a newline, every character tagged with `.transcriptEntry` so the entry can be found and redrawn.
///
/// Spacing between entries is decided here, from the entry before: a turn starts well clear of the last one, its
/// steps sit close under the prompt, the reply a little further, the footer close under the reply.
@MainActor
enum TranscriptRenderer {
    struct Context {
        /// The repo, for links to its files and for images in replies.
        var root: URL?
        var expanded: Set<Int> = []
        var openSteps: Set<String> = []
        /// For the reply that is streaming: how much of its markdown is finished (UTF-16 units).
        var settled: Int?
    }

    static func render(_ entry: TranscriptEntry, index: Int, previous: TranscriptEntry.Kind?, context: Context) -> NSAttributedString {
        let out: NSMutableAttributedString
        switch entry {
        case .prompt(let text, _): out = prompt(text)
        case .reply(let markdown): out = reply(markdown, settled: context.settled, root: context.root)
        case .steps(let group): out = steps(group, index: index, context: context)
        case .note(let kind, let text): out = note(kind, text)
        case .output(let text): out = output(text)
        case .command(let text): out = reply(text, settled: nil, root: context.root)
        case .error(let text): out = error(text)
        case .turnEnd(let footer): out = turnEnd(footer)
        case .legacy(let rtf): out = legacy(rtf)
        }
        if out.length == 0 || !out.mutableString.hasSuffix("\n") { out.append(NSAttributedString(string: "\n", attributes: ChatStyle.reading)) }
        if entry.kind != .legacy { space(out, before: gap(after: previous, before: entry.kind)) }
        out.removeAttribute(.transcriptKind, range: NSRange(location: 0, length: out.length))
        out.addAttribute(.transcriptEntry, value: index, range: NSRange(location: 0, length: out.length))
        return out
    }

    /// The gap above an entry, given the one before it. A prompt's fill reaches `blockPadV` past its text, so what
    /// follows a prompt starts that much lower to keep the gap visible.
    static func gap(after previous: TranscriptEntry.Kind?, before kind: TranscriptEntry.Kind) -> CGFloat {
        guard let previous else { return kind == .prompt ? Metric.blockPadV : 0 }
        let base: CGFloat = switch kind {
        case .prompt: Space.x4 + Metric.blockPadV
        case .reply: Space.l
        case .steps, .note, .output, .error, .turnEnd: Space.m
        case .legacy: 0
        }
        return previous == .prompt && kind != .prompt ? base + Metric.blockPadV : base
    }

    // MARK: Entries

    private static func prompt(_ text: String) -> NSMutableAttributedString {
        var attributes = Theme.attributes(TextStyle.prompt, color: Theme.strong)
        attributes[.block] = BlockStyle(fill: Theme.promptFill, radius: Radius.m, outdent: Metric.blockPadH)
        let out = NSMutableAttributedString(string: text.trimmingCharacters(in: .whitespacesAndNewlines) + "\n", attributes: attributes)
        restyleLast(out) { $0.paragraphSpacing = Metric.blockPadV }
        return out
    }

    private static func reply(_ markdown: String, settled: Int?, root: URL?) -> NSMutableAttributedString {
        guard let settled else { return trimmed(ChatStyle.render(markdown, root: root)) }
        // Streaming: finished paragraphs rendered, the one still arriving plain.
        let source = markdown as NSString
        let cut = min(settled, source.length)
        let out = NSMutableAttributedString()
        if cut > 0 { out.append(trimmed(ChatStyle.render(source.substring(to: cut), root: root))) }
        let tail = source.substring(from: cut)
        // The newline takes the tail's look, so text streaming in later can copy it from there.
        out.append(NSAttributedString(string: tail + "\n", attributes: plainTail(tail)))
        return out
    }

    /// The part of a reply still streaming in, before it is rendered: reading text, or code once a fence opened.
    private static func plainTail(_ tail: String) -> [NSAttributedString.Key: Any] {
        let base = MarkdownStream.opensFence(tail) ?Theme.attributes(TextStyle.code, font: Theme.codeFont()) : ChatStyle.reading
        return ReaderMarkdown.paragraph(base) { $0.paragraphSpacing = 0 }
    }

    private static func steps(_ group: StepGroup, index: Int, context: Context) -> NSMutableAttributedString {
        let expanded = context.expanded.contains(index)
        var base = Theme.attributes(TextStyle.mono, color: Theme.muted)
        base = ReaderMarkdown.paragraph(base) { $0.lineBreakMode = .byTruncatingTail }
        var line = base
        line[.link] = TranscriptLink.steps(index).url
        line[.cursor] = NSCursor.pointingHand
        let status: (String, NSColor, String) = switch TranscriptText.mark(group) {
        case .running: ("circle.dotted", Theme.muted, "Running")
        case .succeeded: ("checkmark", Theme.added, "Done")
        case .failed: ("xmark", Theme.removed, "Failed")
        }
        // Only the words are the link, so its accessible name is the line itself ("4 steps · …"), not the glyphs.
        let out = NSMutableAttributedString()
        out.append(glyph(status.0, color: status.1, attributes: base, label: status.2))
        out.append(NSAttributedString(string: " ", attributes: base))
        out.append(NSAttributedString(string: TranscriptText.stepsLine(group), attributes: line))
        out.append(NSAttributedString(string: " ", attributes: base))
        out.append(glyph(expanded ? "chevron.down" : "chevron.right", color: Theme.faint, attributes: base, label: expanded ? "Hide steps" : "Show steps"))
        out.append(NSAttributedString(string: "\n", attributes: base))
        guard expanded else { return out }

        for (position, step) in group.steps.enumerated() {
            let indent = step.subagent ? Space.xl + Space.xl : Space.xl
            let row = ReaderMarkdown.paragraph(base) {
                $0.firstLineHeadIndent = indent
                $0.headIndent = indent
                $0.paragraphSpacingBefore = position == 0 ? Space.xs : 0
            }
            let mark: (String, NSColor, String) = !step.finished ? ("circle.dotted", Theme.muted, "Running")
                : step.failed ? ("xmark", Theme.removed, "Failed") : ("checkmark", Theme.muted, "Done")
            out.append(glyph(mark.0, color: mark.1, attributes: row, label: mark.2))
            out.append(NSAttributedString(string: " ", attributes: row))
            var link = row
            link[.link] = TranscriptLink.step(index, position).url
            link[.cursor] = NSCursor.pointingHand
            out.append(NSAttributedString(string: step.title, attributes: link))
            out.append(NSAttributedString(string: "\n", attributes: row))
            if context.openSteps.contains("\(index)/\(position)") { out.append(stepDetail(step, indent: indent)) }
        }
        return out
    }

    /// What one step was given and what it returned, in a code block under its line.
    private static func stepDetail(_ step: TranscriptStep, indent: CGFloat) -> NSAttributedString {
        let block = BlockStyle(fill: Theme.codeBackground, radius: Radius.m, outdent: 0)
        func inside(_ attributes: [NSAttributedString.Key: Any]) -> [NSAttributedString.Key: Any] {
            var attributes = ReaderMarkdown.paragraph(attributes) {
                $0.firstLineHeadIndent = indent + Metric.codeBlockPad
                $0.headIndent = indent + Metric.codeBlockPad
                $0.tailIndent = -Metric.codeBlockPad
            }
            attributes[.block] = block
            return attributes
        }
        let label = inside(Theme.attributes(TextStyle.caption, color: Theme.muted))
        let code = inside(Theme.attributes(TextStyle.mono, color: Theme.text, font: Theme.codeFont(TextStyle.mono)))
        let out = NSMutableAttributedString()
        if !step.input.isEmpty {
            out.append(NSAttributedString(string: "Input\n", attributes: label))
            out.append(NSAttributedString(string: untabbed(step.input) + "\n", attributes: code))
        }
        // A little room between what went in and what came out.
        var outputLabel = label
        if !step.input.isEmpty { outputLabel = ReaderMarkdown.paragraph(label) { $0.paragraphSpacingBefore = Space.s } }
        out.append(NSAttributedString(string: (step.failed ? "Output · failed" : "Output") + "\n", attributes: outputLabel))
        let output = step.output.map { untabbed(StepDetail.lines($0.trimmingCharacters(in: .whitespacesAndNewlines), prefix: "", limit: 30)) }
        out.append(NSAttributedString(string: (output.map { $0.isEmpty ? "(no output)" : $0 } ?? (step.finished ? "(no output)" : "Running…")) + "\n", attributes: code))
        restyleFirst(out) { $0.paragraphSpacingBefore = Metric.blockPadV + Space.xs }
        restyleLast(out) { $0.paragraphSpacing = Metric.blockPadV + Space.xs }
        return out
    }

    private static func note(_ kind: NoteKind, _ text: String) -> NSMutableAttributedString {
        let attributes = Theme.attributes(TextStyle.callout, color: Theme.muted)
        let symbol: String = switch kind {
        case .houseRules: "doc.text"
        case .readOnly: "lock"
        case .declined: "hand.raised.slash"
        case .answered: "checkmark.circle"
        case .stopped: "stop.circle"
        case .context: "arrow.triangle.2.circlepath"
        case .retry: "clock.arrow.circlepath"
        case .info: "info.circle"
        }
        let out = NSMutableAttributedString()
        out.append(glyph(symbol, color: Theme.muted, attributes: attributes, label: ""))
        out.append(NSAttributedString(string: " " + text.trimmingCharacters(in: .whitespacesAndNewlines) + "\n", attributes: attributes))
        return out
    }

    private static func output(_ text: String) -> NSMutableAttributedString {
        let attributes = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.mono, color: Theme.muted, font: Theme.codeFont(TextStyle.mono))) { $0.lineBreakMode = .byCharWrapping }
        return NSMutableAttributedString(string: text.trimmingCharacters(in: .newlines) + "\n", attributes: attributes)
    }

    private static func error(_ text: String) -> NSMutableAttributedString {
        let attributes = Theme.attributes(ChatStyle.readingSpec, color: Theme.removed, font: ChatStyle.readingFont)
        let out = NSMutableAttributedString()
        out.append(glyph("exclamationmark.triangle", color: Theme.removed, attributes: attributes, label: "Error"))
        out.append(NSAttributedString(string: " " + text.trimmingCharacters(in: .whitespacesAndNewlines) + "\n", attributes: attributes))
        return out
    }

    private static func turnEnd(_ footer: TurnFooter) -> NSMutableAttributedString {
        let attributes = Theme.attributes(TextStyle.caption, color: Theme.faint, tabular: true)
        let time = DateFormatter.localizedString(from: footer.ended, dateStyle: .none, timeStyle: .short)
        return NSMutableAttributedString(string: TranscriptText.footer(time: time, footer) + "\n", attributes: attributes)
    }

    /// A conversation saved as rich text by an earlier build, with the theme's own colours put back.
    private static func legacy(_ rtf: Data) -> NSMutableAttributedString {
        guard let text = NSAttributedString(rtf: rtf, documentAttributes: nil) else { return NSMutableAttributedString() }
        let restored = NSMutableAttributedString(attributedString: text)
        let whole = NSRange(location: 0, length: restored.length)
        for attribute in [NSAttributedString.Key.foregroundColor, .backgroundColor] {
            restored.enumerateAttribute(attribute, in: whole) { value, range, _ in
                if let color = value as? NSColor { restored.addAttribute(attribute, value: Theme.rethemed(color, fill: attribute == .backgroundColor), range: range) }
            }
        }
        return restored
    }

    // MARK: Helpers

    /// Tabs in tool output line up with tab stops made for prose; four spaces keep the columns.
    private static func untabbed(_ text: String) -> String {
        text.replacingOccurrences(of: "\t", with: "    ")
    }

    /// An SF Symbol at the inline-mark size, tinted, sitting on the middle of the text beside it.
    static func glyph(_ name: String, color: NSColor, attributes: [NSAttributedString.Key: Any], label: String) -> NSAttributedString {
        guard let symbol = NSImage(systemSymbolName: name, accessibilityDescription: label)?
            .withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .regular))
        else { return NSAttributedString(string: "", attributes: attributes) }
        let size = symbol.size
        // Symbols in attachments draw as they are: tint a copy, drawn when shown so it follows the appearance.
        let tinted = NSImage(size: size, flipped: false) { frame in
            symbol.draw(in: frame)
            color.set()
            frame.fill(using: .sourceAtop)
            return true
        }
        tinted.accessibilityDescription = label
        let attachment = NSTextAttachment()
        attachment.image = tinted
        let font = attributes[.font] as? NSFont
        let middle = font.map { ($0.capHeight - size.height) / 2 } ?? 0
        attachment.bounds = NSRect(x: 0, y: middle, width: size.width, height: size.height)
        let out = NSMutableAttributedString(attachment: attachment)
        out.addAttributes(attributes, range: NSRange(location: 0, length: out.length))
        return out
    }

    /// Sets the gap above the entry; a block's own room for its fill stays on top of it.
    private static func space(_ text: NSMutableAttributedString, before gap: CGFloat) {
        guard text.length > 0 else { return }
        let first = text.mutableString.paragraphRange(for: NSRange(location: 0, length: 0))
        let startsInBlock = text.attribute(.block, at: 0, effectiveRange: nil) != nil
        restyle(text, range: first) { style in
            style.paragraphSpacingBefore = gap + (startsInBlock && gap > 0 ? style.paragraphSpacingBefore : 0)
        }
        // The last paragraph keeps only the room a fill needs; the next entry sets the gap.
        let endsInBlock = text.attribute(.block, at: text.length - 1, effectiveRange: nil) != nil
        restyleLast(text) { style in
            if style.textBlocks.isEmpty { style.paragraphSpacing = endsInBlock ? Metric.blockPadV : 0 }
        }
    }

    /// The rendered markdown without its last newline (the entry adds its own).
    private static func trimmed(_ text: NSAttributedString) -> NSMutableAttributedString {
        let out = NSMutableAttributedString(attributedString: text)
        while out.length > 0, out.mutableString.hasSuffix("\n") { out.deleteCharacters(in: NSRange(location: out.length - 1, length: 1)) }
        if out.length > 0 {
            var attributes = out.attributes(at: out.length - 1, effectiveRange: nil)
            for key in [NSAttributedString.Key.link, .attachment, .backgroundColor, .transcriptCopy, .toolTip] { attributes[key] = nil }
            out.append(NSAttributedString(string: "\n", attributes: attributes))
        }
        return out
    }

    private static func restyleFirst(_ text: NSMutableAttributedString, _ edit: @escaping (NSMutableParagraphStyle) -> Void) {
        guard text.length > 0 else { return }
        restyle(text, range: text.mutableString.paragraphRange(for: NSRange(location: 0, length: 0)), edit)
    }

    private static func restyleLast(_ text: NSMutableAttributedString, _ edit: @escaping (NSMutableParagraphStyle) -> Void) {
        guard text.length > 0 else { return }
        restyle(text, range: text.mutableString.paragraphRange(for: NSRange(location: text.length - 1, length: 0)), edit)
    }

    private static func restyle(_ text: NSMutableAttributedString, range: NSRange, _ edit: @escaping (NSMutableParagraphStyle) -> Void) {
        text.enumerateAttribute(.paragraphStyle, in: range) { value, run, _ in
            let style = (value as? NSParagraphStyle)?.mutableCopy() as? NSMutableParagraphStyle ?? NSMutableParagraphStyle()
            edit(style)
            text.addAttribute(.paragraphStyle, value: style, range: run)
        }
    }
}
