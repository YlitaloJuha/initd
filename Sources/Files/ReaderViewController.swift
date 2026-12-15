import AppKit

extension Notification.Name {
    /// Show a file in the file tree: the object is its URL. The reader posts it from a tab's menu ("Reveal in
    /// Files"); the window switches the sidebar to Files and the tree can expand to the file and select it.
    static let revealInFiles = Notification.Name("initd.revealInFiles")
    /// Files Claude has just changed: the object is `[URL]`. Their open tabs get the changed dot until looked at,
    /// and the tab in front reloads. Post it from wherever Claude's edits are known.
    static let claudeChangedFiles = Notification.Name("initd.claudeChangedFiles")
}

/// The reader: tabs, a breadcrumb and the document, beside the conversation. Each repo has its own tabs and
/// history (`ReaderState`), saved as it changes and restored on relaunch; only the tab in front is loaded.
/// Open files are watched, so what Claude writes shows at once, in place.
final class ReaderViewController: NSViewController {
    /// Tabs opened, closed or switched: the window lays itself out again and updates the tree and menus.
    var onChange: (() -> Void)?
    /// "Ask Claude" on a file: receives the text to start the message with.
    var onAsk: ((String) -> Void)?
    var onPin: ((URL) -> Void)?
    var onShowConversation: (() -> Void)?
    /// Unsaved edits from before the app last quit came back (`restoreBackups`): the reader should be in view.
    var onRestoredEdits: (() -> Void)?
    /// The open file's path as breadcrumb segments (repo › folder › file), for the status bar.
    var onPath: (([Crumb]) -> Void)?
    /// The caret in code and the open file's language, for the status bar (both nil when nothing is open).
    var onStatus: ((TextSelection?, String?) -> Void)?
    /// The git letter (M, A, U, D, R) of an absolute path, if it has uncommitted changes.
    var gitLetter: ((String) -> String?)?
    /// A link to a local server (`http://localhost:8000`) in a markdown file: the side browser. Without it the
    /// system opens the address.
    var onLocalLink: ((URL) -> Void)?
    /// A pull request tab's tooltip: "#12 Cache the CI dependencies", by the pull request's id.
    var pullRequestTitle: ((String) -> String?)?
    /// An observed session's title, from its transcript's path, for its tab.
    var transcriptTitle: ((String) -> String?)?

    /// Tab state is scoped to the session folder. Git operations use the focused
    /// tab's nearest worktree, which can differ between the two editor groups.
    weak var workspace: WorkspaceStore?
    private(set) var repo: Repo?
    var gitRepo: Repo? { active.flatMap { workspace?.owner(of: $0.path) } }
    var gitRootPath: String? { gitRepo?.id }

    private func documentRoot(for tab: ReaderTab) -> URL? {
        if let owner = workspace?.owner(of: tab.path) { return owner.url }
        return tab.kind == .file ? repo?.url : nil
    }

    /// The repo's folder, spelt as the tabs' paths are (`ReaderPaths.normal`).
    var rootPath: String? { repo.map { ReaderPaths.normal($0.url.path) } }
    private var states: [Repo.ID: ReaderState] = [:]
    /// Tabs whose file changed since they were last in front, by tab id.
    private var changed = Set<String>()
    /// Paths found missing on disk.
    private var deleted = Set<String>()
    /// When each file was last modified as of the last time it was shown, by path.
    private var seen: [String: Date] = [:]

    private let strip = TabStripView()
    let crumbs = BreadcrumbBar()
    let document = FileViewController()
    private let watcher = FileWatcher()

    /// What is on screen, by tab id.
    var loaded: (id: String, document: ReaderDocument)?
    /// The tab being loaded or shown: a switch made while a load is under way must not wait for the old one.
    var requested: String?
    /// Loaded files, by tab id, with the modification date they were read at. Switching back to a tab is instant.
    private var cache: [String: (date: Date?, document: ReaderDocument)] = [:]
    private var cacheOrder: [String] = []
    private static let cacheLimit = 8
    private var loadToken = 0
    /// Where to scroll once the tab in front has loaded: a line or a heading asked for by whoever opened it.
    private var target: (id: String, line: Int?, anchor: String?, column: Int?)?
    private var lastHeadingPath: [String] = []
    private var saveWork: DispatchWorkItem?

    // Turn review (ReaderViewController+Review.swift).
    /// What each repo's review tab shows: a turn (nil when opened without one) and a scope.
    var reviews: [Repo.ID: (record: TurnRecord?, scope: ReviewScope)] = [:]
    /// Comments left in the review, waiting for Send to Claude.
    var comments: [ReviewComment] = [] { didSet { updateCommentBar() } }
    /// The review in front, as built: its files and the patches behind "Revert hunk".
    var reviewModel: ReviewModel?
    /// By purpose or by file, which folded groups are open, and the turn's ask (see `ReviewDocument.Presentation`).
    var reviewPresentation = ReviewDocument.Presentation()
    /// A story that arrived while the user was reading further down waits behind "By purpose" instead of moving the
    /// page under them.
    var reviewHeld = false
    /// What the developer asked for in a turn, from its conversation: the story's intent.
    var askForTurn: ((TurnRecord) -> String?)?
    /// The files the latest turn changed in each repo, for "changed in this turn" on the breadcrumb.
    var turnFiles: [Repo.ID: Set<String>] = [:]
    /// The gutter marks of the file in front and its "+12 −3", worked out off the main thread.
    var gutter: (id: String, marks: GutterMarks?)?
    var gutterToken = 0
    // Changes against the last commit in a file tab (ReaderViewController+Hunks.swift).
    /// The file as the last commit has it, for the tab in front: what its text is compared with as it is edited.
    var gutterBase: (id: String, text: String)?
    /// The changes, and the text they were worked out from.
    var gutterHunks: (text: String, hunks: [LineHunk])?
    var gutterWork: DispatchWorkItem?
    /// The change whose peek is open.
    var peekIndex: Int?
    /// Changes accepted in the review, by `DiffHunks.key`: they fold away until they change again.
    var acceptedHunks: Set<String> = []
    /// "Send to Claude": the comments as one message.
    var onSendComments: ((String) -> Void)?
    let commentBar = CommentBar()
    var commentBarHeight: NSLayoutConstraint?

    // Editing (ReaderViewController+Editing.swift).
    /// What this group shares with the other editor group (`EditorGroups`): a file open in both is one buffer.
    var editing = SharedEditing()
    /// Where this group's tabs are saved, before the repo's id: the right editor group has its own.
    var stateKeyPrefix = "reader:"
    /// Files open for editing, by path: each tab's text, undo history and unsaved state while it is open. A buffer
    /// let go (saved and pruned, reloaded, its edits not saved) takes its crash backup with it.
    var buffers: [String: EditBuffer] {
        get { editing.buffers }
        set {
            let old = editing.buffers
            editing.buffers = newValue
            for (path, buffer) in old where newValue[path] !== buffer {
                buffersLetGo(path)
                editing.letGo(buffer, by: self)
            }
        }
    }
    /// The pending backup write of each file with unsaved edits, a moment after typing stops.
    var backupWork: [String: DispatchWorkItem] {
        get { editing.backupWork }
        set { editing.backupWork = newValue }
    }
    /// Repos already checked for backups in this launch.
    var backupsChecked: Set<String> {
        get { editing.backupsChecked }
        set { editing.backupsChecked = newValue }
    }
    /// "Changed on disk" above the document, while the file in front has unsaved edits and changed on disk.
    let diskBar = DiskChangeBar()
    var diskBarHeight: NSLayoutConstraint?
    /// "Merge conflicts" above a file git could not merge (ReaderViewController+Conflicts.swift).
    let conflictBar = ConflictBar()
    var conflictBarHeight: NSLayoutConstraint?
    var headingWork: DispatchWorkItem?

    // MARK: View

    override func loadView() {
        let root = FlatView(Theme.background)
        addChild(document)
        for v in [strip, crumbs, conflictBar, diskBar, document.view, commentBar] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        let barHeight = commentBar.heightAnchor.constraint(equalToConstant: 0)
        commentBarHeight = barHeight
        let diskHeight = diskBar.heightAnchor.constraint(equalToConstant: 0)
        diskBarHeight = diskHeight
        let conflictHeight = conflictBar.heightAnchor.constraint(equalToConstant: 0)
        conflictBarHeight = conflictHeight
        NSLayoutConstraint.activate([
            strip.topAnchor.constraint(equalTo: root.topAnchor),
            strip.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            strip.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            strip.heightAnchor.constraint(equalToConstant: Metric.tabStrip),
            crumbs.topAnchor.constraint(equalTo: strip.bottomAnchor),
            crumbs.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            crumbs.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            crumbs.heightAnchor.constraint(equalToConstant: Metric.breadcrumb),
            conflictBar.topAnchor.constraint(equalTo: crumbs.bottomAnchor),
            conflictBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            conflictBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            conflictHeight,
            diskBar.topAnchor.constraint(equalTo: conflictBar.bottomAnchor),
            diskBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            diskBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            diskHeight,
            document.view.topAnchor.constraint(equalTo: diskBar.bottomAnchor),
            document.view.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            document.view.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            document.view.bottomAnchor.constraint(equalTo: commentBar.topAnchor),
            commentBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            commentBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            commentBar.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            barHeight,
        ])
        view = root
        wireReview()
        wireEditing()
        wireRunProblems() // ReaderViewController+Problems.swift
        wireHunks()

        strip.onSelect = { [weak self] index in self?.mutate { $0.activate(index) } }
        strip.onClose = { [weak self] index in self?.close { $0.close(index) } }
        strip.onKeep = { [weak self] index in self?.mutate { $0.activate(index); $0.keep(index) } }
        strip.onMenu = { [weak self] index in self?.menu(forTab: index) }
        strip.onMove = { [weak self] from, to in self?.mutate { $0.move(from: from, to: to) } }
        strip.onAsk = { [weak self] in self?.askAboutActive() }
        strip.onPin = { [weak self] in
            guard let self, let tab = self.state.active else { return }
            self.onPin?(URL(fileURLWithPath: tab.path))
        }
        strip.onShowConversation = { [weak self] in self?.onShowConversation?() }
        crumbs.onCrumb = { [weak self] index, anchor in self?.showFolderMenu(crumb: index, from: anchor) }
        crumbs.onHeading = { [weak self] anchor in self?.showHeadingMenu(from: anchor) }
        crumbs.onMarkdownMode = { [weak self] mode in self?.setMarkdownMode(mode) }
        crumbs.onToggleWrap = { CodeLayout.toggleWrap() }
        crumbs.onChange = { [weak self] forward in self?.moveToChange(forward: forward) }
        crumbs.onUnfoldAll = { [weak self] all in self?.document.unfoldAll(all) }
        document.onDiffChanged = { [weak self] in self?.updateCrumbs() }
        NotificationCenter.default.addObserver(forName: .codeWrapChanged, object: nil, queue: .main) { [weak self] _ in
            self?.updateCrumbs()
        }

        document.onSelection = { [weak self] selection in
            guard let self else { return }
            let language = self.state.active.flatMap { DocumentKind.language(of: $0.name) }
            self.onStatus?(selection, language)
        }
        document.onScroll = { [weak self] in
            self?.updateHeadingPath()
            self?.scheduleSave()
        }
        document.onLink = { [weak self] url in self?.follow(url) ?? false }
        document.onOpenExternally = { [weak self] in
            guard let tab = self?.state.active else { return }
            NSWorkspace.shared.open(URL(fileURLWithPath: tab.path))
        }
        watcher.onChange = { [weak self] path in self?.fileChanged(path) }
        NotificationCenter.default.addObserver(forName: .claudeChangedFiles, object: nil, queue: .main) { [weak self] note in
            guard let self, let urls = note.object as? [URL] else { return }
            urls.forEach { self.fileChanged(ReaderPaths.normal($0.path), byClaude: true) }
            if self.state.active?.kind == .review { self.reloadActive() } // a review in front shows the new state
        }
    }

    // MARK: State

    var state: ReaderState {
        get { repo.flatMap { states[$0.id] } ?? ReaderState() }
        set {
            guard let repo else { return }
            states[repo.id] = newValue
        }
    }

    var hasTabs: Bool { !state.isEmpty }
    var active: ReaderTab? { state.active }
    var canGoBack: Bool { state.canGoBack }
    var canGoForward: Bool { state.canGoForward }
    var canReopen: Bool { state.canReopen }
    var tabCount: Int { state.tabs.count }

    /// Changes the tabs, remembering first where the tab in front was scrolled to, then shows the result.
    func mutate(_ change: (inout ReaderState) -> Void) {
        loadViewIfNeeded()
        var next = state
        if let loaded, loaded.id == next.active?.id { next.setTopLine(document.topLine) }
        change(&next)
        state = next
        scheduleSave()
        render()
    }

    /// Shows this repo's tabs. A repo seen for the first time gets its saved tabs back, without the files that
    /// have gone. Overview screens pass nil and leave the reader as it was.
    func show(repo: Repo?) {
        loadViewIfNeeded()
        guard let repo, repo.id != self.repo?.id else { return }
        if let loaded, loaded.id == state.active?.id { var current = state; current.setTopLine(document.topLine); state = current }
        saveNow()
        self.repo = repo
        if states[repo.id] == nil {
            var restored = restore(repo)
            restored.removeMissing { FileManager.default.fileExists(atPath: $0) }
            states[repo.id] = restored
        }
        render()
        restoreBackups(in: repo)
    }

    /// Opens a file or a diff in a repo (the repo whose tree the file is in). A file at some revision (`compare`) open
    /// already for another commit, branch or pull request is pointed at this one and loads again.
    func open(_ kind: ReaderTab.Kind, path: String, in repo: Repo, keep: Bool, line: Int? = nil, anchor: String? = nil, compare: DiffSubject? = nil,
              column: Int? = nil) {
        show(repo: workspace?.editorFolder ?? repo)
        if line != nil || anchor != nil { target = (ReaderTab.id(kind, path), line, anchor, column) }
        let wasActive = state.active?.id == ReaderTab.id(kind, path)
        if let compare, let index = state.index(of: kind, path: path), state.tabs[index].compare != compare { requested = nil }
        mutate { $0.open(kind, path: path, keep: keep, compare: compare) }
        // Already in front and loaded: the jump happens now rather than after a load.
        if wasActive, let loaded, loaded.id == ReaderTab.id(kind, path) { applyTarget() }
        if kind == .file { deleted.remove(path) }
    }

    // MARK: What Claude sees (initd's tools, `MainWindowController+InitdTools.swift`)

    /// A repo's tabs as Claude's `open_files` reports them. The cursor and selection only when this repo's editor is
    /// the one showing and the file in front is shown as text (a rendered page's lines are not the file's).
    func toolSnapshot(of repo: Repo) -> OpenFilesSnapshot {
        let inFront = self.repo?.id == repo.id
        let state = inFront ? self.state : states[repo.id] ?? restore(repo)
        var snapshot = OpenFilesSnapshot(tabs: state.tabs.map { tab in
            OpenFilesSnapshot.Tab(path: tab.path, kind: tab.kind.rawValue, preview: tab.isPreview,
                                  unsaved: tab.kind == .file && buffers[tab.path]?.isDirty == true, changedOnDisk: changed.contains(tab.id))
        }, front: state.active?.path, editorElsewhere: !inFront)
        if inFront, let tab = state.active, loaded?.id == tab.id, document.isCode {
            let text = document.textView.string as NSString
            let range = document.textView.selectedRange()
            let selection = TextSelection(in: text, location: range.location, length: range.length)
            snapshot.cursor = (selection.line, selection.column)
            if range.length > 0 { snapshot.selection = (selection.line...selection.endLine, text.substring(with: range)) }
        }
        return snapshot
    }

    /// The text of an open file with its unsaved edits, or nil when it has no buffer (it reads from disk).
    func openText(_ path: String) -> (text: String, unsaved: Bool)? {
        buffers[ReaderPaths.normal(path)].map { ($0.storage.string, $0.isDirty) }
    }

    /// Opens a file for Claude: behind the tab in front, with the changed dot so the user sees it is new, unless
    /// `show` (the user asked to see it). Returns false when it was open already.
    @discardableResult
    func openForClaude(_ path: String, in repo: Repo, line: Int?, show: Bool) -> Bool {
        let path = ReaderPaths.normal(path)
        let id = ReaderTab.id(.file, path)
        guard !show else {
            let wasOpen = state.index(of: .file, path: path) != nil && self.repo?.id == repo.id
            open(.file, path: path, in: repo, keep: true, line: line)
            return !wasOpen
        }
        if self.repo?.id == repo.id {
            var added = false
            if state.active?.id != id { changed.insert(id) }
            mutate { added = $0.openBehind(.file, path: path, topLine: line) }
            return added
        }
        var other = states[repo.id] ?? restore(repo)
        let added = other.openBehind(.file, path: path, topLine: line)
        states[repo.id] = other
        changed.insert(id)
        if let data = try? JSONEncoder().encode(other) { UserDefaults.standard.set(data, forKey: key(repo)) }
        return added
    }

    // MARK: Commands (menus and keys)

    func closeActive() { if let index = state.activeIndex { close { $0.close(index) } } }
    func closeAll() { close { $0.closeAll() } }
    func closeOthers() { if let index = state.activeIndex { close { $0.closeOthers(than: index) } } }
    func keepActive() { if let index = state.activeIndex { mutate { $0.keep(index) } } }
    func cycle(by step: Int) { mutate { $0.cycle(by: step) } }
    func moveActive(by step: Int) { mutate { $0.moveActive(by: step) } }
    func move(from source: Int, to destination: Int) { mutate { $0.move(from: source, to: destination) } }
    /// For the `tabdrag` launch action: a drag shown mid-way, without a mouse.
    func previewDrag(source: Int, gap: Int) { strip.previewDrag(source: source, gap: gap) }
    var activeTabIndex: Int? { state.activeIndex }
    func reopenClosed() { mutate { $0.reopenClosed() } }

    func goBack() { navigate { $0.goBack() } }
    func goForward() { navigate { $0.goForward() } }

    private func navigate(_ step: (inout ReaderState) -> ReaderLocation?) {
        var location: ReaderLocation?
        let before = state.active?.id
        mutate { location = step(&$0) }
        // Back within the same file: the tab does not reload, so scroll here.
        if let location, location.id == before, loaded?.id == location.id {
            document.scroll(toLine: location.line, placement: .top)
        }
    }

    var activeIsPreview: Bool { state.active?.isPreview ?? false }

    /// "About `src/cart.ts:4-7`: " when lines of code are selected in the reader and it has focus; else nil.
    func messagePrefix() -> String? {
        guard document.hasFocus, let tab = state.active, tab.kind == .file, let lines = document.selectedLines else { return nil }
        let where_ = lines.count == 1 ? "\(lines.lowerBound)" : "\(lines.lowerBound)-\(lines.upperBound)"
        return "About `\(relativePath(tab.path)):\(where_)`: "
    }

    // MARK: Showing

    private func render() {
        let current = state
        pruneBuffers()
        strip.update(current.tabs.map { item($0) }, active: current.activeIndex)
        // A review is its repo folder, not a file; a revision's file names commits, which never change.
        watcher.watch(current.tabs.filter(\.followsDisk).map(\.path))
        updateDiskBar()
        guard let tab = current.active else {
            loaded = nil
            requested = nil
            loadToken += 1
            crumbs.update(crumbs: [], headings: [], summary: nil, gitLetter: nil)
            onStatus?(nil, nil)
            onChange?()
            return
        }
        if requested != tab.id {
            load(tab, topLine: tab.topLine)
        } else {
            updateCrumbs()
        }
        onChange?()
    }

    /// Loads the tab in front, from the cache when its file has not changed since.
    private func load(_ tab: ReaderTab, topLine: Int?) {
        requested = tab.id
        loadToken += 1
        let token = loadToken
        if tab.kind == .file, let cached = cache[tab.id], cached.date == Self.modified(tab.path) {
            display(cached.document, for: tab, topLine: topLine)
            return
        }
        let root = documentRoot(for: tab)
        Task { @MainActor in
            let loaded = await self.loadDocument(tab, root: root)
            let result = loaded.document
            let date = Self.modified(tab.path)
            if tab.kind == .file, !result.isMissing { self.remember(tab.id, result, date: date) }
            self.finishColouring(loaded, for: tab, date: date)
            guard token == self.loadToken else { return }
            self.display(result, for: tab, topLine: topLine)
        }
    }

    /// Code shown plain while its colours were still being worked out: when they arrive, they go into the view if
    /// the tab is still in front with the same text, and into the cache either way, so coming back is instant.
    private func finishColouring(_ loaded: ReaderDocument.Loaded, for tab: ReaderTab, date: Date?) {
        guard let colours = loaded.colours else { return }
        Task { @MainActor in
            guard let coloured = await colours.value else { return }
            if let cached = self.cache[tab.id], cached.date == date { self.cache[tab.id] = (date, cached.document.coloured(coloured)) }
            guard let shown = self.loaded, shown.id == tab.id, self.requested == tab.id else { return }
            self.document.applyColours(coloured)
            self.loaded = (tab.id, shown.document.coloured(coloured))
        }
    }

    private func display(_ result: ReaderDocument, for tab: ReaderTab, topLine: Int?) {
        let wanted = target?.id == tab.id
        document.show(result, topLine: wanted ? 1 : topLine, buffer: editBuffer(for: tab, result))
        updateDiskBar()
        loaded = (tab.id, result)
        changed.remove(tab.id)
        seen[tab.path] = Self.modified(tab.path)
        if result.isMissing { deleted.insert(tab.path) } else { deleted.remove(tab.path) }
        lastHeadingPath = []
        if wanted { applyTarget() }
        strip.update(state.tabs.map { item($0) }, active: state.activeIndex)
        documentShown(result, for: tab) // the review's model, the gutter marks (ReaderViewController+Review.swift)
        updateCrumbs()
        if !document.isCode { onStatus?(nil, DocumentKind.language(of: tab.name)) }
    }

    /// Scrolls to the line or heading that came with the open, marks it, and leaves a step in the history.
    private func applyTarget() {
        guard let target, let loaded, target.id == loaded.id else { return }
        self.target = nil
        jump {
            if let anchor = target.anchor, let index = MarkdownOutline.index(ofAnchor: anchor, in: document.headings) {
                document.scroll(toHeading: index, mark: true)
            } else if let line = target.line, document.isProse {
                if let index = MarkdownOutline.index(containingLine: line, in: document.headings) { document.scroll(toHeading: index, mark: true) }
            } else if let line = target.line, document.isCode {
                document.scroll(toLine: line, placement: .third, mark: true)
                if let column = target.column { document.placeCaret(line: line, column: column) }
            }
        }
    }

    /// A move within the tab in front (to a line or a heading): a long one is a step in the history.
    private func jump(_ move: () -> Void) {
        var current = state
        if loaded?.id == current.active?.id { current.setTopLine(document.topLine) } // where we were
        move()
        current.jump(to: document.topLine)
        state = current
        scheduleSave()
        updateHeadingPath()
    }

    func updateCrumbs() {
        guard let tab = state.active else { return }
        let shown = loaded?.id == tab.id ? loaded?.document : nil
        var summary = shown?.summary
        var warning = false
        var help: String?
        // A changed file says how much changed since the last commit, and whether the latest turn touched it.
        if let changes = changeSummary(for: tab) {
            summary = [changes.text, summary].compactMap { $0 }.joined(separator: " · ")
            help = changes.help
        }
        // Instruction files show their length against the standard instead of a plain line count.
        if case .text(_, _, let lines, _, _, _) = shown, let gauge = InstructionGauge.text(fileName: tab.name, lines: lines) {
            summary = gauge
            warning = InstructionGauge.isOver(lines)
            help = InstructionGauge.help
        }
        // The letter is the file's state on disk now; a revision's diff is about something else, so it has none.
        let letter = tab.followsDisk ? gitLetter?(tab.path) : nil
        let headings = document.isMarkdown ? lastHeadingPath : []
        // A diff says how much it changes in its own bar.
        if case .diff(let diff)? = shown { summary = diff.summary }
        // A review is the whole repo and a pull request is not a file: no path to show.
        let path = tab.kind == .review || tab.kind == .pullRequest || tab.kind == .transcript ? [] : ReaderPaths.crumbs(for: tab.path, root: rootPath)
        // The path is shown here, at the top of the file, where the eye already is; the status bar only keeps it for
        // the line's blame and no longer draws it.
        onPath?(path)
        crumbs.update(crumbs: path, headings: headings, summary: summary, gitLetter: letter, warning: warning, help: help)
        var controls = BreadcrumbBar.Controls()
        if shown != nil {
            if document.isMarkdown { controls.markdownMode = MarkdownMode.current }
            if let diff = document.diff, diff.layout != nil, let position = document.diffPosition {
                controls.diff = .init(position: position, canPrevious: document.canMoveToChange(forward: false),
                                      canNext: document.canMoveToChange(forward: true),
                                      allUnfolded: diff.hasFolds || diff.allUnfolded ? diff.allUnfolded : nil, wraps: CodeLayout.wrapsCode)
            } else if document.followsWrapSetting {
                controls.wraps = CodeLayout.wrapsCode
            }
        }
        if tab.kind == .review, let repo = gitRepo {
            let request = reviews[repo.id]
            controls.reviewScope = request?.scope ?? .uncommitted
            controls.turnAvailable = request?.record != nil
        }
        crumbs.update(controls: controls)
    }

    // MARK: Views of the document

    /// True while the document in front follows View ▸ Word Wrap (code and diffs).
    var canToggleWrap: Bool { loaded?.id == state.active?.id && document.followsWrapSetting }
    /// True while a markdown file is in front.
    var showsMarkdown: Bool { loaded?.id == state.active?.id && document.isMarkdown }

    /// Go ▸ Next Change (F7) and Previous Change (⇧F7) in the diff in front, or through a file's changes against the
    /// last commit with their peek (ReaderViewController+Hunks.swift).
    func canMoveToChange(forward: Bool) -> Bool {
        loaded?.id == state.active?.id && (document.canMoveToChange(forward: forward) || canMoveToHunk)
    }

    func moveToChange(forward: Bool) {
        guard canMoveToChange(forward: forward) else { return }
        if document.diff == nil, canMoveToHunk { return moveToHunk(forward: forward) }
        document.moveToChange(forward: forward)
    }

    /// Preview | Source for the markdown file in front. With unsaved edits, the Preview shows the edited text.
    func setMarkdownMode(_ mode: MarkdownMode) {
        guard showsMarkdown else { return }
        if mode == .preview, let tab = state.active, let buffer = buffers[tab.path], buffer.isDirty {
            let text = buffer.storage.string
            let root = documentRoot(for: tab)
            Task { @MainActor in
                let rendered = await ReaderDocument.markdown(text, file: URL(fileURLWithPath: tab.path), root: root)
                guard self.state.active?.id == tab.id, self.showsMarkdown else { return }
                self.document.setMarkdownMode(mode, rendered: rendered)
                self.lastHeadingPath = []
                self.updateHeadingPath()
                self.updateCrumbs()
            }
            return
        }
        document.setMarkdownMode(mode)
        lastHeadingPath = []
        updateHeadingPath()
        updateCrumbs()
    }

    /// After edits to a markdown file's Source, its headings (and the breadcrumb's) follow, a moment later.
    func headingsEdited() {
        guard document.isMarkdown else { return }
        headingWork?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.document.refreshHeadings()
            self.lastHeadingPath = []
            self.updateHeadingPath()
        }
        headingWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3, execute: work)
    }

    /// The breadcrumb follows the reading: the heading at the top of a markdown document.
    private func updateHeadingPath() {
        guard document.isMarkdown else { return }
        let path = MarkdownOutline.path(at: document.topCharacter, headings: document.headings, offsets: document.headingOffsets).map(\.title)
        guard path != lastHeadingPath else { return }
        lastHeadingPath = path
        updateCrumbs()
    }

    /// The git letters may change after a refresh of the changes list.
    func refreshDecorations() {
        updateCrumbs()
        updateConflictBar()
    }

    private func item(_ tab: ReaderTab) -> TabStripItem {
        if tab.kind == .review {
            let scope = reviews[tab.path]?.scope ?? .uncommitted
            return TabStripItem(id: tab.id, title: "Review", suffix: scope.title.lowercased(), tooltip: "What changed: \(scope.title.lowercased())",
                                symbol: "checklist", isPreview: false, changed: false, deleted: false)
        }
        if tab.kind == .pullRequest {
            let id = ReaderPaths.pullRequestID(tab.path)
            return TabStripItem(id: tab.id, title: tab.name, suffix: nil, tooltip: pullRequestTitle?(id) ?? "Pull request \(id)",
                                symbol: "arrow.triangle.pull", isPreview: tab.isPreview, changed: false, deleted: false)
        }
        if tab.kind == .merge {
            return TabStripItem(id: tab.id, title: tab.name, suffix: "merge", tooltip: ReaderPaths.display(tab.path, root: rootPath) + " · resolving conflicts",
                                symbol: "arrow.triangle.merge", isPreview: false, changed: false, deleted: false)
        }
        if tab.kind == .transcript {
            let title = transcriptTitle?(tab.path) ?? "Session"
            return TabStripItem(id: tab.id, title: title, suffix: "read-only", tooltip: title + " · another app's session, read-only",
                                symbol: "eye", isPreview: tab.isPreview, changed: false, deleted: false)
        }
        // Every diff takes its words from its subject; a working-tree diff's subject is the file against HEAD.
        let subject = tab.kind == .compare ? tab.compare : tab.kind == .diff ? DiffSubject(.workingTree, file: tab.name) : nil
        if tab.kind == .compare {
            let symbol: String
            switch subject?.sides {
            case .pullRequest?: symbol = "arrow.triangle.pull"
            case .refs?: symbol = "arrow.triangle.branch"
            case .session?: symbol = "bubble.left"
            case .local?: symbol = "clock.arrow.circlepath"
            default: symbol = "smallcircle.filled.circle"
            }
            return TabStripItem(id: tab.id, title: tab.name, suffix: subject?.label ?? "diff",
                                tooltip: ReaderPaths.display(tab.path, root: rootPath) + " · " + (subject?.detail ?? "an earlier version's changes"),
                                symbol: symbol, isPreview: tab.isPreview, changed: false, deleted: false)
        }
        let symbol = tab.kind == .diff ? "plusminus" : DocumentKind.of(tab.name) == .image ? "photo" : "doc"
        return TabStripItem(
            id: tab.id, title: tab.name, suffix: subject?.label ?? state.disambiguation(for: tab),
            tooltip: ReaderPaths.display(tab.path, root: rootPath) + (subject.map { " · " + $0.detail } ?? ""),
            symbol: symbol, isPreview: tab.isPreview, changed: changed.contains(tab.id), deleted: tab.kind == .file && deleted.contains(tab.path),
            unsaved: tab.kind == .file && buffers[tab.path]?.isDirty == true,
            historyURL: URL(fileURLWithPath: tab.path)
        )
    }

    /// The tab strip again: a dot came or went.
    func refreshTabs() {
        strip.update(state.tabs.map { item($0) }, active: state.activeIndex)
    }

    /// Every file tab's path, in every repo's tabs.
    var openFilePaths: Set<String> {
        Set(states.values.flatMap { $0.tabs.filter { $0.kind == .file }.map(\.path) })
    }

    /// Forgets that a tab's file was read: its next load comes from disk.
    func forgetLoaded(_ path: String) {
        cache[ReaderTab.id(.file, path)] = nil
        seen[path] = Self.modified(path)
    }

    // MARK: Files changing on disk

    /// A watched file changed (or Claude says it did). The tab in front reloads where it is; others get the dot.
    /// A file with unsaved edits is never reloaded over them: the bar asks (`diskChanged`).
    func fileChanged(_ path: String, byClaude: Bool = false) {
        let hadBuffer = buffers[path] != nil
        if !diskChanged(path) { return }
        let date = Self.modified(path)
        // Reading a file, or git looking at it, can raise an event without a change: compare with what was shown.
        if !byClaude, let date, seen[path] == date { return }
        // Local history: with a buffer, `diskChanged` kept it, knowing what the file was before.
        if !hadBuffer { LocalHistoryRecorder.shared.recordDisk(path, LocalAction(kind: .outside), before: nil) }
        cache[ReaderTab.id(.file, path)] = nil
        let exists = FileManager.default.fileExists(atPath: path)
        if exists { deleted.remove(path) } else { deleted.insert(path) }
        for (repoID, tabs) in states.mapValues(\.tabs) {
            for tab in tabs where tab.path == path {
                if repoID == repo?.id, tab.id == state.active?.id, tab.id == requested {
                    reload(tab)
                } else {
                    changed.insert(tab.id)
                }
            }
        }
        strip.update(state.tabs.map { item($0) }, active: state.activeIndex)
    }

    func reload(_ tab: ReaderTab) {
        loadToken += 1
        let token = loadToken
        let root = documentRoot(for: tab)
        Task { @MainActor in
            let loaded = await self.loadDocument(tab, root: root)
            let result = loaded.document
            guard token == self.loadToken, self.requested == tab.id else { return }
            let date = Self.modified(tab.path)
            if tab.kind == .file, !result.isMissing { self.remember(tab.id, result, date: date) }
            self.document.show(result, topLine: nil, buffer: self.editBuffer(for: tab, result)) // keep the place
            self.updateDiskBar()
            self.loaded = (tab.id, result)
            self.finishColouring(loaded, for: tab, date: date)
            self.seen[tab.path] = Self.modified(tab.path)
            if result.isMissing { self.deleted.insert(tab.path) } else { self.deleted.remove(tab.path) }
            self.strip.update(self.state.tabs.map { self.item($0) }, active: self.state.activeIndex)
            self.documentShown(result, for: tab)
            self.updateCrumbs()
            self.updateHeadingPath()
        }
    }

    /// Loads the tab in front again where it is: after a hunk was reverted, or the review's scope changed.
    func reloadActive() {
        guard let tab = state.active, tab.id == requested else { return }
        reload(tab)
    }

    private func remember(_ id: String, _ result: ReaderDocument, date: Date?) {
        cache[id] = (date, result)
        cacheOrder.removeAll { $0 == id }
        cacheOrder.append(id)
        while cacheOrder.count > Self.cacheLimit { cache[cacheOrder.removeFirst()] = nil }
    }

    private static func modified(_ path: String) -> Date? {
        (try? URL(fileURLWithPath: path).resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate
    }

    // MARK: Links

    /// Relative links open in the reader (as a preview, at their heading); `#heading` scrolls here; a local server
    /// opens in the side browser; other web and mail links go to the default app (`ReaderLink` has the rules).
    func follow(_ url: URL) -> Bool {
        if let link = ReviewDocument.Link(url) {
            followReview(link)
            return true
        }
        guard let tab = state.active,
              let link = ReaderLink.resolve(url, document: tab.path, exists: { FileManager.default.fileExists(atPath: $0) })
        else { return false }
        switch link {
        case .anchor(let anchor):
            guard let index = MarkdownOutline.index(ofAnchor: anchor, in: document.headings) else {
                crumbs.showNote("No heading called \(anchor)")
                return true
            }
            jump { document.scroll(toHeading: index, mark: true) }
        case .file(let path, let anchor):
            var info: [String: Any] = [:]
            // `#L12`, from a code span such as `src/api.ts:12`, is a line rather than a heading.
            if let anchor, anchor.hasPrefix("L"), let line = Int(anchor.dropFirst()) { info["line"] = line }
            else if let anchor { info["anchor"] = anchor }
            NotificationCenter.default.post(name: .openFile, object: URL(fileURLWithPath: ReaderPaths.normal(path)), userInfo: info)
        case .browser(let address):
            guard let onLocalLink else { return false }
            onLocalLink(address)
        case .external(let address):
            NSWorkspace.shared.open(address)
        case .missing(let written):
            crumbs.showNote("Link target not found: \(written)")
        }
        return true
    }

    // MARK: Menus

    private func menu(forTab index: Int) -> NSMenu? {
        guard state.tabs.indices.contains(index) else { return nil }
        let tab = state.tabs[index]
        let menu = NSMenu()
        menu.autoenablesItems = false
        func add(_ title: String, enabled: Bool = true, _ perform: @escaping () -> Void) {
            let item = menu.addItem(withTitle: title, action: #selector(MenuAction.perform(_:)), keyEquivalent: "")
            let action = MenuAction(perform)
            item.target = action
            item.representedObject = action
            item.isEnabled = enabled
        }
        add("Close") { [weak self] in self?.close { $0.close(index) } }
        add("Close Others", enabled: state.tabs.count > 1) { [weak self] in self?.close { $0.closeOthers(than: index) } }
        add("Close Tabs to the Right", enabled: index < state.tabs.count - 1) { [weak self] in self?.close { $0.closeToTheRight(of: index) } }
        add("Keep Open", enabled: tab.isPreview) { [weak self] in self?.mutate { $0.keep(index) } }
        if tab.kind == .pullRequest || tab.kind == .transcript { return menu } // not a file of the repo: nothing to copy or reveal
        menu.addItem(.separator())
        add("Copy Path") { Self.copy(tab.path) }
        add("Copy Relative Path") { [weak self] in Self.copy(self?.relativePath(tab.path) ?? tab.path) }
        add("Reveal in Files") { NotificationCenter.default.post(name: .revealInFiles, object: URL(fileURLWithPath: tab.path)) }
        add("Reveal in Finder") { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: tab.path)]) }
        add("Show History") { NotificationCenter.default.post(name: .showFileHistory, object: URL(fileURLWithPath: tab.path)) }
        menu.addItem(.separator())
        add("Ask Claude About This File") { [weak self] in self?.onAsk?("About `\(self?.relativePath(tab.path) ?? tab.name)`: ") }
        return menu
    }

    private func askAboutActive() {
        guard let tab = state.active else { return }
        onAsk?(messagePrefix() ?? "About `\(relativePath(tab.path))`: ")
    }

    func relativePath(_ path: String) -> String {
        rootPath.flatMap { ReaderPaths.relative(path, to: $0) } ?? (path as NSString).lastPathComponent
    }

    private static func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    /// A segment of the breadcrumb lists its folder: folders first (each opens as a submenu), then files.
    private func showFolderMenu(crumb index: Int, from anchor: NSView) {
        guard let menu = folderMenu(crumb: index) else { return }
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: anchor.isFlipped ? anchor.bounds.maxY : 0), in: anchor)
    }

    /// The menu for a segment of the open file's path: the files of that folder, the open one ticked.
    func folderMenu(crumb index: Int) -> NSMenu? {
        guard let tab = state.active else { return nil }
        let all = ReaderPaths.crumbs(for: tab.path, root: rootPath)
        guard all.indices.contains(index) else { return nil }
        let crumb = all[index]
        let folder = crumb.isFile ? (crumb.path as NSString).deletingLastPathComponent : crumb.path
        return FolderMenu(folder: URL(fileURLWithPath: folder), current: tab.path)
    }

    /// The headings of the markdown document, indented by level; choosing one scrolls to it.
    private func showHeadingMenu(from anchor: NSView) {
        let menu = NSMenu()
        for (index, heading) in document.headings.enumerated() where document.headingOffsets.indices.contains(index) && document.headingOffsets[index] != nil {
            let action = MenuAction { [weak self] in
                guard let self else { return }
                self.jump { self.document.scroll(toHeading: index, mark: true) }
            }
            let item = menu.addItem(withTitle: heading.title, action: #selector(MenuAction.perform(_:)), keyEquivalent: "")
            item.target = action
            item.representedObject = action
            item.indentationLevel = heading.level - 1
            item.state = lastHeadingPath.last == heading.title ? .on : .off
        }
        guard !menu.items.isEmpty else { return }
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: anchor.isFlipped ? anchor.bounds.maxY : 0), in: anchor)
    }

    // MARK: Saving

    private func scheduleSave() {
        saveWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.saveNow() }
        saveWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.saveDelay, execute: work)
    }

    /// Saved soon after each change, not only at quit: scripts end the app without asking it to quit.
    private static let saveDelay: TimeInterval = 0.4

    func saveNow() {
        saveWork?.cancel()
        guard let repo, var current = states[repo.id] else { return }
        if let loaded, loaded.id == current.active?.id { current.setTopLine(document.topLine) }
        states[repo.id] = current
        if let data = try? JSONEncoder().encode(current) { UserDefaults.standard.set(data, forKey: key(repo)) }
    }

    private func key(_ repo: Repo) -> String { stateKeyPrefix + repo.id }

    private func restore(_ repo: Repo) -> ReaderState {
        guard let data = UserDefaults.standard.data(forKey: key(repo)), var state = try? JSONDecoder().decode(ReaderState.self, from: data) else { return ReaderState() }
        state.removeTranscripts()
        return state
    }

    // MARK: Conversation chip

    /// Shown at the end of the tab strip while the conversation is out of view; nil hides it.
    var chip: ConversationChip? {
        get { strip.chip }
        set { loadViewIfNeeded(); strip.chip = newValue }
    }
}

/// A closure as a menu item's target.
final class MenuAction: NSObject {
    private let action: () -> Void
    init(_ action: @escaping () -> Void) { self.action = action }
    @objc func perform(_ sender: Any?) { action() }
}

/// A folder's entries as a menu: folders first, then files, alphabetical; folders open as submenus listed when
/// they open. Skips what the file tree skips (unless the tree shows everything).
private final class FolderMenu: NSMenu, NSMenuDelegate {
    private let folder: URL
    private let current: String?

    /// The same folders the file tree leaves out.
    private static let skipped: Set<String> = [".git", "node_modules", ".venv", "venv", "__pycache__", "build", "dist", "DerivedData", ".DS_Store", ".next", "target"]

    private var filled = false

    /// A submenu is listed only when it opens, so a deep tree is never walked ahead of time.
    init(folder: URL, current: String?, now: Bool = true) {
        self.folder = folder
        self.current = current
        super.init(title: folder.lastPathComponent)
        delegate = self
        if now {
            fill()
        } else {
            let placeholder = NSMenuItem(title: "…", action: nil, keyEquivalent: "")
            placeholder.isEnabled = false
            addItem(placeholder)
        }
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError("not used") }

    func menuNeedsUpdate(_ menu: NSMenu) {
        if !filled { fill() }
    }

    private func fill() {
        filled = true
        removeAllItems()
        let showAll = UserDefaults.standard.bool(forKey: "showIgnoredFiles")
        let entries = ((try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.isDirectoryKey])) ?? [])
            .filter { showAll || !Self.skipped.contains($0.lastPathComponent) }
            .map { ($0, (try? $0.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? false) }
            .sorted { ($0.1 ? 0 : 1, $0.0.lastPathComponent.lowercased()) < ($1.1 ? 0 : 1, $1.0.lastPathComponent.lowercased()) }
        for (url, isFolder) in entries {
            let item = NSMenuItem(title: url.lastPathComponent, action: nil, keyEquivalent: "")
            item.image = NSImage(systemSymbolName: isFolder ? "folder" : "doc", accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: IconSize.status, weight: .regular))
            if isFolder {
                item.submenu = FolderMenu(folder: url, current: current, now: false)
            } else {
                let action = MenuAction { NotificationCenter.default.post(name: .openFile, object: url) }
                item.action = #selector(MenuAction.perform(_:))
                item.target = action
                item.representedObject = action
                item.state = ReaderPaths.normal(url.path) == current ? .on : .off
            }
            addItem(item)
        }
        if items.isEmpty {
            let empty = NSMenuItem(title: "Empty folder", action: nil, keyEquivalent: "")
            empty.isEnabled = false
            addItem(empty)
        }
    }
}
