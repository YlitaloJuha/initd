import AppKit

/// The conversation pane: the transcript, the bottom stack (prompt card, composer) and the conversations behind it.
/// Split by concern so separate work does not collide:
///   ChatViewController.swift              views, switching conversations, appending text, refresh
///   ChatViewController+Stream.swift       CLI events into the transcript; steps, retries, end of a turn
///   ChatViewController+Permissions.swift  tool requests: the rules that answer at once, and the prompts that wait
///   ChatViewController+Sending.swift      composer: sending a message, stopping a turn
///   ChatViewController+Store.swift        keeping conversations between launches
///   ChatViewController+Previews.swift     states for launch options and screenshots
final class ChatViewController: NSViewController {
    /// Short text for the window subtitle: what Claude is doing, or empty when idle on your own branch.
    var onStatus: ((String) -> Void)?
    /// Called whenever any conversation starts, stops or begins waiting.
    var onActivity: (() -> Void)?
    /// Something needs the user: (title, body, conversation id, is a permission request).
    var onAttention: ((String, String, String, Bool) -> Void)?

    private(set) var conversations: [String: Conversation] = [:]
    private(set) var current: Conversation?
    private let placeholderStorage = NSTextStorage()

    private let scrollView = NSTextView.scrollableTextView()
    private var textView: NSTextView { scrollView.documentView as! NSTextView }
    let composer = ComposerView()
    private let sendButton = NSButton()
    private let emptyLabel = NSTextField(labelWithString: "")

    /// The permission, question or plan card above the composer.
    private let answerCard = AnswerCard()

    private static let columnWidth: CGFloat = 700

    var runningCount: Int { conversations.values.filter { $0.isRunning && $0.pending == nil }.count }
    var waitingCount: Int { conversations.values.filter { $0.pending != nil }.count }

    // MARK: View

    override func loadView() {
        let root = FlatView(Theme.background)

        textView.isEditable = false
        textView.isSelectable = true
        textView.isRichText = true
        textView.usesFindBar = true
        textView.isIncrementalSearchingEnabled = true
        textView.drawsBackground = true
        textView.backgroundColor = Theme.background
        textView.textContainerInset = NSSize(width: 28, height: 24)
        textView.linkTextAttributes = [.foregroundColor: NSColor.linkColor, .cursor: NSCursor.pointingHand]
        scrollView.drawsBackground = true
        scrollView.backgroundColor = Theme.background
        scrollView.hasVerticalScroller = true

        composer.onSend = { [weak self] text in self?.send(text) }

        sendButton.isBordered = false
        sendButton.imageScaling = .scaleProportionallyUpOrDown
        sendButton.contentTintColor = Theme.accent
        sendButton.target = self
        sendButton.action = #selector(sendOrStop(_:))

        emptyLabel.alignment = .center
        emptyLabel.textColor = Theme.faint
        emptyLabel.font = .systemFont(ofSize: 15)

        answerCard.onAction = { [weak self] action in self?.perform(action) }
        composer.onPlanFirstChange = { [weak self] on in
            guard let self, let conversation = self.current else { return }
            conversation.planFirst = on
            self.refresh()
        }

        let inputRow = NSStackView(views: [composer, sendButton])
        inputRow.orientation = .horizontal
        inputRow.alignment = .bottom
        inputRow.spacing = 8

        let bottom = NSStackView(views: [answerCard, inputRow])
        bottom.orientation = .vertical
        bottom.alignment = .leading
        bottom.spacing = 10

        for v in [scrollView, bottom, emptyLabel] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        let preferredWidth = bottom.widthAnchor.constraint(equalToConstant: Self.columnWidth)
        preferredWidth.priority = .defaultHigh
        NSLayoutConstraint.activate([
            scrollView.topAnchor.constraint(equalTo: root.topAnchor),
            scrollView.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottom.topAnchor, constant: -10),
            bottom.centerXAnchor.constraint(equalTo: root.centerXAnchor),
            bottom.leadingAnchor.constraint(greaterThanOrEqualTo: root.leadingAnchor, constant: 28),
            preferredWidth,
            bottom.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -14),
            answerCard.widthAnchor.constraint(equalTo: bottom.widthAnchor),
            // A tall card (several questions) scrolls inside itself rather than pushing the transcript away.
            answerCard.heightAnchor.constraint(lessThanOrEqualTo: root.heightAnchor, multiplier: 0.6),
            inputRow.widthAnchor.constraint(equalTo: bottom.widthAnchor),
            sendButton.widthAnchor.constraint(equalToConstant: 26),
            sendButton.heightAnchor.constraint(equalToConstant: 36),
            emptyLabel.centerXAnchor.constraint(equalTo: root.centerXAnchor),
            emptyLabel.centerYAnchor.constraint(equalTo: scrollView.centerYAnchor),
        ])
        view = root
        refresh()
    }

    /// Keeps the text in a readable column, centred, however wide the pane is.
    override func viewDidLayout() {
        super.viewDidLayout()
        let inset = max(28, floor((scrollView.contentSize.width - Self.columnWidth) / 2))
        if textView.textContainerInset.width != inset {
            textView.textContainerInset = NSSize(width: inset, height: 24)
        }
    }

    // MARK: Switching

    func show(_ target: ChatTarget?) {
        loadViewIfNeeded()
        guard let target else {
            current = nil
            textView.layoutManager?.replaceTextStorage(placeholderStorage)
            refresh()
            return
        }
        if current?.target.id == target.id {
            refresh() // the repo may have changed branch underneath the same conversation
            return
        }
        let conversation = conversations[target.id] ?? makeConversation(target)
        current = conversation
        textView.layoutManager?.replaceTextStorage(conversation.storage)
        textView.scrollToEndOfDocument(nil)
        refresh()
    }

    func target(for id: String) -> ChatTarget? {
        conversations[id]?.target
    }

    private func makeConversation(_ target: ChatTarget) -> Conversation {
        let conversation = Conversation(target: target)
        conversations[target.id] = conversation
        conversation.session.onEvent = { [weak self, weak conversation] event in
            guard let self, let conversation else { return }
            self.handle(event, in: conversation)
        }
        if restore(conversation) { return conversation }
        if let rules = conversation.houseRules, let home = target.home {
            append("House rules: \(home.lastPathComponent)/\(rules)\n", ChatStyle.note, to: conversation)
        }
        if let ref = target.readOnlyRef {
            let who = target.author.map { " by \($0)" } ?? ""
            append("Read-only · \(ref)\(who). Ask anything about it; nothing here can change it.\n", ChatStyle.note, to: conversation)
        }
        return conversation
    }

    /// The text currently selected in the conversation, if any.
    var selectedText: String {
        (textView.string as NSString).substring(with: textView.selectedRange()).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    func focusComposer() {
        composer.focus()
    }

    func newSession() {
        guard let old = current else { return }
        old.session.terminate() // interrupts a running turn first, so Claude Code ends it cleanly
        forget(old)
        conversations[old.target.id] = nil
        current = nil
        show(old.target)
        onActivity?()
        focusComposer()
    }

    func terminateAll() {
        conversations.values.forEach(save)
        ClaudeSession.terminateAll(conversations.values.map(\.session))
    }

    // MARK: Text

    /// Adds a block of text that is not part of the conversation with Claude, e.g. run output.
    func appendNote(_ string: String, monospaced: Bool = false) {
        guard let conversation = current else { return }
        append(string + "\n", monospaced ? ChatStyle.step : ChatStyle.note, to: conversation, forceScroll: true)
    }

    func append(_ string: String, _ attributes: [NSAttributedString.Key: Any], to conversation: Conversation, forceScroll: Bool = false) {
        append(NSAttributedString(string: string, attributes: attributes), to: conversation, forceScroll: forceScroll)
    }

    func append(_ text: NSAttributedString, to conversation: Conversation, forceScroll: Bool = false) {
        let visible = conversation === current
        let pinned = visible && (forceScroll || isScrolledToEnd)
        conversation.storage.append(text)
        if visible { emptyLabel.isHidden = true }
        if pinned { textView.scrollToEndOfDocument(nil) }
    }

    /// True when the reader is at the bottom; streaming only follows along in that case.
    private var isScrolledToEnd: Bool {
        scrollView.contentView.bounds.maxY >= textView.frame.height - 60
    }

    func stateChanged(_ conversation: Conversation) {
        if conversation === current { refresh() }
        onActivity?()
    }

    func refresh() {
        let running = current?.isRunning ?? false
        let symbol = running ? "stop.circle.fill" : "arrow.up.circle.fill"
        sendButton.image = NSImage(systemSymbolName: symbol, accessibilityDescription: running ? "Stop" : "Send")
        composer.isEnabled = current != nil
        sendButton.isEnabled = current != nil

        answerCard.show(current?.pendingAnswer, root: current?.target.repo.url.path)
        // Nothing to plan in a read-only conversation, and nothing to toggle while a card waits for an answer.
        composer.planFirstAvailable = current.map { !$0.target.isReadOnly && $0.pendingAnswer == nil } ?? false
        composer.planFirst = current?.planFirst ?? false

        if let current {
            let idle = current.target.isReadOnly ? "Ask about this branch…"
                : current.planFirst ? "Plan first: Claude plans, then asks before changing anything…" : "Message Claude…"
            composer.placeholder = current.pendingAnswer != nil ? "Answer above to continue…" : running ? "Claude is working…" : idle
            emptyLabel.stringValue = "Ask Claude about \(current.target.repo.name)"
            emptyLabel.isHidden = current.storage.length > 0
            let working = current.stopRequested ? "Stopping…" : (current.activity ?? "Claude is working…")
            onStatus?(current.pendingAnswer?.waitingText ?? (running ? working : (current.target.readOnlyRef.map { "\($0) · read-only" } ?? "")))
        } else {
            composer.placeholder = "Message Claude…"
            emptyLabel.stringValue = "Choose a repo to start"
            emptyLabel.isHidden = false
            onStatus?("")
        }
    }
}
