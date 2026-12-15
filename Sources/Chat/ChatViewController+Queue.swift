import AppKit

/// Messages typed while Claude works. Return while a turn runs puts the message in the conversation's queue
/// (`MessageQueue`, in Core), shown as rows at the top of the composer; the first goes out when the turn ends well.
/// Steer writes one into the running turn at once: Claude Code reads it at its next step, or runs it as its own turn
/// straight after the result when no step is left (seen with 2.1.332; see `MessageQueue`).
extension ChatViewController {
    /// Hooks the composer's queue up; called from `wireComposer`.
    func wireQueue() {
        let rows = composer.queueView
        rows.onSteer = { [weak self] id in self?.steerQueued(id) }
        rows.onSend = { [weak self] id in self?.sendQueued(id) }
        rows.onRemove = { [weak self] id in self?.removeQueued(id) }
        rows.onEdit = { [weak self] id in self?.editQueued(id) }
        composer.onTakeBack = { [weak self] in self?.takeBackQueued() ?? false }
        composer.onEscape = { [weak self] in
            guard let self, self.current?.isRunning == true else { return false }
            // Esc is No to a waiting permission (its row says so); otherwise it stops the turn.
            if self.answerWaitingPermission(.no) { return true }
            self.stop()
            return true
        }
    }

    func enqueue(_ text: String, remote: Bool, in conversation: Conversation, extras: TurnExtras? = nil) {
        conversation.queue.enqueue(text, remote: remote, extras: extras ?? captureExtras(text, in: conversation))
        refreshComposerControls()
    }

    /// Puts the conversation in front's queue into the composer's rows.
    func refreshQueue() {
        guard let conversation = current else {
            composer.queueView.rows = []
            return
        }
        let queue = conversation.queue
        let canSteer = conversation.sessionInfo?.capabilities.contains(QueueRequest.steerCapability) == true
        composer.queueView.rows = queue.visible.map { item in
            let action: QueueView.Row.Action
            switch item.state {
            case .steered, .cancelling: action = .none
            case .waiting where conversation.isRunning: action = canSteer && MessageQueue.canSteer(item) ? .steer : .none
            case .waiting: action = .send
            }
            var label = MessageQueue.label(for: item, held: queue.held)
            if !item.extras.rules.isEmpty { label += " · Rules" }
            if !item.extras.attachments.isEmpty { label += " · Attached" }
            return QueueView.Row(id: item.id, label: label, action: action)
        }
    }

    // MARK: Row actions

    /// Launch action `steer`: the first queued message's Steer button.
    func previewSteer() {
        guard let first = current?.queue.visible.first else { return }
        steerQueued(first.id)
    }

    private func steerQueued(_ id: String) {
        guard let conversation = current, conversation.isRunning, let item = conversation.queue.steer(id) else { return }
        let message = item.extras.applyingRules(to: item.text)
        if conversation.session.send(message, uuid: item.id) != nil {
            conversation.prompts.append(SentPrompt(uuid: item.id, text: message))
        } else {
            conversation.queue.dropped(id)
        }
        refreshQueue()
    }

    private func sendQueued(_ id: String) {
        guard let conversation = current, !conversation.isRunning, let item = conversation.queue.remove(id) else { return }
        refreshQueue()
        send(item.text, remote: item.remote, extras: item.extras)
    }

    private func removeQueued(_ id: String) {
        guard let conversation = current else { return }
        if conversation.queue.cancel(id) {
            conversation.session.sendControlIfRunning(QueueRequest.cancel(id)) { [weak self, weak conversation] reply in
                guard let self, let conversation else { return }
                conversation.queue.cancelAnswered(id, cancelled: reply.payload?["cancelled"]?.bool == true)
                if conversation === self.current { self.refreshQueue() }
            }
        } else {
            conversation.queue.remove(id)
        }
        refreshQueue()
    }

    /// The message comes back into the box to be changed; Return queues it again.
    private func editQueued(_ id: String) {
        guard let conversation = current, let item = conversation.queue.remove(id) else { return }
        composer.text = composer.text.isEmpty ? item.text : composer.text + "\n" + item.text
        for attachment in item.extras.attachments { attach(attachment) }
        refreshQueue()
        focusComposer()
    }

    private func takeBackQueued() -> Bool {
        guard let conversation = current, let item = conversation.queue.takeBack() else { return false }
        composer.text = item.text
        for attachment in item.extras.attachments { attach(attachment) }
        refreshQueue()
        return true
    }

    // MARK: From the stream

    /// The end of a turn: the next queued message goes out, Claude goes on with one it holds, or the list waits.
    /// True when another turn follows.
    @discardableResult
    func queueAfterTurn(_ outcome: MessageQueue.TurnOutcome, in conversation: Conversation) -> Bool {
        defer { if conversation === current { refreshQueue() } }
        switch conversation.queue.turnEnded(outcome) {
        case .nothing:
            return false
        case .claudeContinues:
            // The CLI starts on the steered message by itself; its prompt shows when it does (`queueLifecycle`).
            conversation.isRunning = true
            stateChanged(conversation)
            return true
        case .send(let item):
            // After the result's other handlers (usage, review) have seen the turn end.
            DispatchQueue.main.async { [weak self, weak conversation] in
                guard let self, let conversation else { return }
                self.send(item.text, remote: item.remote, in: conversation, extras: item.extras)
            }
            return true
        }
    }

    /// A turn ended in a folder other sessions share: the first session waiting there goes now (`SessionOrder.blocking`).
    func wakeSessionsWaiting(after conversation: Conversation) {
        guard !conversation.isRunning, !conversation.target.isReadOnly else { return }
        let folder = conversation.target.workingCopy
        guard let next = conversations.values.first(where: { other in
                  other !== conversation && !other.isRunning && !other.target.isReadOnly && other.target.workingCopy == folder
                      && !other.queue.held && other.queue.visible.contains { $0.state == .waiting }
              }),
              let first = next.queue.visible.first(where: { $0.state == .waiting }),
              let item = next.queue.remove(first.id)
        else { return }
        if next === current { refreshQueue() }
        DispatchQueue.main.async { [weak self, weak next] in
            guard let self, let next else { return }
            self.send(item.text, remote: item.remote, in: next, extras: item.extras)
        }
    }

    func queueProcessEnded(_ conversation: Conversation) {
        conversation.queue.processEnded()
        if conversation === current { refreshQueue() }
    }

    /// `command_lifecycle` lines and replayed echoes for messages the queue wrote to the CLI.
    func queueLifecycle(_ uuid: String, state: String, in conversation: Conversation) {
        switch state {
        case "started":
            guard let item = conversation.queue.taken(uuid) else { return }
            if conversation.transcript.turnStarted == nil {
                // Taken in after the turn ended: the CLI runs it as a turn of its own.
                startTurn(item.text, in: conversation)
                conversation.isRunning = true
                conversation.stopRequested = false
                conversation.activity = nil
                stateChanged(conversation)
            } else {
                // Taken into the running turn: what Claude does next belongs under it, as after an answer.
                if let closed = conversation.transcript.closeSteps() { redraw(closed, in: conversation) }
                add(.note(kind: .answered, text: "You added: " + item.text), to: conversation, forceScroll: conversation === current)
            }
        case "cancelled":
            conversation.queue.dropped(uuid)
        default:
            return
        }
        if conversation === current { refreshQueue() }
    }
}
