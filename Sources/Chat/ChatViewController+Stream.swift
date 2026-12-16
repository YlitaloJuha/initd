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
            add(.note(kind: .info, text: "Couldn't continue the earlier Claude session (Claude Code keeps them for 30 days). "
                    + "This message starts a new one; the transcript above stays for reference."), to: conversation)

        case .exited(let message):
            conversation.processCost.processEnded() // the next process counts its cost from zero
            if conversation.isRunning || message != nil { finish(conversation, error: message, footer: nil) }
            queueProcessEnded(conversation)
            conversation.recording = nil // the process ended mid-turn: no record, and its checkpoints are gone
            if let latest = conversation.transcript.latestReview?.index { redraw(latest, in: conversation) }
        }
    }

    func handle(_ event: StreamEvent, in conversation: Conversation) {
        defer { observeUsage(event, in: conversation) } // model, context, usage: ChatViewController+Usage.swift
        switch event {
        case .initialized(let info):
            conversation.sessionInfo = info
            if conversation.provider == .codex { save(conversation) }
            if let mode = info.permissionMode { conversation.session.observePermissionMode(mode) }

        case .conversationReset:
            conversation.contextTokens = nil
            add(.note(kind: .context, text: "Context cleared. Claude starts fresh from here; the transcript above stays for reference."), to: conversation)

        case .status(let update):
            if let mode = update.permissionMode {
                conversation.sessionInfo?.permissionMode = mode
                conversation.session.observePermissionMode(mode)
            }
            setActivity(update.status == "compacting" ? "Compacting…" : nil, in: conversation)
            if update.status == "compacting" { setDoing(WorkingLine.compacting, in: conversation) }

        case .thinkingProgress:
            // The thinking text itself is not sent; its token count is the sign of progress.
            setActivity("Thinking…", in: conversation)
            setDoing(WorkingLine.thinking, in: conversation)

        case .thinking:
            break // nothing to show until the CLI sends thinking text

        case .textStart:
            setActivity(nil, in: conversation)
            setDoing(WorkingLine.replying, in: conversation)

        case .text(let text):
            replyText(text, in: conversation)
            if conversation.doing != WorkingLine.replying { setDoing(WorkingLine.replying, in: conversation) }

        case .blockEnd:
            replyEnded(in: conversation)

        case .cliMessage(let text, let isError):
            conversation.lastCLIMessage = text
            add(isError ? .error(text: text) : .reply(markdown: text), to: conversation)

        case .commandOutput(let text):
            add(.command(text: text), to: conversation)

        case .toolStarted(let call):
            setActivity(nil, in: conversation)
            stepStarted(call, in: conversation)
            if conversation.recording != nil { conversation.turnCalls.append(call) } // for the turn's review
            setDoing(WorkingLine.doing(call, root: conversation.target.workingCopy.path), action: .of(tool: call.name), tool: call.id, in: conversation)

        case .toolFinished(let outcome):
            stepFinished(id: outcome.toolUseID, failed: outcome.isError, output: outcome.excerpt.isEmpty && !outcome.images.isEmpty ? "(a picture)" : outcome.excerpt, in: conversation)
            // Done with what the line named: Claude reads the result and decides what next.
            if conversation.doingToolID == outcome.toolUseID { setDoing(WorkingLine.thinking, in: conversation) }
            collectImages(outcome, in: conversation) // pictures it returned or wrote go on the turn's images card
            if conversation.recording != nil { conversation.turnOutcomes[outcome.toolUseID] = outcome }
            keepClaudeEdit(outcome, in: conversation) // local history: ChatViewController+Review.swift

        case .usage(let usage):
            conversation.contextTokens = usage.contextTokens

        case .commandLifecycle(let uuid, let state):
            queueLifecycle(uuid, state: state, in: conversation) // a steered message: ChatViewController+Queue.swift

        case .task, .controlRequest, .controlResponse:
            break // the session answers control requests; tasks show through their tool calls

        case .permissionRequest(let request):
            permissionRequested(request, in: conversation)

        case .permissionWithdrawn(let id):
            guard conversation.pending?.requestID == id else { return }
            conversation.pendingAnswer = nil
            if let index = conversation.transcript.markUnanswered(requestID: id) { redraw(index, in: conversation) }
            stateChanged(conversation)

        case .permissionDenied(let denial):
            conversation.turnBlocked += 1
            audit(denial, in: conversation)
            let reason = "Blocked" + (denial.reason.map { " · \($0)" } ?? "")
            if let id = denial.toolUseID, conversation.transcript.hasStep(id) {
                stepFinished(id: id, failed: true, output: reason, in: conversation)
            } else {
                let id = denial.toolUseID ?? UUID().uuidString
                stepStarted(ToolCall(id: id, name: denial.toolName, input: [:]), in: conversation)
                stepFinished(id: id, failed: true, output: reason, in: conversation)
            }

        case .retrying(let info):
            let (index, isNew) = conversation.transcript.showRetry(StreamText.retry(info))
            if isNew { insertRendered(index, in: conversation) } else { redraw(index, in: conversation) }

        case .compacted(let compaction):
            if let after = compaction.postTokens { conversation.contextTokens = after }
            add(.note(kind: .context, text: StreamText.compaction(compaction)), to: conversation)

        case .notification(let text, _):
            add(.note(kind: .info, text: text), to: conversation)

        case .rateLimit(let limit):
            conversation.rateLimit = limit
            if conversation.provider == .claude { PlanUsageStore.shared.record(limit) }

        case .userEcho(let uuid, let text):
            conversation.confirmPrompt(uuid: uuid, text: text)
            queueLifecycle(uuid, state: "started", in: conversation) // the echo can come before the lifecycle line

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
        // The CLI's cost is a running total for its process; this turn's share is the difference.
        if result.isError && !result.isInterrupted && !conversation.stopRequested {
            ProviderAccounts.shared.check(conversation.provider)
        }
        let cost = conversation.processCost.turn(reported: result.totalCostUSD)
        // The session's cost is the sum of the shares. One saved before costs were kept starts from its footers
        // (counted before this turn's footer is added).
        let before = conversation.record.costUSD ?? SessionCost.fromFooters(conversation.transcript.entries)
        conversation.record.costUSD = SessionCost.adding(cost, to: before)
        conversation.lastResult = result
        if let tokens = result.contextTokens { conversation.contextTokens = tokens }
        var error: String?
        let stopped = result.isInterrupted || (conversation.stopRequested && result.isError)
        if stopped {
            add(.note(kind: .stopped, text: "Stopped."), to: conversation)
        } else if let message = result.errorMessage, message != conversation.lastCLIMessage {
            error = message
        }
        // A slash command is not a turn of the conversation: no footer under its output.
        let started = conversation.transcript.turnStarted
        let footer = result.localCommand != nil ? nil : TurnFooter(
            ended: Date(),
            durationMs: result.durationMs ?? started.map { Int(Date().timeIntervalSince($0) * 1000) },
            costUSD: cost,
            failed: result.isError,
            inputTokens: result.usage.map { $0.inputTokens + $0.cacheCreationTokens + $0.cacheReadTokens },
            outputTokens: result.usage?.outputTokens,
            cacheReadTokens: result.usage?.cacheReadTokens,
            steps: result.numTurns,
            model: result.modelUsage.isEmpty ? nil : result.modelUsage.keys.sorted().joined(separator: ", ")
        )
        finish(conversation, error: error, footer: footer)
        if footer != nil { recordTurn(in: conversation, durationMs: footer?.durationMs) } // ChatViewController+Review.swift
        // A queued message going out next means the work is not done yet: no "done" notice.
        let continues = queueAfterTurn(stopped ? .stopped : (result.isError || error != nil) ? .failed : .succeeded, in: conversation)
        if !continues { wakeSessionsWaiting(after: conversation) }
        if !result.isError && result.localCommand == nil && !continues {
            onAttention?("\(conversation.target.repo.name) is done", lastLine(of: conversation), conversation.target.id, false)
        }
    }

    private func finish(_ conversation: Conversation, error: String?, footer: TurnFooter?) {
        conversation.remoteGranted = false
        conversation.sentExtras = TurnExtras()
        conversation.isRunning = false
        conversation.pendingAnswer = nil
        conversation.stopRequested = false
        conversation.activity = nil
        conversation.doing = nil
        conversation.doingToolID = nil
        // A request still waiting when the turn ends was never answered.
        for index in conversation.transcript.closeOpenAsks() { redraw(index, in: conversation) }
        replyEnded(in: conversation)
        if let error { add(.error(text: error), to: conversation) }
        // The steps line takes its final mark; the footer closes the turn.
        let ended = conversation.transcript.endTurn(footer: footer, failed: error != nil || footer?.failed == true)
        if let group = ended.group { redraw(group, in: conversation) }
        if let index = ended.footer { insertRendered(index, in: conversation) }
        conversation.transcript.turnStarted = nil
        conversation.turnToolCalls = [:]
        stateChanged(conversation)
        save(conversation)
    }

    /// The last line Claude wrote, for the notification.
    private func lastLine(of conversation: Conversation) -> String {
        let text = conversation.transcript.entries.last { [.reply, .error].contains($0.kind) }?.plainText ?? ""
        let line = text.trimmingCharacters(in: .whitespacesAndNewlines).components(separatedBy: "\n").last ?? ""
        return String(line.prefix(140))
    }

    private func setActivity(_ activity: String?, in conversation: Conversation) {
        guard conversation.activity != activity else { return }
        conversation.activity = activity
        if conversation === current { refresh() }
    }

    /// What the working line says Claude is doing now, and what Glim acts out beside it; `tool` is the call it
    /// describes. Without an action, the line's own words choose it: thinking, writing the reply, waiting for you.
    func setDoing(_ doing: String?, action: Glim.Action? = nil, tool: String? = nil, in conversation: Conversation) {
        conversation.doingToolID = tool
        let action = action ?? {
            switch doing {
            case WorkingLine.replying: return .writing
            case WorkingLine.waiting: return .waiting
            default: return .thinking
            }
        }()
        guard conversation.doing != doing || conversation.doingAction != action else { return }
        conversation.doing = doing
        conversation.doingAction = action
        if conversation === current { updateWorkingLine() }
    }
}
