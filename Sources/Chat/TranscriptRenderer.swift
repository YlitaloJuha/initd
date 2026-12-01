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
        /// For a review block: whether "Undo turn" can be used now.
        var undo: TurnUndo.Availability?
        /// For the question or plan waiting now: its row is live (options to click, lines kept for the fields and
        /// buttons), with the answers picked so far. `keyed` when the number keys speak to it.
        var live = false
        var draft: QuestionDraft?
        var keyed = false
    }

    static func render(_ entry: TranscriptEntry, index: Int, previous: TranscriptEntry.Kind?, context: Context) -> NSAttributedString {
        let out: NSMutableAttributedString
        switch entry {
        case .prompt(let text, _): out = prompt(text)
        case .reply(let markdown): out = reply(markdown, settled: context.settled, root: context.root)
        case .steps(let group): out = steps(group, index: index, context: context)
        case .note(let kind, let text): out = note(kind, text)
        case .output(let text): out = output(text, root: context.root)
        case .command(let text): out = reply(text, settled: nil, root: context.root)
        case .error(let text): out = error(text)
        case .turnEnd(let footer): out = turnEnd(footer)
        case .review(let record): out = review(record, index: index, undo: context.undo, root: context.root)
        case .legacy(let rtf): out = legacy(rtf)
        case .images: out = NSMutableAttributedString() // drawn by its own row (TranscriptImagesCell), not as text
        case .ask(let ask): out = self.ask(ask, index: index, expanded: context.expanded.contains(index))
        case .query(let query): out = self.query(query, index: index, context: context)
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
        case .steps, .note, .output, .error, .turnEnd, .images, .ask: Space.m
        case .query: Space.l
        case .review: previous == .turnEnd ? Space.s : Space.m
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

    /// Images in a reply show as links to the file: the picture itself is in the turn's images card, once.
    private static func reply(_ markdown: String, settled: Int?, root: URL?) -> NSMutableAttributedString {
        guard let settled else { return trimmed(ChatStyle.render(ProducedImages.imagesAsLinks(markdown), root: root)) }
        // Streaming: finished paragraphs rendered, the one still arriving plain.
        let source = markdown as NSString
        let cut = min(settled, source.length)
        let out = NSMutableAttributedString()
        if cut > 0 { out.append(trimmed(ChatStyle.render(ProducedImages.imagesAsLinks(source.substring(to: cut)), root: root))) }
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
        out.append(NSAttributedString(string: TranscriptText.foldedLine(group), attributes: line))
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
            // What it returned, in a word: the first line of its output, quieter than the title.
            // Paths inside the repo read from the repo's root ("The file src/cart.ts has been updated").
            // Stripped before the line is cut short, so the prefix is still whole.
            var shortened = step
            if let root = context.root {
                // Longest first: "/tmp/x/" also matches inside "/private/tmp/x/".
                let prefixes = Set([root.path, root.resolvingSymlinksInPath().path, (root.path as NSString).standardizingPath]).sorted { $0.count > $1.count }
                for prefix in prefixes {
                    shortened.output = shortened.output?.replacingOccurrences(of: prefix + "/", with: "")
                }
            }
            let said = StepDetail.outputLine(shortened)
            if !said.isEmpty, !context.openSteps.contains("\(index)/\(position)") {
                var quiet = row
                quiet[.foregroundColor] = step.failed ? Theme.removed : Theme.faint
                out.append(NSAttributedString(string: "  " + said, attributes: quiet))
            }
            out.append(NSAttributedString(string: "\n", attributes: row))
            if context.openSteps.contains("\(index)/\(position)") { out.append(stepDetail(step, indent: indent, root: context.root)) }
        }
        return out
    }

    /// What one step was given and what it returned, in a code block under its line. Places in files the repo has
    /// (`src/cart.ts:12:5`, a traceback's frames) are links to them.
    private static func stepDetail(_ step: TranscriptStep, indent: CGFloat, root: URL?) -> NSAttributedString {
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
        func linked(_ string: String) -> NSAttributedString {
            let text = NSMutableAttributedString(string: string, attributes: code)
            if let root { OutputLinks.link(text, bases: [root.path]) }
            return text
        }
        if !step.input.isEmpty {
            out.append(NSAttributedString(string: "Input\n", attributes: label))
            out.append(linked(untabbed(step.input) + "\n"))
        }
        // A little room between what went in and what came out.
        var outputLabel = label
        if !step.input.isEmpty { outputLabel = ReaderMarkdown.paragraph(label) { $0.paragraphSpacingBefore = Space.s } }
        out.append(NSAttributedString(string: (step.failed ? "Output · failed" : "Output") + "\n", attributes: outputLabel))
        let output = step.output.map { untabbed(StepDetail.lines($0.trimmingCharacters(in: .whitespacesAndNewlines), prefix: "", limit: 30)) }
        out.append(linked((output.map { $0.isEmpty ? "(no output)" : $0 } ?? (step.finished ? "(no output)" : "Running…")) + "\n"))
        restyleFirst(out) { $0.paragraphSpacingBefore = Metric.blockPadV + Space.xs }
        restyleLast(out) { $0.paragraphSpacing = Metric.blockPadV + Space.xs }
        return out
    }

    // MARK: Permission requests

    /// A tool request where it happened. Waiting, it says what Claude wants in plain words with the risk tier, Claude's
    /// reason, the preview (the diff, the command, the address), what "Always allow" covers, and keeps a line for the
    /// buttons, which the row's cell puts there as views. Answered, it is one line saying the answer, which opens back
    /// to the preview.
    private static func ask(_ ask: PermissionAsk, index: Int, expanded: Bool) -> NSMutableAttributedString {
        let out = NSMutableAttributedString()
        let quiet = Theme.attributes(TextStyle.callout, color: Theme.muted)
        guard !ask.isAnswered else {
            var line = ReaderMarkdown.paragraph(quiet) { $0.lineBreakMode = .byTruncatingTail }
            let mark: (String, NSColor, String) = switch ask.answer {
            case .allowed, .allowedAlways, nil: ("checkmark.circle", Theme.added, "Allowed")
            case .denied: ("hand.raised.slash", Theme.muted, "Denied")
            case .unanswered: ("minus.circle", Theme.faint, "Not answered")
            }
            out.append(glyph(mark.0, color: mark.1, attributes: line, label: mark.2))
            out.append(NSAttributedString(string: " ", attributes: line))
            var link = line
            link[.link] = TranscriptLink.ask(index).url
            link[.cursor] = NSCursor.pointingHand
            out.append(NSAttributedString(string: ask.foldedLine, attributes: link))
            out.append(NSAttributedString(string: " ", attributes: line))
            out.append(glyph(expanded ? "chevron.down" : "chevron.right", color: Theme.faint, attributes: line, label: expanded ? "Hide the request" : "Show the request"))
            out.append(NSAttributedString(string: "\n", attributes: line))
            guard expanded else { return out }
            if let reason = ask.reason {
                line = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.caption, color: Theme.muted)) { $0.paragraphSpacingBefore = Space.xs }
                out.append(NSAttributedString(string: reason + "\n", attributes: line))
            }
            out.append(preview(ask.preview))
            return out
        }

        // What Claude wants: the hand in the accent (this is what needs you), then the risk tier, quiet unless it is
        // one that cannot simply be undone.
        let title = Theme.attributes(TextStyle.body.weight(.semibold), color: Theme.strong)
        out.append(glyph("hand.raised.fill", color: Theme.accent, attributes: title, label: "Needs you"))
        out.append(NSAttributedString(string: " " + ask.title, attributes: title))
        var tier = title
        tier[.font] = Theme.font(TextStyle.caption)
        tier[.foregroundColor] = ask.risky ? Theme.removed : Theme.faint
        out.append(NSAttributedString(string: "   " + ask.risk + "\n", attributes: tier))
        // The tool's real name, then Claude's reason in its own words.
        let detail = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.caption, color: Theme.muted)) { $0.paragraphSpacingBefore = Space.xs }
        out.append(NSAttributedString(string: ask.tool + (ask.reason.map { " · " + $0 } ?? "") + "\n", attributes: detail))
        out.append(preview(ask.preview))
        if let always = ask.alwaysLine {
            let line = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.caption, color: Theme.muted)) { $0.paragraphSpacingBefore = Space.xs }
            out.append(NSAttributedString(string: always + "\n", attributes: line))
        }
        // The buttons' line: one character no one sees, as tall as a button.
        var buttons = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.body, color: Theme.text)) {
            $0.minimumLineHeight = Metric.button
            $0.maximumLineHeight = Metric.button
            $0.paragraphSpacingBefore = Space.m
        }
        buttons[.transcriptButtons] = ask.requestID
        out.append(NSAttributedString(string: "\u{200B}\n", attributes: buttons))
        return out
    }

    // MARK: Questions and plans

    /// The key of the line kept for a question's "Other" field, and for the row's buttons.
    static func otherKey(_ question: Int) -> String { "other/\(question)" }
    static let actionsKey = "actions"

    /// Claude's question or plan where it was asked. Waiting, it shows the questions with their options (each a link
    /// that picks it, numbered for the keys) and a line for each "Other" field, or the plan itself; then a line for the
    /// buttons, which the row's cell puts there as views. Answered, it is one line saying the answer, which opens back
    /// to the questions or the plan.
    private static func query(_ query: ClaudeQuery, index: Int, context: Context) -> NSMutableAttributedString {
        let out = NSMutableAttributedString()
        let expanded = context.expanded.contains(index)
        if query.isAnswered || !context.live {
            let line = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.callout, color: Theme.muted)) { $0.lineBreakMode = .byTruncatingTail }
            let mark: (String, NSColor, String) = switch query.outcome {
            case .answered, .ownWords, .approved: ("checkmark.circle", Theme.added, "Answered")
            case .keptPlanning: ("arrow.uturn.backward.circle", Theme.muted, "Kept planning")
            case .skipped: ("forward.circle", Theme.muted, "Skipped")
            case .unanswered, nil: ("minus.circle", Theme.faint, "Not answered")
            }
            out.append(glyph(mark.0, color: mark.1, attributes: line, label: mark.2))
            out.append(NSAttributedString(string: " ", attributes: line))
            var link = line
            link[.link] = TranscriptLink.ask(index).url
            link[.cursor] = NSCursor.pointingHand
            out.append(NSAttributedString(string: query.isAnswered ? query.foldedLine : query.title, attributes: link))
            out.append(NSAttributedString(string: " ", attributes: line))
            out.append(glyph(expanded ? "chevron.down" : "chevron.right", color: Theme.faint, attributes: line,
                             label: expanded ? "Hide" : (query.isPlan ? "Show the plan" : "Show the questions")))
            out.append(NSAttributedString(string: "\n", attributes: line))
            guard expanded else { return out }
            switch query.kind {
            case .plan(let markdown): out.append(plan(markdown, root: context.root))
            case .questions(let list):
                let picked = query.answers ?? []
                for (position, question) in list.enumerated() {
                    out.append(questionBody(question, position: position, index: index, chosen: { option in
                        picked.indices.contains(position) && Self.answer(picked[position], names: question.options[option].label)
                    }, live: false, numbered: false))
                }
            }
            return out
        }

        let title = Theme.attributes(TextStyle.body.weight(.semibold), color: Theme.strong)
        out.append(glyph(query.isPlan ? "list.bullet.clipboard.fill" : "questionmark.bubble.fill", color: Theme.accent, attributes: title, label: "Needs you"))
        out.append(NSAttributedString(string: " " + query.title + "\n", attributes: title))
        let quiet = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.caption, color: Theme.muted)) { $0.paragraphSpacingBefore = Space.s }
        switch query.kind {
        case .plan(let markdown):
            out.append(plan(markdown, root: context.root))
            let explanation = markdown == nil
                ? "Claude finished planning but sent no plan text."
                : "Start building lets Claude change files. To keep planning, write what should change in the message box."
            out.append(NSAttributedString(string: explanation + "\n", attributes: quiet))
        case .questions(let list):
            let draft = context.draft ?? QuestionDraft(list)
            for (position, question) in list.enumerated() {
                out.append(questionBody(question, position: position, index: index, chosen: { draft.isPicked($0, in: position) },
                                        live: true, numbered: context.keyed && draft.focused == position))
                out.append(keptLine(otherKey(position), height: Metric.button, before: Space.xxs))
            }
        }
        out.append(keptLine(actionsKey, height: Metric.button, before: Space.m))
        return out
    }

    /// True when a sent answer ("Tests, Lint" or one label) names this option.
    private static func answer(_ value: String, names label: String) -> Bool {
        value == label || value.components(separatedBy: ", ").contains(label) || value.contains(JSONValue.string(label).json)
    }

    /// A plan's markdown, as a reply is shown.
    private static func plan(_ markdown: String?, root: URL?) -> NSMutableAttributedString {
        guard let markdown else { return NSMutableAttributedString() }
        let out = trimmed(ChatStyle.render(markdown, root: root))
        restyleFirst(out) { $0.paragraphSpacingBefore = max($0.paragraphSpacingBefore, Space.s) }
        return out
    }

    /// One question: its header, its text, then its options, each a line with its mark (a radio, or a box for
    /// several answers) and its description below. Live, an option is a link that picks it, and the focused question
    /// numbers its options for the keys.
    private static func questionBody(_ question: UserQuestion, position: Int, index: Int, chosen: (Int) -> Bool,
                                     live: Bool, numbered: Bool) -> NSAttributedString {
        let out = NSMutableAttributedString()
        if !question.header.isEmpty {
            let header = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.label, color: Theme.muted)) { $0.paragraphSpacingBefore = Space.l }
            out.append(NSAttributedString(string: question.header.uppercased() + "\n", attributes: header))
        }
        let text = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.body.weight(.semibold), color: Theme.strong)) {
            $0.paragraphSpacingBefore = question.header.isEmpty ? Space.l : Space.xxs
        }
        out.append(NSAttributedString(string: question.question + "\n", attributes: text))
        if question.multiSelect {
            out.append(NSAttributedString(string: "Choose any that apply\n", attributes: Theme.attributes(TextStyle.caption, color: Theme.muted)))
        }
        let indent = IconSize.box + Space.m + Space.xs
        for (option, choice) in question.options.enumerated() {
            let on = chosen(option)
            let row = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.body.weight(.medium), color: on ? Theme.strong : Theme.text)) {
                $0.headIndent = indent
                $0.firstLineHeadIndent = Space.xs
                $0.paragraphSpacingBefore = option == 0 ? Space.s : Space.xs
            }
            let mark = question.multiSelect ? (on ? "checkmark.square.fill" : "square") : (on ? "largecircle.fill.circle" : "circle")
            out.append(glyph(mark, color: on ? Theme.strong : Theme.muted, attributes: row, label: on ? "Chosen" : "Not chosen"))
            var label = row
            if live {
                label[.link] = TranscriptLink.choose(index, position, option).url
                label[.cursor] = NSCursor.pointingHand
            }
            if numbered, option < 9 {
                var number = row
                number[.font] = Theme.font(TextStyle.caption, tabular: true)
                number[.foregroundColor] = Theme.faint
                out.append(NSAttributedString(string: "  \(option + 1)", attributes: number))
            }
            out.append(NSAttributedString(string: "  " + choice.label + "\n", attributes: label))
            // Claude sometimes repeats the label as the description; once is enough.
            if !choice.description.isEmpty, choice.description != choice.label {
                let detail = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.caption, color: Theme.muted)) {
                    $0.headIndent = indent
                    $0.firstLineHeadIndent = indent
                }
                out.append(NSAttributedString(string: choice.description + "\n", attributes: detail))
            }
        }
        return out
    }

    /// A line kept for views the row's cell lays over it: one character no one sees, `height` tall.
    private static func keptLine(_ key: String, height: CGFloat, before: CGFloat) -> NSAttributedString {
        var line = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.body, color: Theme.text)) {
            $0.minimumLineHeight = height
            $0.maximumLineHeight = height
            $0.paragraphSpacingBefore = before
        }
        line[.transcriptButtons] = key
        return NSAttributedString(string: "\u{200B}\n", attributes: line)
    }

    /// A request's preview in a code block: a diff with the file's line numbers, its changed lines in bands and its
    /// changed words marked as the reader's diff marks them; or the command, the address, the input.
    private static func preview(_ preview: AskPreview) -> NSMutableAttributedString {
        let out = NSMutableAttributedString()
        guard !preview.lines.isEmpty else { return out }
        let block = BlockStyle(fill: Theme.codeBackground, radius: Radius.m, outdent: 0)
        let font = Theme.codeFont(TextStyle.mono)
        let character = (" " as NSString).size(withAttributes: [.font: font]).width
        func inside(_ attributes: [NSAttributedString.Key: Any], hanging: Int = 0) -> [NSAttributedString.Key: Any] {
            var attributes = ReaderMarkdown.paragraph(attributes) {
                $0.firstLineHeadIndent = Metric.codeBlockPad
                $0.headIndent = Metric.codeBlockPad + CGFloat(hanging) * character
                $0.tailIndent = -Metric.codeBlockPad
                $0.lineBreakMode = .byCharWrapping
            }
            attributes[.block] = block
            return attributes
        }
        let code = Theme.attributes(TextStyle.mono, color: Theme.text, font: font)
        switch preview.kind {
        case .diff:
            let width = preview.lines.compactMap(\.number).max().map { String($0).count } ?? 0
            let words = markedWords(preview.lines)
            for (position, line) in preview.lines.enumerated() {
                let gutter = width > 0 ? width + 1 : 0
                var attributes = inside(code, hanging: gutter + 2)
                let colour: NSColor? = line.kind == .added ? Theme.added : line.kind == .removed ? Theme.removed : nil
                if let colour { attributes[.columnBand] = colour.withAlphaComponent(Self.band) }
                if line.kind == .gap {
                    var gap = attributes
                    gap[.foregroundColor] = Theme.faint
                    out.append(NSAttributedString(string: String(repeating: " ", count: gutter) + "⋯\n", attributes: gap))
                    continue
                }
                if gutter > 0 {
                    var numbers = attributes
                    numbers[.foregroundColor] = Theme.lineNumber
                    let number = line.number.map(String.init) ?? ""
                    out.append(NSAttributedString(string: String(repeating: " ", count: width - number.count) + number + " ", attributes: numbers))
                }
                var marker = attributes
                marker[.foregroundColor] = colour ?? Theme.lineNumber
                out.append(NSAttributedString(string: (line.kind == .added ? "+" : line.kind == .removed ? "−" : " ") + " ", attributes: marker))
                let start = out.length
                let text = untabbed(line.text)
                out.append(NSAttributedString(string: text + "\n", attributes: attributes))
                if let colour, text == line.text {
                    for range in words[position] ?? [] where NSMaxRange(range) <= (text as NSString).length {
                        out.addAttribute(.backgroundColor, value: colour.withAlphaComponent(Self.word), range: NSRange(location: start + range.location, length: range.length))
                    }
                }
            }
        case .command, .address, .text:
            for line in preview.lines {
                var attributes = inside(code)
                if line.kind == .note {
                    attributes[.font] = Theme.font(TextStyle.caption)
                    attributes[.foregroundColor] = Theme.muted
                }
                out.append(NSAttributedString(string: untabbed(line.text) + "\n", attributes: attributes))
            }
        }
        if preview.more > 0 {
            var more = inside(code)
            more[.foregroundColor] = Theme.faint
            out.append(NSAttributedString(string: "… \(preview.more) more lines\n", attributes: more))
        }
        restyleFirst(out) { $0.paragraphSpacingBefore = Metric.blockPadV + Space.s }
        restyleLast(out) { $0.paragraphSpacing = Metric.blockPadV }
        return out
    }

    /// The changed words of a preview's lines, paired as the reader's diff pairs them (`DiffModel.markWords`).
    private static func markedWords(_ lines: [AskLine]) -> [Int: [NSRange]] {
        let diffLines = lines.map { line -> DiffLine in
            let kind: DiffLine.Kind = line.kind == .added ? .added : line.kind == .removed ? .removed : .context
            return DiffLine(kind: kind, text: line.text)
        }
        let marked = DiffModel.markWords(DiffHunk(oldStart: 0, oldCount: 0, newStart: 0, newCount: 0, context: "", header: "", lines: diffLines))
        var words: [Int: [NSRange]] = [:]
        for (position, line) in marked.lines.enumerated() where !line.words.isEmpty { words[position] = line.words }
        return words
    }

    /// Changed lines and words, as in the reader's diff: 13 % and 30 % of the added or removed colour.
    private static let band: CGFloat = 0.13
    private static let word: CGFloat = 0.30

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

    private static func output(_ text: String, root: URL?) -> NSMutableAttributedString {
        let attributes = ReaderMarkdown.paragraph(Theme.attributes(TextStyle.mono, color: Theme.muted, font: Theme.codeFont(TextStyle.mono))) { $0.lineBreakMode = .byCharWrapping }
        let out = NSMutableAttributedString(string: text.trimmingCharacters(in: .newlines) + "\n", attributes: attributes)
        if let root { OutputLinks.link(out, bases: [root.path]) }
        return out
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
        // The time, the turn's length and its cost carry a popover: tokens in and out, model calls, the model.
        var tipped = attributes
        tipped[.tip] = TipBox(footer.tip)
        let out = NSMutableAttributedString(string: TranscriptText.footer(time: time, footer), attributes: tipped)
        out.append(NSAttributedString(string: " · ", attributes: attributes))
        // The raw transcript, every step with its input and output, is one click away rather than in the way.
        var link = attributes
        link[.link] = TranscriptLink.full.url
        link[.cursor] = NSCursor.pointingHand
        link[.foregroundColor] = Theme.muted
        out.append(NSAttributedString(string: "Full transcript", attributes: link))
        out.append(NSAttributedString(string: "\n", attributes: attributes))
        return out
    }

    /// What the turn produced, as a card under its footer:
    ///   3 files changed  +42 −7 · 1 commit
    ///   M auth/session.go            +6 −2      (each opens its diff)
    ///   ✗ go test ./auth             FAIL demo/auth 31.2s
    ///   ⚑ Test file edited   ⚑ No tests ran
    ///   Review changes   Undo turn
    /// Numbers in the code font; flags in the modified colour with their reason as a tooltip; never the accent.
    private static func review(_ record: TurnRecord, index: Int, undo: TurnUndo.Availability?, root: URL?) -> NSMutableAttributedString {
        let card = BlockStyle(fill: Theme.codeBackground, radius: Radius.l, outdent: Metric.blockPadH)
        func inCard(_ attributes: [NSAttributedString.Key: Any]) -> [NSAttributedString.Key: Any] {
            var attributes = attributes
            attributes[.block] = card
            return attributes
        }
        let base = inCard(Theme.attributes(TextStyle.callout, color: Theme.muted))
        let strong = inCard(Theme.attributes(TextStyle.callout.weight(.semibold), color: Theme.strong))
        let number = inCard(Theme.attributes(TextStyle.callout, color: Theme.muted, font: Theme.codeFont(TextStyle.callout)))
        let mono = inCard(Theme.attributes(TextStyle.mono, color: Theme.text, font: Theme.codeFont(TextStyle.mono)))
        func numeric(_ text: String, _ color: NSColor, _ attributes: [NSAttributedString.Key: Any] = number) -> NSAttributedString {
            var attributes = attributes
            attributes[.foregroundColor] = color
            return NSAttributedString(string: text, attributes: attributes)
        }
        let out = NSMutableAttributedString()
        let count = record.files.count + record.moreFiles
        out.append(NSAttributedString(string: count > 0 ? TurnText.files(count) + " changed" : "This turn", attributes: strong))
        var parts: [NSAttributedString] = []
        if count > 0 {
            let files = NSMutableAttributedString()
            files.append(numeric("+\(record.added)", Theme.added))
            files.append(NSAttributedString(string: " ", attributes: base))
            files.append(numeric("−\(record.removed)", Theme.removed))
            files.addAttribute(.tip, value: TipBox(TipText.lineCounts(added: record.added, removed: record.removed, files: count)), range: NSRange(location: 0, length: files.length))
            parts.append(files)
        }
        if !record.commits.isEmpty {
            var tipped = base
            tipped[.tip] = TipBox(TipDetail(TipText.count(record.commits.count, "commit") + " in this turn", lines: TipText.bullets(record.commits.map { $0.split(separator: "\t", maxSplits: 1).last.map(String.init) ?? $0 }, total: record.commits.count)))
            parts.append(NSAttributedString(string: record.commits.count == 1 ? "1 commit" : "\(record.commits.count) commits", attributes: tipped))
        }
        for (position, part) in parts.enumerated() {
            out.append(NSAttributedString(string: position == 0 ? "  " : " · ", attributes: base))
            out.append(part)
        }
        out.append(NSAttributedString(string: "\n", attributes: base))

        // The files, each a link to its diff, its counts beside it (no tab stops: the pane may be narrow).
        let fileRow = ReaderMarkdown.paragraph(mono) {
            $0.paragraphSpacingBefore = 0
            $0.lineBreakMode = .byTruncatingMiddle
        }
        let shownFiles = record.files.prefix(8)
        for (position, file) in shownFiles.enumerated() {
            let color: NSColor = file.change == .added ? Theme.added : file.change == .deleted ? Theme.removed : Theme.modified
            let letter = NSMutableAttributedString(attributedString: numeric(file.letter, color, fileRow))
            letter.addAttribute(.tip, value: TipBox(TipText.fileStatus(file.letter, added: file.added, removed: file.removed)), range: NSRange(location: 0, length: letter.length))
            out.append(letter)
            out.append(NSAttributedString(string: " ", attributes: fileRow))
            var link = fileRow
            link[.link] = TranscriptLink.diff(index, position).url
            link[.cursor] = NSCursor.pointingHand
            out.append(NSAttributedString(string: file.path, attributes: link))
            if let added = file.added, let removed = file.removed {
                out.append(NSAttributedString(string: "  ", attributes: fileRow))
                let counts = NSMutableAttributedString(attributedString: numeric("+\(added)", Theme.added, fileRow))
                counts.append(NSAttributedString(string: " ", attributes: fileRow))
                counts.append(numeric("−\(removed)", Theme.removed, fileRow))
                counts.addAttribute(.tip, value: TipBox(TipText.lineCounts(added: added, removed: removed)), range: NSRange(location: 0, length: counts.length))
                out.append(counts)
            }
            if !file.byTool { out.append(numeric("  by a command", Theme.faint, fileRow)) }
            out.append(NSAttributedString(string: "\n", attributes: fileRow))
        }
        let more = record.files.count - shownFiles.count + record.moreFiles
        if more > 0 { out.append(numeric("… \(more) more\n", Theme.faint, fileRow)) }

        // Tests and failed commands: what ran, how it ended, and under it the last thing it said.
        let ran = record.testCommands.suffix(2) + record.commands.filter { $0.failed && !$0.isTest }.suffix(2)
        for (position, command) in ran.enumerated() {
            let row = ReaderMarkdown.paragraph(mono) {
                $0.paragraphSpacingBefore = position == 0 ? Space.xs : 0
                $0.lineBreakMode = .byTruncatingTail
            }
            let start = out.length
            out.append(numeric(command.failed ? "✗ " : "✓ ", command.failed ? Theme.removed : Theme.added, row))
            out.append(NSAttributedString(string: command.isTest ? TurnText.shortTest(command.command) : command.command, attributes: row))
            out.append(NSAttributedString(string: "\n", attributes: row))
            let last = command.excerpt.flatMap { $0.split(whereSeparator: \.isNewline).last.map(String.init) }?.trimmingCharacters(in: .whitespaces)
            if let last, !last.isEmpty {
                let said = ReaderMarkdown.paragraph(row) {
                    $0.paragraphSpacingBefore = 0
                    $0.firstLineHeadIndent = Space.xl
                    $0.headIndent = Space.xl
                }
                out.append(numeric(last + "\n", Theme.faint, said))
            }
            if let excerpt = command.excerpt, !excerpt.isEmpty {
                let tail = excerpt.split(whereSeparator: \.isNewline).suffix(8).map { String($0.prefix(120)) }
                out.addAttribute(.tip, value: TipBox(TipDetail(command.failed ? "Failed: " + command.command : "Passed: " + command.command, lines: tail)),
                                 range: NSRange(location: start, length: out.length - start))
            }
        }

        // Flags, one line, each with its reason on hover.
        let flags = record.flags.filter { $0.kind != .testsFailed } // the ✗ above already says it
        if !flags.isEmpty {
            let row = ReaderMarkdown.paragraph(base) { $0.paragraphSpacingBefore = Space.xs }
            for (position, flag) in flags.enumerated() {
                if position > 0 { out.append(NSAttributedString(string: "   ", attributes: row)) }
                let start = out.length
                out.append(glyph("flag.fill", color: Theme.modified, attributes: row, label: "Flag"))
                out.append(NSAttributedString(string: " " + flag.title, attributes: row))
                out.addAttribute(.tip, value: TipBox(TipDetail(flag.title, lines: [flag.why])), range: NSRange(location: start, length: out.length - start))
            }
            out.append(NSAttributedString(string: "\n", attributes: row))
        }

        // The two actions, as links in the text colour (the system link colour is the accent).
        var actions = inCard(ReaderMarkdown.paragraph(Theme.attributes(TextStyle.callout, color: Theme.text)) { $0.paragraphSpacingBefore = Space.xs })
        actions[.cursor] = NSCursor.pointingHand
        var reviewLink = actions
        reviewLink[.link] = TranscriptLink.review(index).url
        out.append(NSAttributedString(string: "Review changes", attributes: reviewLink))
        out.append(NSAttributedString(string: "    ", attributes: actions))
        if let undone = record.undone {
            var done = actions
            done[.foregroundColor] = Theme.muted
            done[.cursor] = nil
            let restored = undone.restored.isEmpty ? "nothing to restore" : "restored " + TurnText.files(undone.restored.count)
            out.append(NSAttributedString(string: "Undone · \(restored)", attributes: done))
        } else if let undo, record.files.contains(where: \.byTool) || undo == .available {
            var link = actions
            if undo == .available {
                link[.link] = TranscriptLink.undo(index).url
            } else {
                link[.foregroundColor] = Theme.faint
                link[.cursor] = nil
            }
            link[.tip] = TipBox(TipDetail(text: TurnUndo.help(undo)))
            out.append(NSAttributedString(string: "Undo turn", attributes: link))
        }
        out.append(NSAttributedString(string: "\n", attributes: actions))
        // The card's fill grows into this room above its first line (the room below is set in `space`).
        restyleFirst(out) { $0.paragraphSpacingBefore = Metric.blockPadV }
        return out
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
            for key in [NSAttributedString.Key.link, .attachment, .backgroundColor, .transcriptCopy, .toolTip, .tip] { attributes[key] = nil }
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
