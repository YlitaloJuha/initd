import AppKit
import SwiftUI

/// The conversation pane: the transcript, the bottom stack (prompt card, composer) and the conversations behind it.
/// Self-contained: a host only adds its view and wires the callbacks below.
/// Split by concern so separate work does not collide:
///   ChatViewController.swift              views, switching conversations, appending text, refresh
///   ChatViewController+Transcript.swift   the conversation as rows: one per entry, in a table (TranscriptRows.swift)
///   ChatViewController+Stream.swift       CLI events into the transcript; steps, retries, end of a turn
///   ChatViewController+Permissions.swift  tool requests: the rules that answer at once, and the prompts that wait
///   ChatViewController+Sending.swift      composer: sending a message, stopping a turn
///   ChatViewController+Store.swift        keeping conversations between launches
///   ChatViewController+History.swift      new conversation (⌘N) archives; earlier conversations reopen
///   ChatViewController+Previews.swift     states for launch options and screenshots
final class ChatViewController: NSViewController, NSTextViewDelegate {
    /// Short text for the window subtitle: what Claude is doing, or empty when idle on your own branch.
    var onStatus: ((String) -> Void)?
    /// Called whenever any conversation starts, stops or begins waiting.
    var onActivity: (() -> Void)?
    /// Something needs the user: (title, body, conversation id, is a permission request).
    var onAttention: ((String, String, String, Bool) -> Void)?

    private(set) var conversations: [String: Conversation] = [:]
    private(set) var current: Conversation? {
        didSet { if sessions.currentID != current?.target.id { sessions.currentID = current?.target.id } }
    }
    /// Every session, saved and draft: what the session tabs and their menu list.
    let sessions = SessionIndex(fresh: ChatViewController.startsFresh)

    let scrollView = TranscriptScrollView()
    let table = TranscriptTableView()
    /// Selection, Copy and Find across the rows.
    let selector = TranscriptSelector()
    /// True while row heights are being settled, which itself scrolls.
    var settlingRows = false
    let composer = ComposerView()
    /// Internal, not private: sending plays its motion on it (ChatViewController+Sending.swift).
    let sendButton = SendButton(target: nil, action: nil)

    /// What a conversation with no turns shows instead of a blank pane.
    private let emptyModel = EmptyConversationModel()
    private lazy var emptyView = NSHostingView(rootView: EmptyConversationView(model: emptyModel))

    /// The text column's width at the last layout; rows are measured again when it changes.
    private var laidOutColumn: CGFloat = 0
    /// The transcript's visible height at the last layout, and whether it followed the end at the last scroll, so a
    /// change of height (the working line coming and going) keeps the end in view when it was.
    private var pinnedHeight: CGFloat = 0
    private var wasPinned = true
    /// Whether sessions saved before costs were kept have had theirs worked out this launch (+Store).
    var costsBackfilled = false
    /// "Working for 24 s · Running make test" above the composer while the turn in front runs (+Working).
    let workingLine = WorkingLineView()
    var workingTimer: Timer?

    /// The composer's border sits `blockPadH` outside the text column, so its text can start on the column's edge.
    private static let bottomWidth = Metric.readingWidth + 2 * Metric.blockPadH

    var runningCount: Int { conversations.values.filter { $0.isRunning && $0.pending == nil }.count }
    var waitingCount: Int { conversations.values.filter { $0.pending != nil }.count }

    // MARK: View

    override func loadView() {
        let root = FlatView(Theme.background)

        table.dataSource = self
        table.delegate = self
        scrollView.documentView = table
        table.selector = selector
        selector.attach(table: table, scrollView: scrollView)
        selector.rowCount = { [weak self] in self?.current?.transcript.entries.count ?? 0 }
        selector.shownText = { [weak self] row in
            guard let self, let conversation = self.current else { return "" }
            return self.shownText(row, in: conversation)
        }
        selector.settle = { [weak self] in self?.settleRowHeights() }
        // Rows coming into view get their real heights before they are drawn.
        scrollView.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: scrollView.contentView, queue: .main) { [weak self] _ in
            guard let self else { return }
            self.settleRowHeights()
            // A scroll (not the view changing height) says whether the conversation follows its end.
            if self.scrollView.contentView.bounds.height == self.pinnedHeight { self.wasPinned = self.isScrolledToEnd }
        }
        scrollView.drawsBackground = true
        scrollView.backgroundColor = Theme.background
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        // Room above the first row, and under the last one when scrolled to the end, so the turn's footer and its
        // card never sit against (or, while the newest text is still being laid out, under) the composer.
        scrollView.automaticallyAdjustsContentInsets = false
        scrollView.contentInsets = NSEdgeInsets(top: Space.x3, left: 0, bottom: Space.xl, right: 0)
        scrollView.roomAbove = Space.x3

        composer.onSend = { [weak self] text in self?.send(text) }

        sendButton.target = self
        sendButton.action = #selector(sendOrStop(_:))
        composer.setSendButton(sendButton)

        emptyModel.onSuggestion = { [weak self] text in
            self?.composer.text = text
            self?.focusComposer()
        }
        emptyModel.onOpen = { [weak self] path in
            (self?.view.window?.windowController as? MainWindowController)?.openInReader(.file, path: path, keep: false)
        }

        emptyModel.onReopen = { [weak self] item in self?.reopen(item) }

        composer.onPlanFirstChange = { [weak self] on in
            guard let self, let conversation = self.current else { return }
            conversation.planFirst = on
            self.refresh()
        }

        // The send button sits inside the composer, at the end of its control row.
        let inputRow = NSStackView(views: [composer])
        inputRow.orientation = .horizontal
        inputRow.alignment = .bottom

        let bottom = NSStackView(views: [workingLine, inputRow])
        bottom.orientation = .vertical
        bottom.alignment = .leading
        bottom.spacing = 10
        bottom.setCustomSpacing(Space.m, after: workingLine)

        // ⌘↩ and ⌥⌘↩ answer a permission, question or plan waiting in the conversation, wherever focus is.
        let keys = PermissionKeys(frame: .zero)
        keys.handle = { [weak self] event in self?.permissionKey(event) ?? false }
        // Number keys and Return pick and send a waiting question's answers when focus is in the conversation.
        selector.onKey = { [weak self] event in self?.queryKey(event) ?? false }
        root.addSubview(keys)

        // The panel takes the transcript's frame; its own content must not size the pane.
        emptyView.sizingOptions = []
        for v in [scrollView, bottom, emptyView] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        let preferredWidth = bottom.widthAnchor.constraint(equalToConstant: Self.bottomWidth)
        preferredWidth.priority = .defaultHigh
        NSLayoutConstraint.activate([
            scrollView.topAnchor.constraint(equalTo: root.topAnchor),
            scrollView.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottom.topAnchor, constant: -Space.l),
            bottom.centerXAnchor.constraint(equalTo: root.centerXAnchor),
            bottom.leadingAnchor.constraint(greaterThanOrEqualTo: root.leadingAnchor, constant: Metric.readingMinSide),
            preferredWidth,
            bottom.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -Space.l),
            workingLine.widthAnchor.constraint(equalTo: bottom.widthAnchor),
            inputRow.widthAnchor.constraint(equalTo: bottom.widthAnchor),
            emptyView.topAnchor.constraint(equalTo: scrollView.topAnchor),
            emptyView.bottomAnchor.constraint(equalTo: scrollView.bottomAnchor),
            emptyView.leadingAnchor.constraint(equalTo: scrollView.leadingAnchor),
            emptyView.trailingAnchor.constraint(equalTo: scrollView.trailingAnchor),
        ])
        view = root
        refresh()
    }

    /// Rows keep their text in a readable column, centred (`TranscriptColumn`). When the column's width changes,
    /// every row is measured again; wider than the reading width, the column stays the same and nothing is.
    override func viewDidLayout() {
        super.viewDidLayout()
        let column = TranscriptColumn.textWidth(for: scrollView.contentView.bounds.width)
        if column != laidOutColumn {
            let pinned = isScrolledToEnd
            let anchor = topRowAnchor()
            laidOutColumn = column
            // Every height is estimated again for the new width; the rows in view are measured right away.
            table.noteHeightOfRows(withIndexesChanged: IndexSet(integersIn: 0..<table.numberOfRows))
            if pinned { scrollToEnd() } else { scrollBack(to: anchor) }
            settleRowHeights()
            if pinned { scrollToEnd() }
        }
        // The working line appearing (or the composer growing) takes room from the bottom of the transcript; the
        // view keeps its top where it was, so the end would slide under them. Followed the end before: still does.
        let height = scrollView.contentView.bounds.height
        if height != pinnedHeight {
            pinnedHeight = height
            if wasPinned {
                scrollToEnd()
                revealLiveQuery()
            }
        }
    }

    // MARK: Switching

    /// Nothing to show: no repo is picked.
    func showNothing() {
        loadViewIfNeeded()
        current?.unsentText = composer.text
        composer.text = ""
        current = nil
        selector.reset()
        table.reloadData()
        refresh()
    }

    /// Brings a session forward, making its conversation (and restoring what it said) the first time.
    func show(session record: SessionRecord, repo: Repo) {
        loadViewIfNeeded()
        if current?.target.id == record.id {
            refresh() // the repo may have changed branch underneath the same conversation
            return
        }
        let conversation = conversations[record.id] ?? makeConversation(ChatTarget(repo: repo, session: record), record: record)
        current?.unsentText = composer.text
        current = conversation
        composer.text = conversation.unsentText
        conversation.lastShown = Date()
        selector.reset()
        table.reloadData()
        view.layoutSubtreeIfNeeded()
        scrollToEnd()
        settleRowHeights()
        scrollToEnd()
        refresh()
        emptyModel.loadFacts(for: conversation.target.repo)
        endIdleProcesses()
    }

    /// Ends the agent processes of idle sessions shown least recently, beyond `SessionOrder.idleProcessLimit`. The
    /// session stays; its next message resumes it.
    private func endIdleProcesses() {
        let idle = conversations.values.filter { $0 !== current && $0.session.isLaunched && !$0.isRunning && $0.pendingAnswer == nil }
        for id in SessionOrder.idleToEnd(idle.map { ($0.target.id, $0.lastShown) }) {
            conversations[id]?.session.terminate()
        }
    }

    /// The session a repo shows when it is picked: the one in front if it is this repo's own, else the repo's most
    /// recently used one, else a new draft.
    func showRepo(_ repo: Repo) {
        if let current, current.target.repo.id == repo.id, !current.target.isReadOnly {
            refresh()
            return
        }
        show(session: SessionOrder.latest(sessions.records, repo: repo.id) ?? draft(in: repo), repo: repo)
    }

    /// The session about someone else's branch, read-only: the latest one, else a new draft.
    func showReadOnly(_ repo: Repo, ref: String, author: String?) {
        let existing = sessions.records.filter { $0.repo == repo.id && !$0.archived && $0.readOnlyRef == ref }
            .sorted(by: SessionOrder.newestFirst).first
        show(session: existing ?? draft(in: repo, readOnly: (ref, author)), repo: repo)
    }

    /// The repo's empty session, if one waits already, else a new one. Drafts are not written until a message is sent.
    func draft(in repo: Repo, readOnly: (ref: String, author: String?)? = nil) -> SessionRecord {
        if let waiting = sessions.records.first(where: { $0.repo == repo.id && $0.isEmpty && !$0.archived && $0.readOnlyRef == readOnly?.ref }) {
            return waiting
        }
        let record = SessionRecord(repo: repo.id, agent: ChatProvider.preferred.rawValue, readOnlyRef: readOnly?.ref, author: readOnly?.author)
        sessions.update(record)
        return record
    }

    func target(for id: String) -> ChatTarget? {
        conversations[id]?.target
    }

    private func makeConversation(_ target: ChatTarget, record: SessionRecord) -> Conversation {
        let conversation = Conversation(target: target, record: record)
        conversations[target.id] = conversation
        conversation.onRecordChange = { [weak self] conversation in self?.sessions.update(conversation.record) }
        conversation.session.onEvent = { [weak self, weak conversation] event in
            guard let self, let conversation else { return }
            self.handle(event, in: conversation)
        }
        // The read-only notice shows in the empty conversation, and goes into the transcript
        // above the first message (`startTurn`).
        _ = restore(conversation)
        // Split off and not yet started: its first launch takes a copy of the parent's Claude session.
        if record.cliSessionID == nil, let parent = record.forkFrom { conversation.session.resume(parent, fork: true) }
        return conversation
    }

    /// The text currently selected in the conversation, if any, across rows.
    var selectedText: String {
        selector.selectedText.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    func focusComposer() {
        composer.focus()
    }

    /// Lets go of a conversation whose process has ended (ChatViewController+History.swift); the next `show` of its
    /// target makes a new one.
    func drop(_ conversation: Conversation) {
        conversation.council?.cancel()
        conversations[conversation.target.id] = nil
        if current === conversation { current = nil }
    }

    func terminateAll() {
        for conversation in conversations.values { conversation.council?.cancel() }
        conversations.values.forEach(save)
        for conversation in conversations.values where conversation.provider == .codex { conversation.session.terminate() }
        ClaudeSession.terminateAll(conversations.values.compactMap { $0.session as? ClaudeSession })
    }

    // MARK: Text

    /// Adds a block of text that is not part of the conversation with Claude, e.g. run output.
    func appendNote(_ string: String, monospaced: Bool = false) {
        guard let conversation = current else { return }
        appendNote(string, monospaced: monospaced, to: conversation)
    }

    /// The same, in a conversation that may not be the one in front.
    func appendNote(_ string: String, monospaced: Bool = false, to conversation: Conversation) {
        let entry: TranscriptEntry = monospaced ? .output(text: string) : .note(kind: NoteKind.classify(string), text: string)
        add(entry, to: conversation, forceScroll: conversation === current)
    }

    func append(_ string: String, _ attributes: [NSAttributedString.Key: Any], to conversation: Conversation, forceScroll: Bool = false) {
        append(NSAttributedString(string: string, attributes: attributes), to: conversation, forceScroll: forceScroll)
    }

    /// Text styled with a `ChatStyle` becomes the matching transcript entry (`addStyled`).
    func append(_ text: NSAttributedString, to conversation: Conversation, forceScroll: Bool = false) {
        addStyled(text, to: conversation, forceScroll: forceScroll)
    }

    /// True when the reader is at the bottom; streaming only follows along in that case.
    var isScrolledToEnd: Bool {
        let clip = scrollView.contentView
        return clip.bounds.maxY >= table.frame.height + scrollView.contentInsets.bottom - Metric.pinnedSlack
    }

    /// Shows the end of the conversation, without animation.
    func scrollToEnd() {
        let clip = scrollView.contentView
        let end = clip.constrainBoundsRect(NSRect(origin: NSPoint(x: 0, y: table.frame.height + clip.bounds.height), size: clip.bounds.size))
        guard clip.bounds.origin.y != end.origin.y else { return }
        clip.scroll(to: NSPoint(x: 0, y: end.origin.y))
        scrollView.reflectScrolledClipView(clip)
    }

    /// Scrolls the least that shows the whole row; a row taller than the view shows its top.
    func reveal(_ row: Int) {
        guard row >= 0, row < table.numberOfRows else { return }
        let clip = scrollView.contentView
        let insets = scrollView.contentInsets
        let rect = table.rect(ofRow: row)
        let room = clip.bounds.height - insets.top - insets.bottom
        var y = clip.bounds.minY
        if rect.height > room || rect.minY < y + insets.top {
            y = rect.minY - insets.top
        } else if rect.maxY > clip.bounds.maxY - insets.bottom {
            y = rect.maxY + insets.bottom - clip.bounds.height
        }
        let target = clip.constrainBoundsRect(NSRect(origin: NSPoint(x: 0, y: y), size: clip.bounds.size))
        guard abs(clip.bounds.minY - target.minY) >= 0.5 else { return }
        clip.scroll(to: NSPoint(x: 0, y: target.minY))
        scrollView.reflectScrolledClipView(clip)
    }

    func stateChanged(_ conversation: Conversation) {
        if conversation === current { refresh() }
        onActivity?()
    }

    /// The empty-conversation panel shows while the conversation has nothing in it at all.
    func updateEmptyState() {
        guard let current else {
            emptyModel.state = .noRepo
            emptyView.isHidden = false
            return
        }
        let empty = current.transcript.entries.isEmpty
        emptyView.isHidden = !empty
        guard empty else { return }
        emptyModel.onProviders = { [weak self] in self?.showProviders() }
        emptyModel.show(current, notes: introNotes(current))
        let earlier = earlierConversations
        if emptyModel.earlier != earlier { emptyModel.earlier = earlier }
    }

    func refresh() {
        refreshGuidance()
        let running = current?.isRunning ?? false
        sendButton.isStop = running
        composer.isEnabled = current != nil
        sendButton.isEnabled = current != nil

        // Permissions, questions and plans wait in the conversation itself, as rows.
        let query = current?.pendingAnswer.flatMap { $0.isPermission ? nil : $0 }
        refreshQueue() // a row's action follows whether Claude is working
        // Nothing to plan in a read-only conversation, and nothing to toggle while a card waits for an answer.
        composer.planFirstAvailable = current.map { !$0.target.isReadOnly && $0.pendingAnswer == nil } ?? false
        composer.planFirst = current?.planFirst ?? false

        updateEmptyState()
        updateWorkingLine()
        if let current {
            let idle = current.target.isReadOnly ? "Ask about this branch…"
                : current.planFirst ? "Describe what \(current.provider.name) should plan…" : "Message \(current.provider.name)…"
            let answer: String? = switch query?.kind {
            case .plan: "Say what should change to keep planning…"
            case .question: "Pick above, or answer in your own words…"
            default: nil
            }
            composer.placeholder = answer ?? (running ? "Queue a message for \(current.provider.name)…" : idle)
            let working = current.stopRequested ? "Stopping…" : (current.activity ?? "\(current.provider.name) is working…")
            onStatus?(current.pendingAnswer?.waitingText ?? (running ? working : (current.target.readOnlyRef.map { "\($0) · read-only" } ?? "")))
        } else {
            composer.placeholder = "Message…"
            onStatus?("")
        }
    }

    // MARK: Row text views

    func textView(_ textView: NSTextView, clickedOnLink link: Any, at charIndex: Int) -> Bool {
        openLink(link, in: textView, at: charIndex)
    }

    func textView(_ view: NSTextView, menu: NSMenu, for event: NSEvent, at charIndex: Int) -> NSMenu? {
        transcriptMenu(menu)
    }
}
