import AppKit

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

    private let permissionBar = PermissionBar()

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

        permissionBar.onAllow = { [weak self] in self?.answer(allow: true) }
        permissionBar.onDeny = { [weak self] in self?.answer(allow: false) }
        permissionBar.onAlwaysAllow = { [weak self] in self?.alwaysAllowPending() }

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
        old.session.terminate() // interrupts a running turn first, so Claude Code ends it cleanly
        forget(old)
        conversations[old.target.id] = nil
        current = nil
        show(old.target)
        onActivity?()
        focusComposer()
    }

    func stop() {
        guard let conversation = current, conversation.isRunning else { return }
        conversation.stopRequested = true
        if let pending = conversation.pending {
            conversation.session.deny(pending, message: "The user stopped this turn.")
            conversation.pending = nil
        }
        conversation.session.interrupt()
        stateChanged(conversation)
    }

    func terminateAll() {
        conversations.values.forEach(save)
        ClaudeSession.terminateAll(conversations.values.map(\.session))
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
        conversation.stopRequested = false
        conversation.lastCLIMessage = nil
        conversation.activity = nil
        if let uuid = conversation.session.send(prompt) { conversation.prompts.append(SentPrompt(uuid: uuid, text: prompt)) }
        stateChanged(conversation)
    }

    private func handle(_ event: ClaudeSession.Event, in conversation: Conversation) {
        switch event {
        case .stream(let event):
            handle(event, in: conversation)

        case .resumeFailed:
            forgetSession(of: conversation)
            append(
                "Couldn't continue the earlier Claude session (Claude Code keeps them for 30 days). "
                    + "This message starts a new one; the transcript above stays for reference.\n",
                ChatStyle.note, to: conversation
            )

        case .exited(let message):
            if conversation.isRunning || message != nil { finish(conversation, error: message) }
        }
    }

    private func handle(_ event: StreamEvent, in conversation: Conversation) {
        switch event {
        case .initialized(let info):
            conversation.sessionInfo = info

        case .conversationReset:
            conversation.contextTokens = nil
            append("Context cleared. Claude starts fresh from here; the transcript above stays for reference.\n", ChatStyle.note, to: conversation)

        case .status(let update):
            if let mode = update.permissionMode { conversation.sessionInfo?.permissionMode = mode }
            setActivity(update.status == "compacting" ? "Compacting…" : nil, in: conversation)

        case .thinkingProgress:
            // The thinking text itself is not sent; its token count is the sign of progress.
            setActivity("Thinking…", in: conversation)

        case .thinking:
            break // nothing to show until the CLI sends thinking text

        case .textStart:
            setActivity(nil, in: conversation)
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

        case .cliMessage(let text, let isError):
            conversation.lastCLIMessage = text
            append(text + "\n", isError ? ChatStyle.error : ChatStyle.body, to: conversation)

        case .commandOutput(let text):
            appendOutput(text, to: conversation)

        case .toolStarted(let call):
            setActivity(nil, in: conversation)
            addStep(StreamText.describe(call), in: conversation)

        case .toolFinished(let outcome):
            if outcome.isError { stepFailed(in: conversation) }

        case .usage(let usage):
            conversation.contextTokens = usage.contextTokens

        case .task, .controlRequest, .controlResponse, .commandLifecycle:
            break // the session answers control requests; tasks show through their tool calls

        case .permissionRequest(let request):
            permissionRequested(request, in: conversation)

        case .permissionWithdrawn(let id):
            guard conversation.pending?.requestID == id else { return }
            conversation.pending = nil
            stateChanged(conversation)

        case .permissionDenied(let denial):
            addStep("Blocked · \(denial.toolName)" + (denial.reason.map { " · \($0)" } ?? ""), in: conversation)

        case .retrying(let info):
            showRetry(StreamText.retry(info), in: conversation)

        case .compacted(let compaction):
            if let after = compaction.postTokens { conversation.contextTokens = after }
            append(StreamText.compaction(compaction) + "\n", ChatStyle.note, to: conversation)

        case .notification(let text, _):
            append(text + "\n", ChatStyle.note, to: conversation)

        case .rateLimit(let limit):
            conversation.rateLimit = limit

        case .userEcho(let uuid, let text):
            conversation.confirmPrompt(uuid: uuid, text: text)

        case .turnDone(let result):
            turnDone(result, in: conversation)

        case .unknown(let type, let subtype):
            conversation.unknownLines += 1
            #if DEBUG
            NSLog("initd: unknown stream line %@ %@", type, subtype ?? "")
            #endif
        }
    }

    private func turnDone(_ result: TurnResult, in conversation: Conversation) {
        conversation.lastResult = result
        if let tokens = result.contextTokens { conversation.contextTokens = tokens }
        var error: String?
        if result.isInterrupted || (conversation.stopRequested && result.isError) {
            append("Stopped.\n", ChatStyle.note, to: conversation)
        } else if let message = result.errorMessage, message != conversation.lastCLIMessage {
            error = message
        }
        finish(conversation, error: error)
        if !result.isError && result.localCommand == nil {
            onAttention?("\(conversation.target.repo.name) is done", lastLine(of: conversation), conversation.target.id, false)
        }
    }

    private func finish(_ conversation: Conversation, error: String?) {
        conversation.remoteGranted = false
        conversation.isRunning = false
        conversation.pending = nil
        conversation.textBlockStart = nil
        conversation.stopRequested = false
        conversation.activity = nil
        conversation.retryRange = nil
        if let error { append(error + "\n", ChatStyle.error, to: conversation) }
        stateChanged(conversation)
        save(conversation)
    }

    private func lastLine(of conversation: Conversation) -> String {
        let text = conversation.storage.string.trimmingCharacters(in: .whitespacesAndNewlines)
        return String((text.components(separatedBy: "\n").last ?? "").prefix(140))
    }

    private func setActivity(_ activity: String?, in conversation: Conversation) {
        guard conversation.activity != activity else { return }
        conversation.activity = activity
        if conversation === current { refresh() }
    }

    // MARK: Steps, retries and command output

    /// Summaries first: a run of steps stays one line that counts up, instead of a growing log.
    private func addStep(_ description: String, in conversation: Conversation) {
        if let range = conversation.stepRange, NSMaxRange(range) == conversation.storage.length {
            conversation.stepCount += 1
        } else {
            conversation.stepRange = nil
            conversation.stepCount = 1
            conversation.stepFailures = 0
        }
        conversation.latestStep = description
        drawSteps(in: conversation)
    }

    /// A failed step is counted on the line it belongs to, while that line is still the last thing shown.
    private func stepFailed(in conversation: Conversation) {
        guard let range = conversation.stepRange, NSMaxRange(range) == conversation.storage.length else { return }
        conversation.stepFailures += 1
        drawSteps(in: conversation)
    }

    private func drawSteps(in conversation: Conversation) {
        let line = StreamText.steps(count: conversation.stepCount, failures: conversation.stepFailures, latest: conversation.latestStep) + "\n"
        conversation.stepRange = replaceLast(conversation.stepRange, with: line, ChatStyle.step, in: conversation)
    }

    /// One line that changes in place while the CLI retries, instead of a line per attempt.
    private func showRetry(_ text: String, in conversation: Conversation) {
        conversation.retryRange = replaceLast(conversation.retryRange, with: text + "\n", ChatStyle.note, in: conversation)
    }

    /// Replaces the line at `range` when it is still the end of the conversation, otherwise adds a new one.
    /// Returns where the line now is.
    private func replaceLast(_ range: NSRange?, with line: String, _ attributes: [NSAttributedString.Key: Any], in conversation: Conversation) -> NSRange {
        let storage = conversation.storage
        if let range, NSMaxRange(range) == storage.length {
            storage.replaceCharacters(in: range, with: NSAttributedString(string: line, attributes: attributes))
            return NSRange(location: range.location, length: (line as NSString).length)
        }
        let start = storage.length
        append(line, attributes, to: conversation)
        return NSRange(location: start, length: (line as NSString).length)
    }

    /// A slash command's output: the muted note in the code font, its lines kept together as one block.
    private func appendOutput(_ text: String, to conversation: Conversation) {
        let lines = text.components(separatedBy: "\n")
        let font = NSFontManager.shared.convert(ChatStyle.codeFont, toSize: 12)
        let block = NSMutableAttributedString()
        for (index, line) in lines.enumerated() {
            let paragraph = NSMutableParagraphStyle()
            paragraph.paragraphSpacingBefore = index == 0 ? 4 : 0
            paragraph.paragraphSpacing = index == lines.count - 1 ? 8 : 0
            paragraph.lineSpacing = 2
            block.append(NSAttributedString(string: line + "\n", attributes: [.font: font, .foregroundColor: Theme.muted, .paragraphStyle: paragraph]))
        }
        append(block, to: conversation)
    }

    // MARK: Permission prompt

    private static let questionRefusal = "initd cannot show AskUserQuestion to the user yet, so nobody saw the question and nothing was chosen. "
        + "Ask it in plain text in your reply instead, then wait for the user's answer."
    private static let planRefusal = "initd cannot show a plan for approval yet, so the user has not seen or approved this plan. "
        + "Set the plan out in your reply instead, then wait for the user to say whether to go ahead."

    private func permissionRequested(_ request: PermissionRequest, in conversation: Conversation) {
        let session = conversation.session
        // Rules check the tool's real name: a display name is for people and may change.
        switch request.toolName {
        case "AskUserQuestion":
            session.deny(request, message: Self.questionRefusal)
            append("Claude asked a question this version of initd can't show yet. It was asked to put the question in its reply instead.\n", ChatStyle.note, to: conversation)
        case "ExitPlanMode":
            session.deny(request, message: Self.planRefusal)
            append("Claude has a plan to approve, which this version of initd can't show yet. It was asked to set the plan out in its reply instead.\n", ChatStyle.note, to: conversation)
        case _ where conversation.target.isReadOnly:
            session.deny(request, message: "This conversation is read-only: the user is looking at someone else's branch, and initd does not allow \(request.toolName) here. Answer from what you can read.")
        case "Bash" where request.input["command"]?.string.map({ GitPolicy.autoAllows($0, remote: conversation.remoteGranted) }) == true:
            // Commits are Claude's job and never wait for a click; pushes only in a turn the user started with a button.
            session.allow(request)
        case _ where conversation.alwaysAllow.contains(request.toolName):
            session.allow(request)
        default:
            conversation.pending = request
            stateChanged(conversation)
            onAttention?("\(conversation.target.repo.name) needs you", "Claude wants to use \(request.label): \(StreamText.detail(request))", conversation.target.id, true)
        }
    }

    private func alwaysAllowPending() {
        if let conversation = current, let tool = conversation.pending?.toolName { conversation.alwaysAllow.insert(tool) }
        answer(allow: true)
    }

    /// Also used by notification buttons, which answer without bringing the window forward.
    func answer(allow: Bool, conversationID: String? = nil) {
        let conversation = conversationID.flatMap { conversations[$0] } ?? current
        guard let conversation, let pending = conversation.pending else { return }
        if allow {
            conversation.session.allow(pending)
        } else {
            conversation.session.deny(pending, message: "The user declined this.")
        }
        conversation.pending = nil
        if !allow { append("Declined: \(pending.label)\n", ChatStyle.note, to: conversation) }
        stateChanged(conversation)
    }

    // MARK: Keeping conversations between launches

    /// Each conversation is stored as rich text plus the id of its Claude session, so reopening the app
    /// shows the history and the next message continues the same session.
    private static let storeFolder: URL = {
        let folder = AppSupport.folder.appendingPathComponent("conversations")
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

    /// Keeps the transcript but not the Claude session it was resuming.
    private func forgetSession(of conversation: Conversation) {
        try? FileManager.default.removeItem(at: storeURL(conversation.target, "session"))
    }

    // MARK: Previews (launch options, for checking the UI without a model call)

    func previewPermission() {
        guard let conversation = current else { return }
        append("Run the build and tell me if it passes.\n", ChatStyle.prompt, to: conversation)
        conversation.isRunning = true
        conversation.pending = PermissionRequest(requestID: "preview", toolName: "Bash", input: ["command": .string("npm run build")], suggestions: [])
        stateChanged(conversation)
    }

    func previewComposer(_ text: String) {
        composer.text = text.replacingOccurrences(of: "\\n", with: "\n")
    }

    func previewSteps() {
        guard let conversation = current else { return }
        append("Find out why the auth test is flaky.\n", ChatStyle.prompt, to: conversation)
        for step in ["Read · session_test.go", "Grep · time.Sleep", "Read · session.go", "Bash · go test ./auth -count=30"] { addStep(step, in: conversation) }
        handle(StreamEvent.text("The test compares token expiry against the real clock, so a slow machine tips it over."), in: conversation)
        handle(StreamEvent.blockEnd, in: conversation)
        save(conversation)
    }

    // MARK: Text

    /// Adds a block of text that is not part of the conversation with Claude, e.g. run output.
    func appendNote(_ string: String, monospaced: Bool = false) {
        guard let conversation = current else { return }
        append(string + "\n", monospaced ? ChatStyle.step : ChatStyle.note, to: conversation, forceScroll: true)
    }

    private func append(_ string: String, _ attributes: [NSAttributedString.Key: Any], to conversation: Conversation, forceScroll: Bool = false) {
        append(NSAttributedString(string: string, attributes: attributes), to: conversation, forceScroll: forceScroll)
    }

    private func append(_ text: NSAttributedString, to conversation: Conversation, forceScroll: Bool = false) {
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

        permissionBar.show(current?.pending)

        if let current {
            composer.placeholder = current.pending != nil ? "Answer above to continue…" : running ? "Claude is working…" : (current.target.isReadOnly ? "Ask about this branch…" : "Message Claude…")
            emptyLabel.stringValue = "Ask Claude about \(current.target.repo.name)"
            emptyLabel.isHidden = current.storage.length > 0
            let waiting = current.pending != nil
            let working = current.stopRequested ? "Stopping…" : (current.activity ?? "Claude is working…")
            onStatus?(waiting ? "Waiting for you" : running ? working : (current.target.readOnlyRef.map { "\($0) · read-only" } ?? ""))
        } else {
            composer.placeholder = "Message Claude…"
            emptyLabel.stringValue = "Choose a repo to start"
            emptyLabel.isHidden = false
            onStatus?("")
        }
    }
}
