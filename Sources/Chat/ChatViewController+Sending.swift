import AppKit

/// The composer side: sending a message, and stopping a turn.
extension ChatViewController {
    @objc func sendOrStop(_ sender: Any?) {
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
        applyPlanFirst(conversation)
        if let uuid = conversation.session.send(prompt) { conversation.prompts.append(SentPrompt(uuid: uuid, text: prompt)) }
        stateChanged(conversation)
    }

    /// Plan first: the message goes out in plan mode, set before it (or at launch, when the process is not running
    /// yet). Turning the toggle off before the next message puts the session back in its usual mode.
    private func applyPlanFirst(_ conversation: Conversation) {
        guard !conversation.target.isReadOnly else { return }
        if conversation.planFirst {
            conversation.session.setPermissionMode("plan")
            conversation.planModeFromToggle = true
        } else if conversation.planModeFromToggle {
            conversation.session.setPermissionMode(ClaudeSession.defaultPermissionMode)
            conversation.planModeFromToggle = false
        }
    }

    func stop() {
        guard let conversation = current, conversation.isRunning else { return }
        conversation.stopRequested = true
        if let pending = conversation.pending {
            conversation.session.deny(pending, message: DenyMessage.stopped)
            conversation.pendingAnswer = nil
        }
        conversation.session.interrupt()
        stateChanged(conversation)
    }
}
