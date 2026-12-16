import AppKit

/// The composer side: sending a message (with what goes beside it), app-side commands, model and effort, and
/// stopping a turn.
extension ChatViewController {
    @objc func sendOrStop(_ sender: Any?) {
        if current?.isRunning == true {
            IntentAnimator.play(.stop, on: sendButton)
            stop()
        } else {
            let text = composer.text
            // The message flies up from the button, by click or by Return; an empty composer sends nothing.
            if !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { IntentAnimator.play(.send, on: sendButton) }
            composer.text = ""
            send(text)
        }
    }

    /// `remote` marks a turn the user started with the Push or Pull Request button. While Claude works the message
    /// is queued instead (ChatViewController+Queue.swift). `conversation` is the one in front unless given: a queued
    /// message goes out in its own conversation, which may be in the background by then.
    func send(_ text: String, remote: Bool = false, in target: Conversation? = nil, extras queued: TurnExtras? = nil) {
        guard let conversation = target ?? current else { return }
        let prompt = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !prompt.isEmpty else { return }
        // Commands the app answers itself never reach the CLI (the rules per agent: Core/SlashCommands.swift).
        let action = AgentCommands.forAgent(conversation.record.agent).action(for: prompt)
        guard action == .pass else {
            perform(action, typed: prompt, in: conversation)
            return
        }
        // While a question or plan waits, a message is its answer in the user's own words.
        if let pending = conversation.pendingAnswer, !pending.isPermission, !prompt.hasPrefix("/") {
            perform(.ownWords(prompt), in: conversation)
            return
        }
        if queued == nil, !conversation.isRunning, !ProviderAccounts.shared.state(conversation.provider).ready {
            let existing = conversation === current ? composer.text : conversation.unsentText
            let draft = existing.isEmpty || existing == prompt ? prompt : existing + "\n" + prompt
            conversation.unsentText = draft
            if conversation === current {
                composer.text = draft
                showProviders()
            }
            return
        }
        let extras = queued ?? captureExtras(prompt, in: conversation)
        guard !conversation.isRunning else {
            enqueue(prompt, remote: remote, in: conversation, extras: extras)
            return
        }
        // Sessions in the repo's own folder take turns: this one waits while another works there.
        let running = conversations.values.filter(\.isRunning).map { ($0.target.id, $0.target.workingCopy.path, $0.target.isReadOnly) }
        if let blocker = SessionOrder.blocking(conversation.target.id, workingCopy: conversation.target.workingCopy.path,
                                               readOnly: conversation.target.isReadOnly, running: running),
           let other = conversations[blocker] {
            enqueue(prompt, remote: remote, in: conversation, extras: extras)
            add(.note(kind: .info, text: "Waits for “\(other.record.displayTitle)” to finish: sessions in the repo's own folder take turns. "
                + "A session on its own branch runs beside them."), to: conversation, forceScroll: conversation === current)
            return
        }
        // A slash command goes out alone; what was pinned waits for the next real message.
        let outgoing = prompt.hasPrefix("/") ? nil : outgoingContext(for: conversation, extras: extras)
        append(prompt + "\n", ChatStyle.prompt, to: conversation, forceScroll: true)
        // The first real message names the session and makes it more than a draft; saved at once, so the session
        // is on disk even if the app quits mid-turn.
        if !prompt.hasPrefix("/") || !conversation.record.isEmpty {
            conversation.record.noteSent(prompt)
            save(conversation)
        }
        if let outgoing, !outgoing.summary.isEmpty {
            append("Sent with it: " + outgoing.summary.joined(separator: " · ") + "\n", ChatStyle.note, to: conversation, forceScroll: true)
        }
        conversation.remoteGranted = remote
        conversation.isRunning = true
        conversation.stopRequested = false
        conversation.lastCLIMessage = nil
        conversation.activity = nil
        applyPlanFirst(conversation)
        var message = TurnContext.message(context: outgoing?.block, request: prompt)
        // After an undo, Claude hears first that its edits were taken back.
        if let undone = conversation.undoContext, !prompt.hasPrefix("/") {
            message = undone + "\n\n" + message
            conversation.undoContext = nil
        }
        message = extras.applyingRules(to: message)
        conversation.sentExtras = extras
        if let outgoing {
            conversation.announced = outgoing.announced
            links.setAnnounced?(outgoing.announced, conversation.target.id)
        }
        stateChanged(conversation)
        refreshComposerControls()
        // The working copy is pictured before the message goes, so the turn's review shows only what the turn did
        // (ChatViewController+Review.swift). Slash commands and read-only conversations change nothing.
        let records = !prompt.hasPrefix("/") && !conversation.target.isReadOnly
        beforeTurn(in: conversation, records: records) { [weak self, weak conversation] snapshot in
            guard let self, let conversation else { return }
            guard let uuid = conversation.session.send(message) else { return }
            conversation.prompts.append(SentPrompt(uuid: uuid, text: message))
            if records { self.startRecording(uuid, snapshot: snapshot, in: conversation) }
            // Stop pressed while the snapshot was being taken: the turn is stopped as soon as it starts.
            if conversation.stopRequested { conversation.session.interrupt() }
        }
    }

    /// A slash command initd answers instead of the agent: the pane's own controls here, the window's through
    /// `links.slashAction`. A command with nothing behind it leaves one quiet row saying why.
    private func perform(_ action: SlashAction, typed: String, in conversation: Conversation) {
        switch action {
        case .pass: return
        case .modelMenu: composer.showModelMenu(nil)
        case .effortMenu: composer.showEffortMenu(nil)
        case .setModel(let id): chooseModel(id)
        case .setEffort(let level): chooseEffort(level)
        case .planFirst: composer.togglePlanFirst(nil)
        case .commandList:
            composer.text = "/"
            composer.focus()
        case .fullTranscript: openFullTranscript()
        case .status:
            add(.note(kind: .info, text: "/status: " + conversation.claudeStatus.summary()), to: conversation, forceScroll: true)
        case .explain(let why):
            let name = typed.split(separator: " ").first.map(String.init) ?? typed
            add(.note(kind: .info, text: name + ": " + why), to: conversation, forceScroll: true)
        case .newSession, .sessions, .rename, .closeSession, .memory, .settings:
            links.slashAction?(action)
        }
    }

    /// Plan first: the message goes out in plan mode, set before it (or at launch, when the process is not running
    /// yet). Turning the toggle off before the next message puts the session back in its usual mode.
    private func applyPlanFirst(_ conversation: Conversation) {
        guard !conversation.target.isReadOnly else { return }
        if conversation.planFirst {
            conversation.session.setPermissionMode("plan")
            conversation.planModeFromToggle = true
        } else if conversation.planModeFromToggle {
            conversation.session.restoreUsualMode()
            conversation.planModeFromToggle = false
        }
    }

    func stop() {
        guard let conversation = current, conversation.isRunning else { return }
        conversation.stopRequested = true
        if let pending = conversation.pending {
            conversation.session.deny(pending, message: DenyMessage.stopped)
            audit(pending, allowed: false, by: .stopped, in: conversation)
            conversation.pendingAnswer = nil
            if let index = conversation.transcript.markUnanswered(requestID: pending.requestID) { redraw(index, in: conversation) }
        }
        conversation.session.interrupt()
        stateChanged(conversation)
    }

    // MARK: What goes with the next message

    /// The `<context>` block for the next message, the words for the transcript, and what counts as announced once it
    /// is sent. Nil block when nothing changed.
    private func outgoingContext(for conversation: Conversation, extras: TurnExtras) -> (block: String?, summary: [String], announced: Set<String>) {
        let pins = pins(of: conversation).map(\.contextItem)
        let delta = TurnContext.delta(announced: announced(in: conversation), pins: pins)
        let added = delta.added + extras.attachments
        let block = TurnContext.render(added: added, removed: delta.removed, repoRoot: conversation.target.workingCopy.path)
        var summary = added.map(\.chipText) + delta.removed.map { "unpinned " + Self.unpinnedName($0) }
        if !extras.rules.isEmpty { summary.append("Folder rules") }
        return (block, summary, Set(pins.map(\.key)))
    }

    func captureExtras(_ prompt: String, in conversation: Conversation) -> TurnExtras {
        guard !prompt.hasPrefix("/") else { return TurnExtras() }
        let extras = TurnExtras(rules: conversation.rules.active, attachments: conversation.attachments)
        conversation.attachments = []
        return extras
    }

    /// The pins of a conversation, or none when the window has not said how to find them.
    private func pins(of conversation: Conversation) -> [Pin] {
        links.pins?(conversation.target.id) ?? []
    }

    /// What the Claude session has been told about. A conversation that continues an earlier session knows what that
    /// session was told; a new session has been told nothing, so it hears about every pin.
    private func announced(in conversation: Conversation) -> Set<String> {
        if let known = conversation.announced { return known }
        let known = conversation.session.sessionID != nil ? (links.announced?(conversation.target.id) ?? []) : []
        conversation.announced = known
        return known
    }

    /// Each chip above the composer and where it comes from, in the order the message carries them: new pins,
    /// one-off attachments, then pins removed since the last message.
    func chipSources(for conversation: Conversation) -> [ChipSource] {
        let pins = pins(of: conversation)
        let delta = TurnContext.delta(announced: announced(in: conversation), pins: pins.map(\.contextItem))
        let addedKeys = Set(delta.added.map(\.key))
        let newPins = pins.filter { addedKeys.contains($0.contextItem.key) }.map(ChipSource.pin)
        let attachments = conversation.attachments.indices.map(ChipSource.attachment)
        return newPins + attachments + delta.removed.map(ChipSource.unpinned)
    }

    private static func unpinnedName(_ key: String) -> String {
        let value = key.split(separator: ":", maxSplits: 1).last.map(String.init) ?? key
        if key.hasPrefix("file:") { return (value.split(separator: "#").first.map(String.init).map { ($0 as NSString).lastPathComponent }) ?? value }
        if key.hasPrefix("quote:") { return "a quote" }
        return value
    }

    /// Adds a file (and lines) to the next message as a removable chip, instead of pasting its name into the text.
    func attach(_ item: ContextItem) {
        guard let conversation = current else { return }
        if !conversation.attachments.contains(item) { conversation.attachments.append(item) }
        refreshComposerControls()
    }

    // MARK: Composer controls

    /// Hooks the composer's controls up; called once by the window.
    func wireComposer() {
        composer.onProviders = { [weak self] in self?.showProviders() }
        composer.onRules = { [weak self] in self?.showFolderRules() }
        composer.onCouncil = { [weak self] in self?.showCouncil() }
        composer.onModelChange = { [weak self] id in self?.chooseModel(id) }
        composer.onEffortChange = { [weak self] level in self?.chooseEffort(level) }
        composer.onRemoveChip = { [weak self] index in self?.removeChip(index) }
        // The + menu: files and pictures go with the next message by path (Claude reads pictures as pictures).
        composer.onAttachFiles = { [weak self] urls in
            for url in urls { self?.attach(ContextItem(kind: .file, value: url.path, title: url.lastPathComponent)) }
        }
        composer.onPinFiles = { [weak self] urls in self?.links.pinFiles?(urls) }
        composer.mentionPaths = { [weak self] query, reply in
            guard let source = self?.links.mentionPaths else { return reply([]) }
            source(query, reply)
        }
        wireQueue()
    }

    /// Puts the conversation in front's model, effort, chips and commands into the composer.
    func refreshComposerControls() {
        refreshGuidance()
        guard let conversation = current else {
            composer.chips = []
            return
        }
        let status = conversation.claudeStatus
        composer.provider = conversation.provider
        composer.model = conversation.chosenModel
        composer.modelTitle = conversation.provider == .codex
            ? (conversation.chosenModel ?? conversation.sessionInfo?.model ?? "Default model")
            : (status.modelName ?? "Default model")
        composer.effort = conversation.chosenEffort
        let commands = AgentCommands.forAgent(conversation.record.agent)
        composer.agentCommands = commands
        composer.skills = conversation.sessionInfo?.skills ?? []
        composer.slashCommands = commands.offered(agentCommands: conversation.provider == .codex ? [] : conversation.sessionInfo?.slashCommands ?? links.lastCommands)
        let sources = chipSources(for: conversation)
        composer.chips = sources.map { chip(for: $0, in: conversation) }
        refreshQueue()
    }

    private func chip(for source: ChipSource, in conversation: Conversation) -> ComposerView.Chip {
        switch source {
        case .pin(let pin):
            let kind: ComposerView.Chip.Kind = pin.kind == .file ? .file : pin.kind == .page ? .page : .quote
            return ComposerView.Chip(kind: kind, title: pin.contextItem.chipText, help: "Pinned \(pin.kind.rawValue), sent with the next message")
        case .attachment(let index):
            let item = conversation.attachments[index]
            let kind: ComposerView.Chip.Kind = item.kind == .file ? .file : item.kind == .page ? .page : .quote
            if item.editorSnapshot { return ComposerView.Chip(kind: .quote, title: item.chipText, help: "Open tabs and active selection captured for this message only") }
            if let excerpt = item.excerpt {
                return ComposerView.Chip(kind: .file, title: item.chipText, help: "Frozen selection\n" + String(excerpt.prefix(500)))
            }
            let what = item.lines.map { "Lines \(TurnContext.lines($0)) of \(TurnContext.path(item.value, root: conversation.target.workingCopy.path))" }
                ?? TurnContext.path(item.value, root: conversation.target.workingCopy.path)
            return ComposerView.Chip(kind: kind, title: item.chipText, help: what + ", sent with the next message by path")
        case .unpinned(let key):
            return ComposerView.Chip(kind: .unpinned, title: Self.unpinnedName(key), help: "Unpinned: the next message tells Claude")
        }
    }

    private func removeChip(_ index: Int) {
        guard let conversation = current else { return }
        let sources = chipSources(for: conversation)
        guard sources.indices.contains(index) else { return }
        switch sources[index] {
        case .pin(let pin): links.removePin?(pin, conversation.target.id) // never sent, so there is nothing to take back
        case .attachment(let at): conversation.attachments.remove(at: at)
        case .unpinned(let key):
            // Claude is not told; it simply stops counting as pinned.
            var known = announced(in: conversation)
            known.remove(key)
            conversation.announced = known
            links.setAnnounced?(known, conversation.target.id)
        }
        refreshComposerControls()
    }

    /// The model for this conversation: kept for the next launch, and switched at once when a process runs.
    func chooseModel(_ id: String?) {
        guard let conversation = current else { return }
        conversation.meta.model = id
        if conversation.provider == .claude && conversation.session.isLaunched {
            if let id {
                if (conversation.contextTokens ?? 0) > 0 {
                    append("Switching model re-reads the whole conversation without the cache.\n", ChatStyle.note, to: conversation)
                }
                conversation.session.sendControlIfRunning(ComposerRequest.setModel(id)) { [weak self, weak conversation] reply in
                    guard let self, let conversation else { return }
                    if reply.ok {
                        conversation.sessionInfo?.model = reply.payload?["model"]?.string ?? id
                    } else {
                        self.append("Couldn't switch the model now (\(reply.error ?? "refused")). \(ModelCatalog.name(for: id)) applies from the next start.\n", ChatStyle.note, to: conversation)
                    }
                    self.claudeStatusChanged(conversation)
                }
            } else {
                append("Claude Code's default model applies from the next start.\n", ChatStyle.note, to: conversation)
            }
        }
        claudeStatusChanged(conversation)
    }

    /// The effort for this conversation: kept for the next launch, and applied at once when a process runs.
    func chooseEffort(_ level: String?) {
        guard let conversation = current else { return }
        conversation.meta.effort = level
        if conversation.provider == .claude && conversation.session.isLaunched {
            if let level {
                conversation.session.sendControlIfRunning(ComposerRequest.setEffort(level)) { [weak self, weak conversation] reply in
                    guard let self, let conversation, !reply.ok else { return }
                    self.append("Couldn't change effort now (\(reply.error ?? "refused")). It applies from the next start.\n", ChatStyle.note, to: conversation)
                }
            } else {
                append("Claude Code's default effort applies from the next start.\n", ChatStyle.note, to: conversation)
            }
        }
        claudeStatusChanged(conversation)
    }

    /// Something the status bar or the composer shows changed for `conversation`.
    func claudeStatusChanged(_ conversation: Conversation) {
        guard conversation === current else { return }
        refreshComposerControls()
        links.statusChanged?()
    }

    // MARK: Links to the window

    /// What the pane needs from the window it sits in. Set once by `MainWindowController.wireClaudeStatus()`.
    var links: ChatLinks {
        if let links = objc_getAssociatedObject(self, &ChatLinks.key) as? ChatLinks { return links }
        let links = ChatLinks()
        objc_setAssociatedObject(self, &ChatLinks.key, links, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        return links
    }
}

/// Where a chip above the composer comes from.
enum ChipSource: Equatable {
    case pin(Pin)
    case attachment(Int)
    case unpinned(String)
}

/// The window's side of sending: pins live in the right pane, and the status bar shows what the conversation says
/// about Claude. Closures, so the pane never holds the window.
final class ChatLinks {
    fileprivate static var key = 0
    var pins: ((_ conversationID: String) -> [Pin])?
    var removePin: ((Pin, _ conversationID: String) -> Void)?
    var announced: ((_ conversationID: String) -> Set<String>)?
    var setAnnounced: ((Set<String>, _ conversationID: String) -> Void)?
    var statusChanged: (() -> Void)?
    /// "Review changes": the review document in the reader, for a turn (nil: no turn, the other scopes only).
    var openReview: ((TurnRecord?, ReviewScope) -> Void)?
    /// A turn ended and its record is ready (repo id): the reader marks files changed in it.
    var turnRecorded: ((TurnRecord, _ repoID: String) -> Void)?
    /// A slash command that opens one of the window's controls (new session, sessions, settings, …).
    var slashAction: ((SlashAction) -> Void)?
    /// The + menu's Pin a file or folder: files chosen to pin to the conversation in front.
    var pinFiles: (([URL]) -> Void)?
    /// Paths for an `@` mention in the conversation in front, best first.
    var mentionPaths: ((_ query: String, _ reply: @escaping ([String]) -> Void) -> Void)?
    /// The commands the last session said it has, kept between launches, so `/` completes before a conversation's
    /// process starts. Until any session has said, the commands the app has descriptions for.
    var lastCommands: [String] {
        get { UserDefaults.standard.stringArray(forKey: "lastSlashCommands") ?? AgentCommands.claude.descriptions.keys.sorted() }
        set { if newValue != lastCommands { UserDefaults.standard.set(newValue, forKey: "lastSlashCommands") } }
    }
}
