import AppKit

/// The reader's side of turn review: the review tab (one per repo, scopes This turn / Uncommitted / Branch), its
/// links (Revert hunk, Open file), comments on lines sent to Claude as one message, and the change marks in the
/// gutter of a file that differs from the last commit.
extension ReaderViewController {
    func wireReview() {
        crumbs.onReviewScope = { [weak self] scope in self?.setReviewScope(scope) }
        document.onMenu = { [weak self] menu in self?.reviewMenu(menu) ?? menu }
        commentBar.onSend = { [weak self] in self?.sendComments() }
        commentBar.onDiscard = { [weak self] in self?.discardComments() }
        updateCommentBar()
    }

    // MARK: Opening

    /// Opens (or brings forward) the repo's review tab on a turn and scope.
    func openReview(_ record: TurnRecord?, scope: ReviewScope, in repo: Repo) {
        let scope = record == nil && scope == .turn ? .uncommitted : scope
        let previous = reviews[repo.id]
        // A different turn keeps no comments and no opened groups from the last one.
        if previous?.record?.id != record?.id {
            comments = []
            reviewPresentation.unfolded = []
        }
        reviewHeld = false
        reviews[repo.id] = (record ?? previous?.record, scope)
        let path = ReaderPaths.normal(repo.url.path)
        let wasActive = state.active?.id == ReaderTab.id(.review, path) && self.repo?.id == repo.id
        open(.review, path: path, in: repo, keep: true)
        if wasActive { reloadActive() }
    }

    /// The breadcrumb's scope switch.
    func setReviewScope(_ scope: ReviewScope) {
        guard let repo, state.active?.kind == .review else { return }
        reviews[repo.id] = (reviews[repo.id]?.record, scope)
        reloadActive()
        updateCrumbs()
    }

    /// A turn ended in a repo: its files get "changed in this turn" until the next turn, and an open review of the
    /// previous turn moves to this one.
    func noteTurn(_ record: TurnRecord, repoID: Repo.ID) {
        turnFiles[repoID] = Set(record.files.filter { !$0.outsideRepo }.map(\.path))
        if reviews[repoID] != nil { reviews[repoID]?.record = record }
        if repo?.id == repoID, state.active?.kind == .review { reloadActive() }
        updateCrumbs()
    }

    // MARK: Loading

    /// Loads any tab: reviews here, everything else through `ReaderDocument`.
    func loadDocument(_ tab: ReaderTab, root: URL?) async -> ReaderDocument.Loaded {
        guard tab.kind == .review, let repo else { return await ReaderDocument.load(tab, root: root) }
        let request = reviews[repo.id] ?? (nil, .uncommitted)
        let base = request.scope == .branch ? await BranchController.baseBranch(of: repo) : nil
        var presentation = reviewPresentation
        presentation.ask = request.record.flatMap { askForTurn?($0) }
        if reviewHeld { presentation.byPurpose = false }
        let (text, model) = await ReviewDocument.load(record: request.record, scope: request.scope, base: base, root: repo.url,
                                                      comments: comments, presentation: presentation)
        return ReaderDocument.Loaded(document: .review(text, model))
    }

    /// After a document is on screen: keep the review's model, and work out the gutter marks of a file.
    func documentShown(_ result: ReaderDocument, for tab: ReaderTab) {
        if case .review(_, let model) = result {
            reviewModel = model
            if let request = model.storyRequest { tellStory(request, hunks: model.hunks, tab: tab.id) }
        } else if tab.kind != .review {
            reviewModel = nil
        }
        updateCommentBar()
        let lines: Int = if case .text(_, _, let count, _, _, _) = result { count } else { 0 }
        refreshGutter(for: tab, lines: lines)
        showRunProblems(for: tab) // ReaderViewController+Problems.swift
    }

    /// The gutter marks of a file against the last commit, worked out off the main thread: when it shows, and after
    /// it is saved (`lines` counts a new file's lines; nil counts the text shown).
    func refreshGutter(for tab: ReaderTab, lines: Int? = nil) {
        ReaderBlame.of(self).refresh() // View ▸ Git Blame (ReaderBlame.swift)
        gutter = nil
        gutterToken += 1
        guard tab.kind == .file, document.isCode, let repo, let relative = rootPath.flatMap({ ReaderPaths.relative(tab.path, to: $0) }) else { return }
        let token = gutterToken
        let untracked = gitLetter?(relative) == "U"
        let lines = lines ?? LineIndex(document.textView.string).lineCount(length: (document.textView.string as NSString).length)
        let root = repo.url
        Task { @MainActor in
            let marks = await Task.detached(priority: .utility) { untracked ? GutterMarks.allAdded(lines: lines) : TurnGit.gutter(path: relative, root: root) }.value
            guard token == self.gutterToken, self.loaded?.id == tab.id else { return }
            self.gutter = (tab.id, marks)
            self.document.setGutterMarks(marks)
            self.updateCrumbs()
        }
    }

    /// "+12 −3 · changed in this turn" for a file tab, with its tooltip.
    func changeSummary(for tab: ReaderTab) -> (text: String, help: String)? {
        guard tab.kind == .file, let repo, let relative = rootPath.flatMap({ ReaderPaths.relative(tab.path, to: $0) }) else { return nil }
        let inTurn = turnFiles[repo.id]?.contains(relative) == true
        let counts = gutter?.id == tab.id ? gutter?.marks?.summary : nil
        guard counts != nil || inTurn else { return nil }
        let text = [counts, inTurn ? "this turn" : nil].compactMap { $0 }.joined(separator: " · ")
        let help = inTurn ? "Changed since the last commit, and by Claude's latest turn. Session ▸ Review Last Turn shows the diff."
            : "Changed since the last commit. The diff is in Changes."
        return (text, help)
    }

    // MARK: Links

    func followReview(_ link: ReviewDocument.Link) {
        switch link {
        case .revert(let index): revertHunk(index)
        case .open(let path):
            guard let repo else { return }
            NotificationCenter.default.post(name: .openFile, object: repo.url.appendingPathComponent(path), userInfo: ["keep": true])
        case .removeComment(let index):
            guard comments.indices.contains(index) else { return }
            comments.remove(at: index)
            reloadActive()
        case .byPurpose(let on): setReviewByPurpose(on)
        case .unfold(let key):
            reviewPresentation.unfolded.insert(key)
            reloadActive()
        }
    }

    // MARK: The story

    func setReviewByPurpose(_ on: Bool) {
        reviewPresentation.byPurpose = on
        reviewHeld = false
        reloadActive()
    }

    /// Asks for the story of the review in front. When it comes, the review is shown by purpose if the reader is
    /// still at its top; further down, the page stays as it is and "By purpose" waits in the head.
    private func tellStory(_ request: OneShotRequest, hunks: [StoryHunk], tab: String) {
        Task { @MainActor in
            guard case .success(let reply) = await OneShotRunner.run(request) else {
                if self.loaded?.id == tab { self.reloadActive() } // drops "Grouping…" now that the try failed
                return
            }
            guard let story = ReviewStories.story(reply.object, hunks: hunks), let text = ReviewStories.encode(story) else {
                OneShotRunner.markFailed(request.key)
                if self.loaded?.id == tab { self.reloadActive() }
                return
            }
            OneShotCache.shared.set(text, for: request.key, job: request.job, model: reply.model, costUSD: reply.costUSD)
            guard self.loaded?.id == tab, self.reviewModel?.storyRequest?.key == request.key else { return }
            if self.document.topLine > 1 && self.reviewPresentation.byPurpose { self.reviewHeld = true }
            self.reloadActive()
        }
    }

    /// Puts one hunk back, after asking. Only the working copy changes; history is never rewritten.
    func revertHunk(_ index: Int, confirm: Bool = true) {
        guard let model = reviewModel, model.patches.indices.contains(index), let repo else { return }
        let patch = model.patches[index]
        let detail = switch model.scope {
        case .turn: "The lines go back to how they were before this turn."
        case .uncommitted: "The lines go back to how they are in the last commit."
        case .branch: "The lines go back to how they were on the base branch. If they were committed, this becomes an uncommitted change."
        }
        let perform = { [weak self] in
            let root = repo.url
            Task { @MainActor in
                let result = await Task.detached(priority: .userInitiated) { TurnGit.revert(patch: patch, root: root) }.value
                guard let self else { return }
                if result.ok {
                    self.reloadActive()
                } else {
                    self.alert("Couldn't revert this hunk", "This hunk changed again later, so it can't be reverted on its own.", buttons: ["OK"]) { _ in }
                }
            }
        }
        guard confirm else { return perform() }
        alert("Revert this hunk?", detail, buttons: ["Revert Hunk", "Cancel"]) { first in if first { perform() } }
    }

    private func alert(_ title: String, _ text: String, buttons: [String], then: @escaping (Bool) -> Void) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = text
        buttons.forEach { alert.addButton(withTitle: $0) }
        if let window = view.window {
            alert.beginSheetModal(for: window) { then($0 == .alertFirstButtonReturn) }
        } else {
            then(alert.runModal() == .alertFirstButtonReturn)
        }
    }

    // MARK: Comments

    /// Adds "Comment on Lines…" to the review's context menu when the selection is on diff lines.
    private func reviewMenu(_ menu: NSMenu) -> NSMenu {
        guard state.active?.kind == .review, !document.selectedReviewLines.isEmpty else { return menu }
        let action = MenuAction { [weak self] in self?.commentOnSelection() }
        let item = NSMenuItem(title: "Comment on Lines…", action: #selector(MenuAction.perform(_:)), keyEquivalent: "")
        item.target = action
        item.representedObject = action
        menu.insertItem(item, at: 0)
        menu.insertItem(.separator(), at: 1)
        return menu
    }

    /// Asks for the comment's text, then adds it under the selected lines.
    func commentOnSelection() {
        let lines = document.selectedReviewLines
        guard let first = lines.first else { return }
        // One side of one file: the first line's file, and new-file lines unless only removed lines are selected.
        let side = lines.contains { $0.path == first.path && !$0.oldSide } ? false : first.oldSide
        let same = lines.filter { $0.path == first.path && $0.oldSide == side }
        let numbers = same.map(\.number)
        let range = (numbers.min() ?? first.number)...(numbers.max() ?? first.number)
        let quote = same.map(\.text).joined(separator: "\n")
        let alert = NSAlert()
        alert.messageText = "Comment on \(range.count == 1 ? "\(first.path):\(range.lowerBound)" : "\(first.path):\(range.lowerBound)-\(range.upperBound)")"
        alert.informativeText = "Comments are sent to Claude together, as one message."
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 320, height: 60))
        field.placeholderString = "What should change here?"
        field.lineBreakMode = .byWordWrapping
        field.usesSingleLineMode = false
        field.cell?.wraps = true
        field.cell?.isScrollable = false
        field.setAccessibilityLabel("Comment")
        alert.accessoryView = field
        alert.addButton(withTitle: "Add Comment")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        let add: (NSApplication.ModalResponse) -> Void = { [weak self] response in
            let text = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            guard response == .alertFirstButtonReturn, !text.isEmpty else { return }
            self?.addComment(ReviewComment(path: first.path, lines: range, quote: quote, text: text, oldSide: side))
        }
        if let window = view.window { alert.beginSheetModal(for: window, completionHandler: add) } else { add(alert.runModal()) }
    }

    func addComment(_ comment: ReviewComment) {
        comments.append(comment)
        reloadActive()
    }

    /// For a launch action: selects `path:line` in the review and comments on it.
    func addComment(path: String, line: Int, text: String) -> Bool {
        guard document.selectReviewLine(path: path, number: line), let selected = document.selectedReviewLines.first else { return false }
        addComment(ReviewComment(path: path, lines: line...line, quote: selected.text, text: text, oldSide: selected.oldSide))
        return true
    }

    func sendComments() {
        guard !comments.isEmpty else { return }
        onSendComments?(ReviewMessage.text(comments))
        comments = []
        reloadActive()
    }

    private func discardComments() {
        comments = []
        reloadActive()
    }

    func updateCommentBar() {
        let show = !comments.isEmpty && state.active?.kind == .review
        commentBar.count = comments.count
        commentBar.isHidden = !show
        commentBarHeight?.constant = show ? Metric.viewerBar + Space.xs : 0
    }
}

/// The bar under the review while comments wait: how many, Discard, and Send to Claude.
final class CommentBar: NSView {
    var onSend: (() -> Void)?
    var onDiscard: (() -> Void)?
    var count = 0 { didSet { label.stringValue = count == 1 ? "1 comment" : "\(count) comments" } }

    private let label = NSTextField(labelWithString: "")

    override func draw(_ dirtyRect: NSRect) {
        Theme.raised.setFill()
        bounds.fill()
        Theme.border.setFill()
        NSRect(x: 0, y: isFlipped ? 0 : bounds.maxY - Stroke.hairline, width: bounds.width, height: Stroke.hairline).fill()
    }

    init() {
        super.init(frame: .zero)
        label.font = Theme.font(TextStyle.callout)
        label.textColor = Theme.muted
        let discard = FlatButton(title: "Discard", kind: .ghost, size: .compact, target: self, action: #selector(discardPressed))
        discard.setAccessibilityLabel("Discard comments")
        let send = FlatButton(title: "Send to Claude", claude: true, kind: .secondary, size: .compact, target: self, action: #selector(sendPressed))
        send.setAccessibilityLabel("Send to Claude")
        send.toolTip = "Sends every comment to Claude as one message"
        let stack = NSStackView(views: [label, NSView(), discard, send])
        stack.orientation = .horizontal
        stack.spacing = Space.s
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Metric.sidebarInset),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Metric.sidebarInset),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        clipsToBounds = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    @objc private func sendPressed() { onSend?() }
    @objc private func discardPressed() { onDiscard?() }
}
