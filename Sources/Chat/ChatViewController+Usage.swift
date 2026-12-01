import AppKit

/// What the CLI says about the session itself, beside the transcript: the resolved model and its commands, how full
/// the context is, plan usage and cost. Feeds the composer's controls and the status bar; draws nothing in the
/// transcript. Called after `+Stream` has handled each event.
extension ChatViewController {
    func observeUsage(_ event: StreamEvent, in conversation: Conversation) {
        switch event {
        case .initialized(let info):
            if !info.slashCommands.isEmpty { links.lastCommands = info.slashCommands }
            claudeStatusChanged(conversation)

        case .usage, .rateLimit, .compacted:
            if case .compacted = event { conversation.contextUsage = nil } // counted again after the turn
            claudeStatusChanged(conversation)

        case .conversationReset:
            // `/clear`: a new Claude session that knows nothing, so pins are announced again with the next message.
            conversation.contextUsage = nil
            conversation.announced = []
            links.setAnnounced?([], conversation.target.id)
            claudeStatusChanged(conversation)

        case .task(let update) where update.kind == "task_summary":
            conversation.taskSummary = update.summary

        case .turnDone:
            conversation.taskSummary = nil
            claudeStatusChanged(conversation)
            requestContextUsage(for: conversation)

        default:
            break
        }
    }

    /// Asks the CLI how full the context is. No model call; only when a process runs, since asking never starts one.
    func requestContextUsage(for conversation: Conversation) {
        conversation.session.sendControlIfRunning(ComposerRequest.contextUsage) { [weak self, weak conversation] reply in
            guard let self, let conversation, reply.ok, let usage = ContextUsage(reply.payload) else { return }
            conversation.contextUsage = usage
            self.claudeStatusChanged(conversation)
        }
    }

    /// For launch actions: shows a conversation as if the CLI had said this much context and usage, without a model.
    func previewUsage(context percent: Int, fiveHour: Double?, sevenDay: Double? = nil) {
        guard let conversation = current else { return }
        let window = 1_000_000
        conversation.contextUsage = ContextUsage(totalTokens: window * percent / 100, maxTokens: window, percentage: percent, model: conversation.chosenModel ?? "claude-opus-5-5")
        let reset = Int(Date().timeIntervalSince1970) + 2 * 3600 + 600
        conversation.rateLimit = RateLimit(
            status: "allowed",
            fiveHour: fiveHour.map { RateLimit.Window(utilization: $0, resetsAt: reset) },
            sevenDay: RateLimit.Window(utilization: sevenDay ?? 0.12, resetsAt: reset + 4 * 86400)
        )
        if let limit = conversation.rateLimit { PlanUsageStore.shared.record(limit) }
        claudeStatusChanged(conversation)
    }
}
