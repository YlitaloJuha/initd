import AppKit

/// Everything the CLI says, turned into the transcript: text, steps, retries, command output and the end of a turn.
/// Permission requests are routed on to `ChatViewController+Permissions.swift`.
extension ChatViewController {
    func handle(_ event: ClaudeSession.Event, in conversation: Conversation) {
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

    func handle(_ event: StreamEvent, in conversation: Conversation) {
        defer { observeUsage(event, in: conversation) } // model, context, usage: ChatViewController+Usage.swift
        switch event {
        case .initialized(let info):
            conversation.sessionInfo = info
            if let mode = info.permissionMode { conversation.session.observePermissionMode(mode) }

        case .conversationReset:
            conversation.contextTokens = nil
            append("Context cleared. Claude starts fresh from here; the transcript above stays for reference.\n", ChatStyle.note, to: conversation)

        case .status(let update):
            if let mode = update.permissionMode {
                conversation.sessionInfo?.permissionMode = mode
                conversation.session.observePermissionMode(mode)
            }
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
            conversation.pendingAnswer = nil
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
        conversation.pendingAnswer = nil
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
    func addStep(_ description: String, in conversation: Conversation) {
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
}
