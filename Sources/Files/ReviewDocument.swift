import AppKit

extension NSAttributedString.Key {
    /// A `ReviewLine` on every diff line of the review, so a selection can be turned into a comment on file:lines.
    static let reviewLine = NSAttributedString.Key("initd.reviewLine")
}

/// One diff line in the review: which file and line it is, and its text.
final class ReviewLine: NSObject {
    let path: String
    /// The line in the file as it is now; the old file's line for a removed line.
    let number: Int
    let text: String
    /// A removed line, numbered as in the old file.
    let oldSide: Bool

    init(path: String, number: Int, text: String, oldSide: Bool) {
        self.path = path
        self.number = number
        self.text = text
        self.oldSide = oldSide
    }
}

/// What the review document was built from: its scope, the turn, the parsed files and the patch behind each
/// "Revert hunk" link (by number).
struct ReviewModel {
    var scope: ReviewScope
    var record: TurnRecord?
    var base: String?
    var files: [DiffFile] = []
    var patches: [String] = []

    /// "3 files · +42 −7" for the breadcrumb.
    var summary: String? {
        guard !files.isEmpty else { return nil }
        let added = files.reduce(0) { $0 + $1.added }, removed = files.reduce(0) { $0 + $1.removed }
        return "\(TurnText.files(files.count)) · +\(added) −\(removed)"
    }
}

/// The review: one scrollable document of every changed file in a scope, with old and new line numbers, changed
/// words, "Revert hunk" on each hunk and the user's comments under their lines. For "This turn" it starts with the
/// turn's evidence: the commands Claude ran and the flags. Built off the main thread.
enum ReviewDocument {
    static let scheme = "initd-review"

    /// Links inside the document.
    enum Link: Equatable {
        case revert(Int)
        case open(String)
        case removeComment(Int)

        var url: URL {
            switch self {
            case .revert(let index): URL(string: "\(ReviewDocument.scheme)://revert/\(index)")!
            case .open(let path): URL(string: "\(ReviewDocument.scheme)://open/")!.appendingPathComponent(path)
            case .removeComment(let index): URL(string: "\(ReviewDocument.scheme)://uncomment/\(index)")!
            }
        }

        init?(_ url: URL) {
            guard url.scheme == ReviewDocument.scheme else { return nil }
            let parts = url.pathComponents.filter { $0 != "/" }
            switch url.host {
            case "revert": guard let n = parts.first.flatMap(Int.init) else { return nil }; self = .revert(n)
            case "uncomment": guard let n = parts.first.flatMap(Int.init) else { return nil }; self = .removeComment(n)
            case "open": self = .open(parts.joined(separator: "/"))
            default: return nil
            }
        }
    }

    /// A long diff stops here; the rest is counted.
    static let maxLines = 20_000
    static let maxLinesPerFile = 1_500

    @MainActor
    static func load(record: TurnRecord?, scope: ReviewScope, base: String?, root: URL, comments: [ReviewComment]) async -> (NSAttributedString, ReviewModel) {
        let style = Style()
        let input = Unchecked((style, comments))
        let built = await Task.detached(priority: .userInitiated) { () -> Unchecked<(NSAttributedString, ReviewModel)> in
            let (style, comments) = input.value
            let result = TurnGit.diff(scope, record: record, base: base, root: root)
            var model = ReviewModel(scope: scope, record: record, base: base)
            model.files = DiffModel.parse(result.output)
            let text = render(&model, error: result.output.isEmpty && !result.ok ? result.error : nil, comments: comments, style: style)
            return Unchecked((text, model))
        }.value
        return built.value
    }

    // MARK: Rendering

    /// Attributes made on the main thread, used to build the document off it.
    struct Style {
        let code: [NSAttributedString.Key: Any]
        let heading: [NSAttributedString.Key: Any]
        let body: [NSAttributedString.Key: Any]
        let muted: [NSAttributedString.Key: Any]
        let mono: [NSAttributedString.Key: Any]
        /// The width of one character of the code font.
        let columnWidth: CGFloat

        @MainActor init() {
            code = ReaderDocument.codeAttributes
            columnWidth = (" " as NSString).size(withAttributes: [.font: code[.font] ?? Theme.codeFont()]).width
            heading = Theme.attributes(TextStyle.title3, color: Theme.strong)
            body = Theme.attributes(TextStyle.body, color: Theme.text)
            muted = Theme.attributes(TextStyle.callout, color: Theme.muted)
            mono = Theme.attributes(TextStyle.code, color: Theme.muted, font: Theme.codeFont(TextStyle.callout))
        }
    }

    private static func render(_ model: inout ReviewModel, error: String?, comments: [ReviewComment], style: Style) -> NSAttributedString {
        let out = NSMutableAttributedString()
        func line(_ text: String, _ attributes: [NSAttributedString.Key: Any]) {
            out.append(NSAttributedString(string: text + "\n", attributes: attributes))
        }
        func spaced(_ attributes: [NSAttributedString.Key: Any], before: CGFloat = 0, after: CGFloat = 0) -> [NSAttributedString.Key: Any] {
            ReaderMarkdown.paragraph(attributes) {
                $0.paragraphSpacingBefore = before
                $0.paragraphSpacing = after
            }
        }

        // The head: what is compared, and for a turn its evidence.
        line(headTitle(model), spaced(style.heading, after: Space.xs))
        if let subtitle = headSubtitle(model) { line(subtitle, spaced(style.muted, after: Space.s)) }
        if model.scope == .turn, let record = model.record { evidence(record, into: out, style: style) }

        if let error {
            line(error, spaced(style.muted, before: Space.l))
            return out
        }
        if model.files.isEmpty {
            line(emptyText(model), spaced(style.muted, before: Space.l))
            return out
        }

        var shown = 0
        for file in model.files {
            fileHeader(file, model: model, into: out, style: style)
            if file.binary {
                line("Binary file changed. Not shown.", spaced(style.muted, before: Space.xs, after: Space.s))
                continue
            }
            if file.hunks.isEmpty {
                line(file.status == .renamed ? "Renamed, no other change." : "No line changes (mode only).", spaced(style.muted, before: Space.xs, after: Space.s))
                continue
            }
            let width = String(file.hunks.flatMap(\.lines).compactMap { max($0.oldNumber ?? 0, $0.newNumber ?? 0) }.max() ?? 1).count
            var linesInFile = 0
            for hunk in file.hunks {
                if shown >= maxLines || linesInFile >= maxLinesPerFile { break }
                model.patches.append(file.patch(for: hunk))
                hunkHeader(hunk, revert: model.patches.count - 1, into: out, style: style)
                for diffLine in hunk.lines {
                    if shown >= maxLines || linesInFile >= maxLinesPerFile { break }
                    renderLine(diffLine, path: file.path, width: width, into: out, style: style)
                    shown += 1
                    linesInFile += 1
                    let number = diffLine.newNumber ?? diffLine.oldNumber
                    let oldSide = diffLine.newNumber == nil
                    for (index, comment) in comments.enumerated() where comment.path == file.path && comment.lines.upperBound == number && comment.oldSide == oldSide {
                        commentBlock(comment, index: index, into: out, style: style)
                    }
                }
            }
            let total = file.hunks.reduce(0) { $0 + $1.lines.count }
            if linesInFile < total {
                line("… \(total - linesInFile) more lines in this file. Open it to read the rest.", spaced(style.muted, before: Space.xs))
            }
            if shown >= maxLines {
                line("This review stops at \(maxLines.formatted()) lines. Open the files to read the rest.", spaced(style.muted, before: Space.l))
                break
            }
        }
        if let more = model.record?.moreFiles, more > 0, model.scope == .turn {
            line("And \(more) more files.", spaced(style.muted, before: Space.l))
        }
        return out
    }

    private static func headTitle(_ model: ReviewModel) -> String {
        switch model.scope {
        case .turn: "This turn"
        case .uncommitted: "Uncommitted changes"
        case .branch: model.base.map { "This branch against \($0)" } ?? "This branch"
        }
    }

    private static func headSubtitle(_ model: ReviewModel) -> String? {
        var parts: [String] = []
        if let summary = model.summary { parts.append(summary) }
        if model.scope == .turn, let record = model.record {
            let time = DateFormatter.localizedString(from: record.ended, dateStyle: .none, timeStyle: .short)
            parts.append("ended \(time)")
            if let ms = record.durationMs { parts.append(TranscriptText.duration(ms: ms)) }
            if !record.commits.isEmpty { parts.append(record.commits.count == 1 ? "1 commit" : "\(record.commits.count) commits") }
        }
        if model.scope == .uncommitted { parts.append("against the last commit") }
        if model.scope == .branch { parts.append("committed and uncommitted") }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private static func emptyText(_ model: ReviewModel) -> String {
        switch model.scope {
        case .turn: model.record?.startTree == nil ? "This turn has no snapshot to compare with, so its diff can't be shown. Try Uncommitted." : "No changes in this turn."
        case .uncommitted: "No uncommitted changes."
        case .branch: "This branch has no changes against \(model.base ?? "its base")."
        }
    }

    /// Commands with ✓ or ✗, the flags with their reasons, and what Undo turn cannot restore.
    private static func evidence(_ record: TurnRecord, into out: NSMutableAttributedString, style: Style) {
        let row = ReaderMarkdown.paragraph(style.muted) { $0.paragraphSpacingBefore = Space.xs }
        if !record.commands.isEmpty {
            out.append(NSAttributedString(string: "Commands\n", attributes: ReaderMarkdown.paragraph(Theme.attributes(TextStyle.label, color: Theme.muted)) { $0.paragraphSpacingBefore = Space.m }))
            for command in record.commands.suffix(12) {
                var mark = style.mono
                mark[.foregroundColor] = command.failed ? Theme.removed : Theme.added
                out.append(NSAttributedString(string: command.failed ? "✗ " : "✓ ", attributes: ReaderMarkdown.paragraph(mark) { $0.paragraphSpacingBefore = Space.xxs }))
                var text = style.mono
                text[.foregroundColor] = Theme.text
                if let excerpt = command.excerpt, !excerpt.isEmpty { text[.toolTip] = String(excerpt.suffix(800)) }
                out.append(NSAttributedString(string: String(command.command.replacingOccurrences(of: "\n", with: " ").prefix(160)) + "\n", attributes: text))
            }
            if record.commands.count > 12 { out.append(NSAttributedString(string: "and \(record.commands.count - 12) earlier\n", attributes: row)) }
        }
        let flags = record.flags
        if !flags.isEmpty {
            out.append(NSAttributedString(string: "Flags\n", attributes: ReaderMarkdown.paragraph(Theme.attributes(TextStyle.label, color: Theme.muted)) { $0.paragraphSpacingBefore = Space.m }))
            for flag in flags {
                var title = style.body
                title[.foregroundColor] = Theme.modified
                out.append(NSAttributedString(string: "⚑ " + flag.title, attributes: ReaderMarkdown.paragraph(title) { $0.paragraphSpacingBefore = Space.xs }))
                out.append(NSAttributedString(string: "  " + flag.why + "\n", attributes: style.muted))
            }
        }
    }

    private static func fileHeader(_ file: DiffFile, model: ReviewModel, into out: NSMutableAttributedString, style: Style) {
        var attributes = ReaderMarkdown.paragraph(style.body) {
            $0.paragraphSpacingBefore = Space.xl
            $0.paragraphSpacing = Space.xs
        }
        attributes[.lineBand] = Theme.side
        let colour = file.status == .added ? Theme.added : file.status == .deleted ? Theme.removed : Theme.modified
        var letter = attributes
        letter[.font] = Theme.font(TextStyle.monoStrong)
        letter[.foregroundColor] = colour
        out.append(NSAttributedString(string: file.letter + "  ", attributes: letter))
        var path = attributes
        path[.font] = Theme.font(TextStyle.body.weight(.medium))
        out.append(NSAttributedString(string: file.path, attributes: path))
        var numbers = attributes
        numbers[.font] = Theme.codeFont(TextStyle.callout)
        numbers[.foregroundColor] = Theme.added
        out.append(NSAttributedString(string: "   +\(file.added)", attributes: numbers))
        numbers[.foregroundColor] = Theme.removed
        out.append(NSAttributedString(string: " −\(file.removed)", attributes: numbers))
        if model.scope == .turn, let turnFile = model.record?.files.first(where: { $0.path == file.path }), !turnFile.byTool {
            var note = attributes
            note[.foregroundColor] = Theme.muted
            note[.font] = Theme.font(TextStyle.callout)
            note[.toolTip] = "A command changed this file, not Claude's edit tools, so Undo turn cannot restore it."
            out.append(NSAttributedString(string: "   changed by a command", attributes: note))
        }
        if file.status != .deleted {
            var open = attributes
            open[.font] = Theme.font(TextStyle.callout)
            open[.link] = Link.open(file.path).url
            out.append(NSAttributedString(string: "   ", attributes: attributes))
            out.append(NSAttributedString(string: "Open file", attributes: open))
        }
        out.append(NSAttributedString(string: "\n", attributes: attributes))
    }

    private static func hunkHeader(_ hunk: DiffHunk, revert: Int, into out: NSMutableAttributedString, style: Style) {
        var attributes = ReaderMarkdown.paragraph(style.muted) {
            $0.paragraphSpacingBefore = Space.s
            $0.paragraphSpacing = Space.xxs
        }
        out.append(NSAttributedString(string: hunk.title, attributes: attributes))
        if !hunk.context.isEmpty {
            var context = attributes
            context[.font] = Theme.codeFont(TextStyle.callout)
            out.append(NSAttributedString(string: "   " + hunk.context, attributes: context))
        }
        out.append(NSAttributedString(string: "   ", attributes: attributes))
        attributes[.link] = Link.revert(revert).url
        attributes[.toolTip] = "Put these lines back as they were before"
        out.append(NSAttributedString(string: "Revert hunk", attributes: attributes))
        attributes[.link] = nil
        attributes[.toolTip] = nil
        out.append(NSAttributedString(string: "\n", attributes: attributes))
    }

    private static func renderLine(_ line: DiffLine, path: String, width: Int, into out: NSMutableAttributedString, style: Style) {
        var attributes = style.code
        let marker: String
        let colour: NSColor?
        switch line.kind {
        case .added: marker = "+"; colour = Theme.added
        case .removed: marker = "−"; colour = Theme.removed
        case .context: marker = " "; colour = nil
        case .noNewline:
            var note = style.mono
            note[.foregroundColor] = Theme.faint
            out.append(NSAttributedString(string: String(repeating: " ", count: width * 2 + 4) + "No newline at end of file\n", attributes: note))
            return
        }
        if let colour { attributes[.lineBand] = colour.withAlphaComponent(Review.band) }
        func column(_ number: Int?) -> String {
            let text = number.map(String.init) ?? ""
            return String(repeating: " ", count: max(0, width - text.count)) + text
        }
        let prefix = column(line.oldNumber) + " " + column(line.newNumber) + " "
        // A wrapped line continues under its code, not under the numbers.
        attributes = ReaderMarkdown.paragraph(attributes) { $0.headIndent = CGFloat(prefix.count + 2) * style.columnWidth }
        var gutter = attributes
        gutter[.foregroundColor] = Theme.lineNumber
        out.append(NSAttributedString(string: prefix, attributes: gutter))
        var mark = attributes
        mark[.foregroundColor] = colour ?? Theme.lineNumber
        out.append(NSAttributedString(string: marker + " ", attributes: mark))
        let start = out.length
        let text = line.text.replacingOccurrences(of: "\t", with: "    ")
        out.append(NSAttributedString(string: text + "\n", attributes: attributes))
        if let colour, text == line.text {
            for range in line.words where NSMaxRange(range) <= (text as NSString).length {
                out.addAttribute(.backgroundColor, value: colour.withAlphaComponent(Review.word), range: NSRange(location: start + range.location, length: range.length))
            }
        }
        if let number = line.newNumber ?? line.oldNumber {
            let whole = NSRange(location: start - (prefix as NSString).length - 2, length: out.length - (start - (prefix as NSString).length - 2))
            out.addAttribute(.reviewLine, value: ReviewLine(path: path, number: number, text: line.text, oldSide: line.newNumber == nil), range: whole)
        }
    }

    private static func commentBlock(_ comment: ReviewComment, index: Int, into out: NSMutableAttributedString, style: Style) {
        var attributes = ReaderMarkdown.paragraph(style.body) {
            $0.paragraphSpacingBefore = Space.xs + Metric.blockPadV
            $0.paragraphSpacing = Space.xs + Metric.blockPadV
            $0.firstLineHeadIndent = Metric.codeBlockPad
            $0.headIndent = Metric.codeBlockPad
            $0.tailIndent = -Metric.codeBlockPad
        }
        attributes[.block] = BlockStyle(fill: Theme.raised, radius: Radius.m, outdent: 0)
        out.append(NSAttributedString(string: "Your comment on \(comment.place): ", attributes: attributes.merging([.foregroundColor: Theme.muted]) { $1 }))
        out.append(NSAttributedString(string: comment.text, attributes: attributes))
        var remove = attributes
        remove[.foregroundColor] = Theme.muted
        remove[.link] = Link.removeComment(index).url
        out.append(NSAttributedString(string: "   ", attributes: attributes))
        out.append(NSAttributedString(string: "Remove", attributes: remove))
        out.append(NSAttributedString(string: "\n", attributes: attributes))
    }

    /// Changed lines and words, as in the diff view: 13 % and 30 % of the added or removed colour.
    private enum Review {
        static let band: CGFloat = 0.13
        static let word: CGFloat = 0.30
    }
}
