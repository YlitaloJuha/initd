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
    /// Beside each patch: its file and hunk, for Revert through the save rules, and the key Accept remembers it by.
    var revertible: [(file: DiffFile, hunk: DiffHunk)] = []
    var hunkKeys: [String] = []
    /// Hunks accepted (by key): drawn folded.
    var accepted: Set<String> = []
    /// The changes grouped by purpose, when there is a story for this diff (from the cache or a finished call).
    var story: ReviewStory?
    var hunks: [StoryHunk] = []
    /// The call still to make for a story; nil when there is one, when the diff is too small or too large, or when
    /// the last try failed a moment ago.
    var storyRequest: OneShotRequest?
    /// Shown by purpose (the story) rather than file by file.
    var byPurpose = false

    /// "3 files · +42 −7" for the breadcrumb.
    var summary: String? {
        guard !files.isEmpty else { return nil }
        let added = files.reduce(0) { $0 + $1.added }, removed = files.reduce(0) { $0 + $1.removed }
        return "\(TurnText.files(files.count)) · +\(added) −\(removed)"
    }
}

/// The review: one scrollable document of every changed file in a scope, with old and new line numbers, changed
/// words, Accept and Revert on each hunk and the user's comments under their lines. For "This turn" it starts with the
/// turn's evidence: the commands Claude ran and the flags. Built off the main thread.
enum ReviewDocument {
    static let scheme = "initd-review"

    /// Links inside the document.
    enum Link: Equatable {
        case revert(Int)
        /// Accept a hunk (fold it away as kept) or take that back.
        case accept(Int)
        case unaccept(Int)
        case open(String)
        case removeComment(Int)
        /// By purpose (true) or by file.
        case byPurpose(Bool)
        /// Unfold the smaller edits of a chapter ("chapter-2") or the routine changes ("routine").
        case unfold(String)

        var url: URL {
            switch self {
            case .revert(let index): URL(string: "\(ReviewDocument.scheme)://revert/\(index)")!
            case .accept(let index): URL(string: "\(ReviewDocument.scheme)://accept/\(index)")!
            case .unaccept(let index): URL(string: "\(ReviewDocument.scheme)://unaccept/\(index)")!
            case .open(let path): URL(string: "\(ReviewDocument.scheme)://open/")!.appendingPathComponent(path)
            case .removeComment(let index): URL(string: "\(ReviewDocument.scheme)://uncomment/\(index)")!
            case .byPurpose(let on): URL(string: "\(ReviewDocument.scheme)://\(on ? "purpose" : "files")")!
            case .unfold(let key): URL(string: "\(ReviewDocument.scheme)://unfold/\(key)")!
            }
        }

        init?(_ url: URL) {
            guard url.scheme == ReviewDocument.scheme else { return nil }
            let parts = url.pathComponents.filter { $0 != "/" }
            switch url.host {
            case "revert": guard let n = parts.first.flatMap(Int.init) else { return nil }; self = .revert(n)
            case "accept": guard let n = parts.first.flatMap(Int.init) else { return nil }; self = .accept(n)
            case "unaccept": guard let n = parts.first.flatMap(Int.init) else { return nil }; self = .unaccept(n)
            case "uncomment": guard let n = parts.first.flatMap(Int.init) else { return nil }; self = .removeComment(n)
            case "open": self = .open(parts.joined(separator: "/"))
            case "purpose": self = .byPurpose(true)
            case "files": self = .byPurpose(false)
            case "unfold": guard let key = parts.first else { return nil }; self = .unfold(key)
            default: return nil
            }
        }
    }

    /// How the reader wants the review shown.
    struct Presentation {
        /// By purpose when a story exists; otherwise file by file.
        var byPurpose = true
        /// Folded groups the user opened, by their `Link.unfold` key.
        var unfolded: Set<String> = []
        /// What the developer asked for in the turn, which tells the story its intent.
        var ask: String?
        /// Hunks accepted, by `DiffHunks.key`.
        var accepted: Set<String> = []
    }

    /// A long diff stops here; the rest is counted.
    static let maxLines = 20_000
    static let maxLinesPerFile = 1_500

    /// Reads the diff, finds its story in the cache (or the call that would make one), then renders. The diff and
    /// the rendering run off the main thread; only the check for a call that failed a moment ago runs on it.
    @MainActor
    static func load(record: TurnRecord?, scope: ReviewScope, base: String?, root: URL, comments: [ReviewComment],
                     presentation: Presentation = Presentation()) async -> (NSAttributedString, ReviewModel) {
        let ask = scope == .turn ? presentation.ask : nil
        let accepted = presentation.accepted
        // `-reviewStoryFixture <file.json>`: a recorded answer instead of the model, for screenshots. Never cached.
        let fixture = UserDefaults.standard.string(forKey: "reviewStoryFixture")
        let read = await Task.detached(priority: .userInitiated) { () -> Unchecked<(ReviewModel, String?)> in
            let result = TurnGit.diff(scope, record: record, base: base, root: root)
            var model = ReviewModel(scope: scope, record: record, base: base)
            model.accepted = accepted
            model.files = DiffModel.parse(result.output)
            model.hunks = ReviewStories.hunks(model.files)
            if let request = ReviewStories.request(files: model.files, hunks: model.hunks, ask: ask) {
                if let fixture {
                    let object = FileManager.default.contents(atPath: fixture).flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
                    model.story = object.flatMap { ReviewStories.story($0, hunks: model.hunks) }
                } else if let cached = OneShotCache.shared.value(for: request.key).flatMap(ReviewStories.decode),
                   ReviewStories.fits(cached, hunks: model.hunks) {
                    model.story = cached
                } else {
                    model.storyRequest = request
                }
            }
            return Unchecked((model, result.output.isEmpty && !result.ok ? result.error : nil))
        }.value.value
        let error = read.1
        var model = read.0
        if let request = model.storyRequest, OneShotRunner.recentlyFailed(request.key) { model.storyRequest = nil }
        model.byPurpose = presentation.byPurpose && model.story != nil
        let input = Unchecked((Style(), comments, model, presentation.unfolded))
        let built = await Task.detached(priority: .userInitiated) { () -> Unchecked<(NSAttributedString, ReviewModel)> in
            var (style, comments, model, unfolded) = input.value
            let text = render(&model, error: error, comments: comments, unfolded: unfolded, style: style)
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

    private static func line(_ text: String, _ attributes: [NSAttributedString.Key: Any], into out: NSMutableAttributedString) {
        out.append(NSAttributedString(string: text + "\n", attributes: attributes))
    }

    private static func spaced(_ attributes: [NSAttributedString.Key: Any], before: CGFloat = 0, after: CGFloat = 0) -> [NSAttributedString.Key: Any] {
        ReaderMarkdown.paragraph(attributes) {
            $0.paragraphSpacingBefore = before
            $0.paragraphSpacing = after
        }
    }

    private static func render(_ model: inout ReviewModel, error: String?, comments: [ReviewComment], unfolded: Set<String>, style: Style) -> NSAttributedString {
        let out = NSMutableAttributedString()

        // The head: what is compared, and for a turn its evidence.
        line(headTitle(model), spaced(style.heading, after: Space.xs), into: out)
        if let subtitle = headSubtitle(model) { line(subtitle, spaced(style.muted, after: Space.s), into: out) }
        if model.scope == .turn, let record = model.record { evidence(record, into: out, style: style) }

        if let error {
            line(error, spaced(style.muted, before: Space.l), into: out)
            return out
        }
        if model.files.isEmpty {
            line(emptyText(model), spaced(style.muted, before: Space.l), into: out)
            return out
        }

        storySwitch(model, into: out, style: style)
        var budget = Budget()
        if model.byPurpose, let story = model.story {
            renderStory(story, model: &model, comments: comments, unfolded: unfolded, budget: &budget, into: out, style: style)
        } else {
            for file in model.files {
                renderFile(file, hunks: Array(file.hunks.indices), model: &model, comments: comments, budget: &budget, into: out, style: style)
                if budget.full { break }
            }
        }
        if budget.full {
            line("This review stops at \(maxLines.formatted()) lines. Open the files to read the rest.", spaced(style.muted, before: Space.l), into: out)
        }
        if let more = model.record?.moreFiles, more > 0, model.scope == .turn {
            line("And \(more) more files.", spaced(style.muted, before: Space.l), into: out)
        }
        return out
    }

    /// Lines shown so far, against `maxLines`.
    private struct Budget {
        var shown = 0
        var full: Bool { shown >= maxLines }
    }

    /// One file's header and the given hunks, by index. The header's counts are those of the hunks shown, so a file
    /// split across chapters says what each part changes.
    private static func renderFile(_ file: DiffFile, hunks indices: [Int], model: inout ReviewModel, comments: [ReviewComment],
                                   budget: inout Budget, into out: NSMutableAttributedString, style: Style) {
        let hunks = indices.compactMap { file.hunks.indices.contains($0) ? file.hunks[$0] : nil }
        let added = hunks.reduce(0) { $0 + $1.lines.filter { $0.kind == .added }.count }
        let removed = hunks.reduce(0) { $0 + $1.lines.filter { $0.kind == .removed }.count }
        fileHeader(file, added: added, removed: removed, model: model, into: out, style: style)
        if file.binary {
            line("Binary file changed. Not shown.", spaced(style.muted, before: Space.xs, after: Space.s), into: out)
            return
        }
        if file.hunks.isEmpty {
            line(file.status == .renamed ? "Renamed, no other change." : "No line changes (mode only).", spaced(style.muted, before: Space.xs, after: Space.s), into: out)
            return
        }
        let width = String(file.hunks.flatMap(\.lines).compactMap { max($0.oldNumber ?? 0, $0.newNumber ?? 0) }.max() ?? 1).count
        var linesInFile = 0
        for hunk in hunks {
            if budget.full || linesInFile >= maxLinesPerFile { break }
            model.patches.append(file.patch(for: hunk))
            model.revertible.append((file, hunk))
            let key = DiffHunks.key(path: file.path, hunk: hunk)
            model.hunkKeys.append(key)
            let accepted = model.accepted.contains(key)
            hunkHeader(hunk, index: model.patches.count - 1, accepted: accepted, into: out, style: style)
            // Accepted: kept as it is and folded to its header, until its lines change again.
            if accepted {
                linesInFile += hunk.lines.count
                continue
            }
            for diffLine in hunk.lines {
                if budget.full || linesInFile >= maxLinesPerFile { break }
                renderLine(diffLine, path: file.path, width: width, into: out, style: style)
                budget.shown += 1
                linesInFile += 1
                let number = diffLine.newNumber ?? diffLine.oldNumber
                let oldSide = diffLine.newNumber == nil
                for (index, comment) in comments.enumerated() where comment.path == file.path && comment.lines.upperBound == number && comment.oldSide == oldSide {
                    commentBlock(comment, index: index, into: out, style: style)
                }
            }
        }
        let total = hunks.reduce(0) { $0 + $1.lines.count }
        if linesInFile < total, !budget.full {
            line("… \(total - linesInFile) more lines in this file. Open it to read the rest.", spaced(style.muted, before: Space.xs), into: out)
        }
    }

    // MARK: The story

    /// "By purpose · By file" when there is a story, or a quiet line while it is being written.
    private static func storySwitch(_ model: ReviewModel, into out: NSMutableAttributedString, style: Style) {
        let attributes = spaced(style.muted, before: Space.l)
        if model.story != nil {
            func option(_ title: String, purpose: Bool) {
                var text = attributes
                if model.byPurpose == purpose {
                    text[.foregroundColor] = Theme.text
                } else {
                    text[.link] = Link.byPurpose(purpose).url
                    text[.toolTip] = purpose ? "Read the changes grouped by what they are for" : "Read the changes file by file, as git lists them"
                }
                out.append(NSAttributedString(string: title, attributes: text))
            }
            option("By purpose", purpose: true)
            out.append(NSAttributedString(string: "  ·  ", attributes: attributes))
            option("By file", purpose: false)
            out.append(NSAttributedString(string: "\n", attributes: attributes))
        } else if model.storyRequest != nil {
            line("Grouping the changes by purpose…", attributes, into: out)
        }
    }

    /// The overview, then each chapter: its title and sentence, the hunks to read, and its smaller edits folded;
    /// routine changes (lockfiles, generated files, whitespace, binaries) folded at the end.
    private static func renderStory(_ story: ReviewStory, model: inout ReviewModel, comments: [ReviewComment], unfolded: Set<String>,
                                    budget: inout Budget, into out: NSMutableAttributedString, style: Style) {
        let byID = Dictionary(uniqueKeysWithValues: model.hunks.map { ($0.id, $0) })
        if !story.overview.isEmpty {
            line(story.overview, spaced(Theme.attributes(TextStyle.reading, color: Theme.text), before: Space.s), into: out)
        }
        for (index, chapter) in story.chapters.enumerated() {
            if budget.full { return }
            var number = spaced(style.heading, before: Space.x4, after: Space.xxs)
            number[.foregroundColor] = Theme.faint
            out.append(NSAttributedString(string: "\(index + 1)   ", attributes: number))
            line(chapter.title, spaced(style.heading, before: Space.x4, after: Space.xxs), into: out)
            if !chapter.summary.isEmpty { line(chapter.summary, spaced(style.body.merging([.foregroundColor: Theme.muted]) { $1 }), into: out) }
            renderHunks(chapter.main.compactMap { byID[$0] }, model: &model, comments: comments, budget: &budget, into: out, style: style)
            let minor = chapter.minor.compactMap { byID[$0] }
            if !minor.isEmpty {
                let key = "chapter-\(index + 1)"
                if unfolded.contains(key) {
                    line(minor.count == 1 ? "1 smaller edit that follows from this" : "\(minor.count) smaller edits that follow from this",
                         Theme.attributes(TextStyle.label, color: Theme.muted).merging(spaced([:], before: Space.xl)) { $1 }, into: out)
                    renderHunks(minor, model: &model, comments: comments, budget: &budget, into: out, style: style)
                } else {
                    folded(minor.count == 1 ? "1 smaller edit that follows from this" : "\(minor.count) smaller edits that follow from this",
                           places: minor, model: model, key: key, into: out, style: style)
                }
            }
        }
        let routine = model.hunks.filter { $0.routine != nil }
        guard !routine.isEmpty, !budget.full else { return }
        line("Routine changes", spaced(style.heading, before: Space.x4, after: Space.xxs), into: out)
        line("Lockfiles, generated files, binaries and whitespace. Worth a glance, not a close read.",
             spaced(style.body.merging([.foregroundColor: Theme.muted]) { $1 }), into: out)
        if unfolded.contains("routine") {
            renderHunks(routine, model: &model, comments: comments, budget: &budget, into: out, style: style)
        } else {
            folded(routine.count == 1 ? "1 change" : "\(routine.count) changes", places: routine, model: model, key: "routine", into: out, style: style)
        }
    }

    /// Hunks in the given order; consecutive hunks of one file share its header.
    private static func renderHunks(_ hunks: [StoryHunk], model: inout ReviewModel, comments: [ReviewComment], budget: inout Budget,
                                    into out: NSMutableAttributedString, style: Style) {
        var index = 0
        while index < hunks.count, !budget.full {
            let file = hunks[index].file
            var run: [Int] = []
            while index < hunks.count, hunks[index].file == file {
                if hunks[index].hunk >= 0 { run.append(hunks[index].hunk) }
                index += 1
            }
            guard model.files.indices.contains(file) else { continue }
            renderFile(model.files[file], hunks: run, model: &model, comments: comments, budget: &budget, into: out, style: style)
        }
    }

    /// A folded group: what it holds and where, and Show.
    private static func folded(_ title: String, places: [StoryHunk], model: ReviewModel, key: String, into out: NSMutableAttributedString, style: Style) {
        let attributes = spaced(style.muted, before: Space.m)
        var seen: [String] = []
        for place in places {
            let name = (place.path as NSString).lastPathComponent
            let file = model.files.indices.contains(place.file) ? model.files[place.file] : nil
            let label: String
            if let routine = place.routine, place.hunk < 0 || routine == .lockfile || routine == .generated {
                label = "\(name) (\(routine.label))"
            } else if let hunk = file.flatMap({ $0.hunks.indices.contains(place.hunk) ? $0.hunks[place.hunk] : nil }) {
                label = "\(name) \(hunk.title.lowercased())" + (place.routine.map { " (\($0.label))" } ?? "")
            } else {
                label = name
            }
            if !seen.contains(label) { seen.append(label) }
        }
        let shown = seen.prefix(6).joined(separator: ", ") + (seen.count > 6 ? " and \(seen.count - 6) more" : "")
        out.append(NSAttributedString(string: "\(title): ", attributes: attributes))
        var mono = style.mono
        mono[.paragraphStyle] = attributes[.paragraphStyle]
        out.append(NSAttributedString(string: shown, attributes: mono))
        out.append(NSAttributedString(string: "   ", attributes: attributes))
        var show = attributes
        show[.link] = Link.unfold(key).url
        show[.toolTip] = "Show these changes here"
        out.append(NSAttributedString(string: "Show", attributes: show))
        out.append(NSAttributedString(string: "\n", attributes: attributes))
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

    private static func fileHeader(_ file: DiffFile, added: Int, removed: Int, model: ReviewModel, into out: NSMutableAttributedString, style: Style) {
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
        out.append(NSAttributedString(string: "   +\(added)", attributes: numbers))
        numbers[.foregroundColor] = Theme.removed
        out.append(NSAttributedString(string: " −\(removed)", attributes: numbers))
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

    /// "Lines 15–19  func total()  Accept  Revert"; an accepted hunk is just its place, "accepted" and Undo.
    private static func hunkHeader(_ hunk: DiffHunk, index: Int, accepted: Bool, into out: NSMutableAttributedString, style: Style) {
        var attributes = ReaderMarkdown.paragraph(style.muted) {
            $0.paragraphSpacingBefore = Space.s
            $0.paragraphSpacing = Space.xxs
        }
        if accepted {
            var mark = attributes
            mark[.foregroundColor] = Theme.added
            out.append(NSAttributedString(string: "✓ ", attributes: mark))
        }
        out.append(NSAttributedString(string: hunk.title, attributes: attributes))
        if !hunk.context.isEmpty {
            var context = attributes
            context[.font] = Theme.codeFont(TextStyle.callout)
            out.append(NSAttributedString(string: "   " + hunk.context, attributes: context))
        }
        func link(_ title: String, _ target: Link, _ tip: String) {
            out.append(NSAttributedString(string: "   ", attributes: attributes))
            var linked = attributes
            linked[.link] = target.url
            linked[.toolTip] = tip
            out.append(NSAttributedString(string: title, attributes: linked))
        }
        if accepted {
            out.append(NSAttributedString(string: "   accepted", attributes: attributes))
            link("Undo", .unaccept(index), "Show this hunk again")
        } else {
            link("Accept", .accept(index), "Keep these lines as they are and fold them away")
            link("Revert", .revert(index), "Put these lines back as they were before")
        }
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
