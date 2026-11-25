import AppKit

/// What a conversation is about: a repo, or one read-only branch of it that belongs to someone else.
struct ChatTarget {
    let repo: Repo
    var readOnlyRef: String?
    var author: String?
    /// The user's home repo, when there is one: its house rules are given to the session.
    var home: URL?

    var id: String { repo.id + "@" + (readOnlyRef ?? "") }
    var isReadOnly: Bool { readOnlyRef != nil }
    var title: String { readOnlyRef ?? repo.name }
}

/// One conversation per target. Each owns its text storage and its `claude` process, so a session
/// keeps streaming while you look elsewhere and is simply there when you come back.
final class Conversation {
    let target: ChatTarget
    let storage = NSTextStorage()
    let session: ClaudeSession
    var isRunning = false
    var pending: ClaudeSession.Permission?
    var alwaysAllow = Set<String>()
    var textBlockStart: Int?
    /// The folded line that stands for a run of consecutive steps.
    var stepRange: NSRange?
    var stepCount = 0
    /// True for one turn started by the Push or Pull Request button: pushing is allowed without a prompt.
    var remoteGranted = false
    /// File name of the house rules this session was started with, if any.
    private(set) var houseRules: String?

    init(target: ChatTarget) {
        self.target = target
        var arguments: [String] = []
        var system: [String] = []
        if let home = target.home {
            if home != target.repo.url { arguments += ["--add-dir", home.path] }
            if let rules = HouseRules.load(from: home) {
                houseRules = rules.name
                system.append("These are the user's house rules, from their home repo at \(home.path). Follow them in every repo:\n\n\(rules.text)")
            }
            system += HomeRepo.sessionInstructions(home: home, repo: target.repo.name)
        }
        if let ref = target.readOnlyRef {
            arguments += ["--disallowedTools", "Edit", "Write", "NotebookEdit"]
            system.append(
                "The user is viewing the branch \(ref) read-only; it belongs to \(target.author ?? "a colleague"). "
                    + "Inspect it with git commands that take a ref (git log, git show, git diff main...\(ref)). "
                    + "Never check it out, modify files, commit or push."
            )
        }
        if !target.isReadOnly { system.append(GitPolicy.instruction) }
        if !system.isEmpty { arguments += ["--append-system-prompt", system.joined(separator: "\n\n")] }
        session = ClaudeSession(directory: target.repo.url, extraArguments: arguments)
    }
}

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
    private let composer = ComposerView()
    private let sendButton = NSButton()
    private let emptyLabel = NSTextField(labelWithString: "")

    private let permissionBar = NSStackView()
    private let permissionLabel = NSTextField(labelWithString: "")
    private let alwaysButton = NSButton(title: "", target: nil, action: nil)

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

        // Permission prompt: what Claude wants on the left; Deny, then Allow as the default on the right.
        permissionLabel.lineBreakMode = .byTruncatingMiddle
        permissionLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        permissionLabel.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let deny = NSButton(title: "Deny", target: self, action: #selector(denyPermission(_:)))
        alwaysButton.target = self
        alwaysButton.action = #selector(alwaysAllowPermission(_:))
        // ⌘↩ rather than plain Return: a prompt can appear mid-typing, and a stray Return must not approve it.
        let allow = NSButton(title: "Allow  ⌘↩", target: self, action: #selector(allowPermission(_:)))
        allow.keyEquivalent = "\r"
        allow.keyEquivalentModifierMask = [.command]
        allow.bezelColor = Theme.accent
        for button in [deny, alwaysButton, allow] {
            button.bezelStyle = .rounded
            button.setContentCompressionResistancePriority(.required, for: .horizontal)
        }
        permissionBar.setViews([permissionLabel], in: .leading)
        permissionBar.setViews([deny, alwaysButton, allow], in: .trailing)
        permissionBar.orientation = .horizontal
        permissionBar.spacing = 8
        permissionBar.isHidden = true

        let inputRow = NSStackView(views: [composer, sendButton])
        inputRow.orientation = .horizontal
        inputRow.alignment = .bottom
        inputRow.spacing = 8

        let bottom = NSStackView(views: [permissionBar, inputRow])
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
            permissionBar.widthAnchor.constraint(equalTo: bottom.widthAnchor),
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
        old.session.terminate()
        forget(old)
        conversations[old.target.id] = nil
        current = nil
        show(old.target)
        onActivity?()
        focusComposer()
    }

    func stop() {
        guard let conversation = current, conversation.isRunning else { return }
        if let pending = conversation.pending {
            conversation.session.respond(to: pending, allow: false)
            conversation.pending = nil
        }
        conversation.session.interrupt()
    }

    func terminateAll() {
        conversations.values.forEach(save)
        conversations.values.forEach { $0.session.terminate() }
    }

    // MARK: Sending

    @objc private func sendOrStop(_ sender: Any?) {
        if current?.isRunning == true {
            stop()
        } else {
            let text = composer.text
            composer.text = ""
            send(text)
        }
    }

    /// `remote` marks a turn the user started with the Push or Pull Request button.
    func send(_ text: String, remote: Bool = false) {
        guard let conversation = current else { return }
        let prompt = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !prompt.isEmpty else { return }
        guard !conversation.isRunning else {
            composer.text = text // keep what was typed; one turn at a time for now
            return
        }
        append(prompt + "\n", ChatStyle.prompt, to: conversation, forceScroll: true)
        conversation.remoteGranted = remote
        conversation.isRunning = true
        conversation.session.send(prompt)
        stateChanged(conversation)
    }

    private func handle(_ event: ClaudeSession.Event, in conversation: Conversation) {
        switch event {
        case .textStart:
            conversation.textBlockStart = conversation.storage.length

        case .text(let text):
            if conversation.textBlockStart == nil { conversation.textBlockStart = conversation.storage.length }
            append(text, ChatStyle.body, to: conversation)

        case .blockEnd:
            guard let start = conversation.textBlockStart else { return }
            conversation.textBlockStart = nil
            let range = NSRange(location: start, length: conversation.storage.length - start)
            let raw = conversation.storage.attributedSubstring(from: range).string
            conversation.storage.replaceCharacters(in: range, with: ChatStyle.markdown(raw))
            append("\n", ChatStyle.body, to: conversation)

        case .tool(let description):
            // Summaries first: a run of steps stays one line that counts up, instead of a growing log.
            let storage = conversation.storage
            if let range = conversation.stepRange, NSMaxRange(range) == storage.length {
                conversation.stepCount += 1
                let line = "→ \(conversation.stepCount) steps · \(description)\n"
                storage.replaceCharacters(in: range, with: NSAttributedString(string: line, attributes: ChatStyle.step))
                conversation.stepRange = NSRange(location: range.location, length: (line as NSString).length)
            } else {
                conversation.stepCount = 1
                let line = "→ " + description + "\n"
                let start = storage.length
                append(line, ChatStyle.step, to: conversation)
                conversation.stepRange = NSRange(location: start, length: (line as NSString).length)
            }

        case .permission(let permission):
            if conversation.target.isReadOnly {
                conversation.session.respond(to: permission, allow: false)
            } else if permission.tool == "Bash", let command = permission.input["command"] as? String, GitPolicy.autoAllows(command, remote: conversation.remoteGranted) {
                // Commits are Claude's job and never wait for a click; pushes only in a turn the user started with a button.
                conversation.session.respond(to: permission, allow: true)
            } else if conversation.alwaysAllow.contains(permission.tool) {
                conversation.session.respond(to: permission, allow: true)
            } else {
                conversation.pending = permission
                stateChanged(conversation)
                onAttention?("\(conversation.target.repo.name) needs you", "Claude wants to use \(permission.tool): \(permission.detail)", conversation.target.id, true)
            }

        case .permissionWithdrawn(let id):
            guard conversation.pending?.id == id else { return }
            conversation.pending = nil
            stateChanged(conversation)

        case .turnDone(let isError, let message):
            finish(conversation, error: isError ? (message ?? "Something went wrong.") : nil)
            if !isError { onAttention?("\(conversation.target.repo.name) is done", lastLine(of: conversation), conversation.target.id, false) }

        case .exited(let message):
            if conversation.isRunning || message != nil { finish(conversation, error: message) }
        }
    }

    private func finish(_ conversation: Conversation, error: String?) {
        conversation.remoteGranted = false
        conversation.isRunning = false
        conversation.pending = nil
        conversation.textBlockStart = nil
        if let error { append(error + "\n", ChatStyle.error, to: conversation) }
        stateChanged(conversation)
        save(conversation)
    }

    private func lastLine(of conversation: Conversation) -> String {
        let text = conversation.storage.string.trimmingCharacters(in: .whitespacesAndNewlines)
        return String((text.components(separatedBy: "\n").last ?? "").prefix(140))
    }

    // MARK: Permission prompt

    @objc private func allowPermission(_ sender: Any?) { answer(allow: true) }
    @objc private func denyPermission(_ sender: Any?) { answer(allow: false) }

    @objc private func alwaysAllowPermission(_ sender: Any?) {
        if let conversation = current, let tool = conversation.pending?.tool { conversation.alwaysAllow.insert(tool) }
        answer(allow: true)
    }

    /// Also used by notification buttons, which answer without bringing the window forward.
    func answer(allow: Bool, conversationID: String? = nil) {
        let conversation = conversationID.flatMap { conversations[$0] } ?? current
        guard let conversation, let pending = conversation.pending else { return }
        conversation.session.respond(to: pending, allow: allow)
        conversation.pending = nil
        if !allow { append("Declined: \(pending.tool)\n", ChatStyle.note, to: conversation) }
        stateChanged(conversation)
    }

    // MARK: Keeping conversations between launches

    /// Each conversation is stored as rich text plus the id of its Claude session, so reopening the app
    /// shows the history and the next message continues the same session.
    private static let storeFolder: URL = {
        let folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("initd/conversations")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }()

    private func storeURL(_ target: ChatTarget, _ suffix: String) -> URL {
        // A short stable name derived from the repo path and branch.
        var hash: UInt64 = 5381
        for byte in target.id.utf8 { hash = hash &* 33 &+ UInt64(byte) }
        return Self.storeFolder.appendingPathComponent("\(target.repo.name)-\(String(hash, radix: 16)).\(suffix)")
    }

    private func save(_ conversation: Conversation) {
        let storage = conversation.storage
        let range = NSRange(location: 0, length: storage.length)
        guard storage.length > 0, let data = storage.rtf(from: range, documentAttributes: [:]) else { return }
        try? data.write(to: storeURL(conversation.target, "rtf"), options: .atomic)
        if let id = conversation.session.sessionID {
            try? id.write(to: storeURL(conversation.target, "session"), atomically: true, encoding: .utf8)
        }
    }

    private func restore(_ conversation: Conversation) -> Bool {
        guard let data = try? Data(contentsOf: storeURL(conversation.target, "rtf")),
              let text = NSAttributedString(rtf: data, documentAttributes: nil), text.length > 0
        else { return false }
        // RTF stores plain colours; put the theme's own back so the transcript follows light and dark.
        let restored = NSMutableAttributedString(attributedString: text)
        let whole = NSRange(location: 0, length: restored.length)
        for attribute in [NSAttributedString.Key.foregroundColor, .backgroundColor] {
            restored.enumerateAttribute(attribute, in: whole) { value, range, _ in
                if let color = value as? NSColor { restored.addAttribute(attribute, value: Theme.rethemed(color, fill: attribute == .backgroundColor), range: range) }
            }
        }
        conversation.storage.setAttributedString(restored)
        if let id = try? String(contentsOf: storeURL(conversation.target, "session"), encoding: .utf8), !id.isEmpty {
            conversation.session.resume(id.trimmingCharacters(in: .whitespacesAndNewlines))
        }
        return true
    }

    private func forget(_ conversation: Conversation) {
        for suffix in ["rtf", "session"] { try? FileManager.default.removeItem(at: storeURL(conversation.target, suffix)) }
    }

    // MARK: Previews (launch options, for checking the UI without a model call)

    func previewPermission() {
        guard let conversation = current else { return }
        append("Run the build and tell me if it passes.\n", ChatStyle.prompt, to: conversation)
        conversation.isRunning = true
        conversation.pending = ClaudeSession.Permission(id: "preview", tool: "Bash", detail: "npm run build", input: [:])
        stateChanged(conversation)
    }

    func previewComposer(_ text: String) {
        composer.text = text.replacingOccurrences(of: "\\n", with: "\n")
    }

    func previewSteps() {
        guard let conversation = current else { return }
        append("Find out why the auth test is flaky.\n", ChatStyle.prompt, to: conversation)
        for step in ["Read · session_test.go", "Grep · time.Sleep", "Read · session.go", "Bash · go test ./auth -count=30"] { handle(.tool(step), in: conversation) }
        handle(.text("The test compares token expiry against the real clock, so a slow machine tips it over."), in: conversation)
        handle(.blockEnd, in: conversation)
        save(conversation)
    }

    // MARK: Text

    /// Adds a block of text that is not part of the conversation with Claude, e.g. run output.
    func appendNote(_ string: String, monospaced: Bool = false) {
        guard let conversation = current else { return }
        append(string + "\n", monospaced ? ChatStyle.step : ChatStyle.note, to: conversation, forceScroll: true)
    }

    private func append(_ string: String, _ attributes: [NSAttributedString.Key: Any], to conversation: Conversation, forceScroll: Bool = false) {
        let visible = conversation === current
        let pinned = visible && (forceScroll || isScrolledToEnd)
        conversation.storage.append(NSAttributedString(string: string, attributes: attributes))
        if visible { emptyLabel.isHidden = true }
        if pinned { textView.scrollToEndOfDocument(nil) }
    }

    /// True when the reader is at the bottom; streaming only follows along in that case.
    private var isScrolledToEnd: Bool {
        scrollView.contentView.bounds.maxY >= textView.frame.height - 60
    }

    private func stateChanged(_ conversation: Conversation) {
        if conversation === current { refresh() }
        onActivity?()
    }

    private func refresh() {
        let running = current?.isRunning ?? false
        let symbol = running ? "stop.circle.fill" : "arrow.up.circle.fill"
        sendButton.image = NSImage(systemSymbolName: symbol, accessibilityDescription: running ? "Stop" : "Send")
        composer.isEnabled = current != nil
        sendButton.isEnabled = current != nil

        if let pending = current?.pending {
            let text = NSMutableAttributedString(string: "Claude wants to use ", attributes: [.font: NSFont.systemFont(ofSize: 13), .foregroundColor: Theme.text])
            text.append(NSAttributedString(string: pending.tool, attributes: [.font: NSFont.systemFont(ofSize: 13, weight: .semibold), .foregroundColor: Theme.strong]))
            if !pending.detail.isEmpty {
                text.append(NSAttributedString(string: "  " + pending.detail, attributes: [.font: NSFont.monospacedSystemFont(ofSize: 12, weight: .regular), .foregroundColor: Theme.muted]))
            }
            permissionLabel.attributedStringValue = text
            permissionLabel.toolTip = pending.detail
            alwaysButton.title = "Always Allow \(pending.tool)"
            permissionBar.isHidden = false
        } else {
            permissionBar.isHidden = true
        }

        if let current {
            composer.placeholder = current.pending != nil ? "Answer above to continue…" : running ? "Claude is working…" : (current.target.isReadOnly ? "Ask about this branch…" : "Message Claude…")
            emptyLabel.stringValue = "Ask Claude about \(current.target.repo.name)"
            emptyLabel.isHidden = current.storage.length > 0
            let waiting = current.pending != nil
            onStatus?(waiting ? "Waiting for you" : running ? "Claude is working…" : (current.target.readOnlyRef.map { "\($0) · read-only" } ?? ""))
        } else {
            composer.placeholder = "Message Claude…"
            emptyLabel.stringValue = "Choose a repo to start"
            emptyLabel.isHidden = false
            onStatus?("")
        }
    }
}
