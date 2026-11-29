import AppKit

/// What happens when Claude asks to use a tool: the rules that answer at once, and the cards that wait for the user
/// (a permission, a question, a plan). Every reply goes out as a `PermissionReply` built in `Sources/Core`.
extension ChatViewController {
    private static let unreadableQuestion = "initd could not read this AskUserQuestion input, so nobody saw the question and nothing was chosen. "
        + "Ask it in plain text in your reply instead, then wait for the user's answer."

    func permissionRequested(_ request: PermissionRequest, in conversation: Conversation) {
        let session = conversation.session
        // Rules check the tool's real name: a display name is for people and may change.
        switch request.toolName {
        case "AskUserQuestion":
            // Asking changes nothing, so questions are shown in read-only conversations too.
            let pending = PendingAnswer(request)
            guard !pending.isPermission else {
                session.deny(request, message: Self.unreadableQuestion)
                audit(request, allowed: false, by: .unreadableQuestion, in: conversation)
                return
            }
            wait(for: pending, in: conversation)
        case _ where conversation.target.isReadOnly:
            session.deny(request, message: "This conversation is read-only: the user is looking at someone else's branch, and initd does not allow \(request.toolName) here. Answer from what you can read.")
            audit(request, allowed: false, by: .readOnly, in: conversation)
        case "Bash" where conversation.record.hasOwnWorkingCopy
            && request.input["command"]?.string.map({ SessionWorktree.leavesBranch($0, branch: conversation.record.branch) }) == true:
            // A session on its own branch stays on it: its worktree is that branch.
            session.deny(request, message: SessionWorktree.stayMessage(branch: conversation.record.branch ?? "its branch"))
            audit(request, allowed: false, by: .ownBranch, in: conversation)
        case "Bash" where request.input["command"]?.string.map({ GitPolicy.autoAllows($0, remote: conversation.remoteGranted) }) == true:
            // Commits are Claude's job and never wait for a click; pushes only in a turn the user started with a button.
            session.allow(request)
            audit(request, allowed: true, by: .gitPolicy(rule: AuditRecord.gitRule(request.input["command"]?.string ?? "")), in: conversation)
        default:
            wait(for: PendingAnswer(request), in: conversation)
        }
    }

    private func wait(for pending: PendingAnswer, in conversation: Conversation) {
        conversation.pendingAnswer = pending
        if !pending.isPermission {
            // A question or plan waits in the conversation too, where it was asked, answerable in place.
            showQuery(pending, in: conversation)
        } else {
            // A permission waits in the conversation, where it happened, with a preview of what it would do.
            let ask = PermissionAsk(pending.request, root: conversation.target.workingCopy.path, readFile: Self.previewText)
            add(.ask(ask), to: conversation, forceScroll: conversation === current)
            setDoing(WorkingLine.waiting, tool: conversation.doingToolID, in: conversation)
        }
        stateChanged(conversation)
        let name = conversation.target.repo.name
        switch pending.kind {
        case .permission:
            onAttention?("\(name) needs you", "Claude wants to use \(pending.request.label): \(StreamText.detail(pending.request))", conversation.target.id, true)
        case .question(let questions):
            onAttention?("\(name): Claude asks", questions.first?.question ?? "", conversation.target.id, false)
        case .plan:
            onAttention?("\(name): plan ready", "Read the plan, then start building or keep planning.", conversation.target.id, false)
        }
    }

    /// Carries out what the user did on a card. Actions that do not fit what is pending are ignored.
    /// `fromNotification` is only for the audit log: the user answered from a notification's button.
    func perform(_ action: CardAction, in target: Conversation? = nil, fromNotification: Bool = false) {
        guard let conversation = target ?? current, let pending = conversation.pendingAnswer else { return }
        let session = conversation.session
        let request = pending.request
        let byUser: AuditDecider = fromNotification ? .notification : .user
        switch (action, pending.kind) {
        case (.allow(let rules), .permission):
            session.allow(request, rules: rules)
            if !rules.isEmpty {
                audit(request, allowed: true, by: .allowSimilar(rules: RuleSuggestion.offered(rules).map(\.rule)), in: conversation)
            } else {
                audit(request, allowed: true, by: byUser, in: conversation)
            }
            // The request's row folds to its answer; without a row (it never had one), a note says it instead.
            if !answered(request, rules.isEmpty ? .allowed : .allowedAlways, in: conversation), !rules.isEmpty {
                let names = RuleSuggestion.offered(rules).map(\.rule).joined(separator: ", ")
                append("Allowed similar requests: \(names)\n", ChatStyle.note, to: conversation)
            }
            // The tool runs now: the working line names it again.
            if let id = request.toolUseID, let call = conversation.turnToolCalls[id] {
                setDoing(WorkingLine.doing(call, root: conversation.target.workingCopy.path), action: .of(tool: call.name), tool: id, in: conversation)
            }
        case (.deny(let reason), _):
            session.deny(request, message: DenyMessage.declined(reason: reason))
            audit(request, allowed: false, by: byUser, note: reason, in: conversation)
            if !answered(request, .denied, note: reason, in: conversation) {
                let why = reason.trimmingCharacters(in: .whitespacesAndNewlines)
                append("Declined: \(request.label)" + (why.isEmpty ? "" : " · \(why)") + "\n", ChatStyle.note, to: conversation)
            }
            setDoing(WorkingLine.thinking, in: conversation)
        case (.answer(let answers), .question(let questions)):
            session.respond(request, QuestionReply.allow(input: request.input, questions: questions, answers: answers))
            let summary = QuestionReply.summary(questions: questions, answers: answers)
            audit(request, allowed: true, by: byUser, note: "Answered: \(summary)", in: conversation)
            let values = answers.map { $0.isAnswered ? $0.value : "" }
            if !answeredQuery(request, .answered, answers: values, in: conversation) {
                append("You answered · \(summary)\n", ChatStyle.note, to: conversation)
            }
        case (.ownWords(let text), .question(let questions)):
            switch TypedAnswer.make(text, for: .questions(questions)) {
            case .answers(let answers): session.respond(request, QuestionReply.allow(input: request.input, questions: questions, answers: answers))
            case .decline(let message): session.deny(request, message: message)
            case .keepPlanning: return
            }
            audit(request, allowed: true, by: byUser, note: "Answered in their own words: \(text)", in: conversation)
            if !answeredQuery(request, .ownWords, note: text, in: conversation) {
                append("You answered · \(text)\n", ChatStyle.note, to: conversation)
            }
        case (.skipQuestion, .question):
            session.deny(request, message: DenyMessage.skippedQuestion)
            audit(request, allowed: false, by: byUser, note: "Skipped the question", in: conversation)
            if !answeredQuery(request, .skipped, in: conversation) {
                append("You skipped Claude's question; it will go on with its best judgement.\n", ChatStyle.note, to: conversation)
            }
        case (.approvePlan, .plan):
            session.allow(request)
            audit(request, allowed: true, by: byUser, note: "Approved the plan", in: conversation)
            // Leave plan mode explicitly; whether allowing ExitPlanMode does it by itself under -p is not verified.
            session.setPermissionMode(ClaudeSession.defaultPermissionMode)
            conversation.planFirst = false
            conversation.planModeFromToggle = false
            if !answeredQuery(request, .approved, in: conversation) {
                append("You approved the plan. Claude starts building.\n", ChatStyle.note, to: conversation)
            }
        case (.keepPlanning(let feedback), .plan), (.ownWords(let feedback), .plan):
            session.deny(request, message: DenyMessage.keepPlanning(feedback: feedback))
            audit(request, allowed: false, by: byUser, note: "Keep planning. " + feedback, in: conversation)
            let notes = feedback.trimmingCharacters(in: .whitespacesAndNewlines)
            if !answeredQuery(request, .keptPlanning, note: notes, in: conversation) {
                append("You asked Claude to keep planning" + (notes.isEmpty ? "" : " · \(notes)") + "\n", ChatStyle.note, to: conversation)
            }
        default:
            return
        }
        conversation.pendingAnswer = nil
        stateChanged(conversation)
    }

    /// The three answers on a waiting permission's row.
    enum AskButton { case yes, always, no }

    /// Answers the permission waiting in the conversation in front, as its row's button would. False when none waits
    /// (or "Always allow" is asked for and the CLI offered no rule).
    @discardableResult
    func answerWaitingPermission(_ button: AskButton) -> Bool {
        guard let conversation = current, let pending = conversation.pendingAnswer, pending.isPermission else { return false }
        switch button {
        case .yes: perform(.allow(rules: []), in: conversation)
        case .always:
            let rules = RuleSuggestion.offered(pending.request.suggestions).map(\.raw)
            guard !rules.isEmpty else { return false }
            perform(.allow(rules: rules), in: conversation)
        case .no: perform(.deny(reason: ""), in: conversation)
        }
        return true
    }

    /// ⌘↩ is Yes and ⌥⌘↩ Always allow, wherever focus is in the window, as ⌘↩ was on the card; for a question it
    /// sends the answers, for a plan it starts building. Plain Return stays the composer's: the composer is usable
    /// while a request waits, and a stray Return must not approve anything.
    func permissionKey(_ event: NSEvent) -> Bool {
        guard let conversation = current, let pending = conversation.pendingAnswer, event.charactersIgnoringModifiers == "\r" else { return false }
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if !pending.isPermission {
            guard flags == [.command] else { return false }
            confirmQuery(in: conversation)
            return true
        }
        if flags == [.command] { return answerWaitingPermission(.yes) }
        if flags == [.command, .option] { return answerWaitingPermission(.always) }
        return false
    }

    /// Esc with focus in the conversation (not in the composer, which has its own `onEscape`) is No.
    override func cancelOperation(_ sender: Any?) {
        if answerWaitingPermission(.no) { return }
        if current?.isRunning == true { stop() } else { nextResponder?.tryToPerform(#selector(cancelOperation(_:)), with: sender) }
    }

    /// Folds the request's row to its answer. What Claude does next is a new phase, so its steps start a new line
    /// under the row, and the row (now one line) stays in view. False when the request has no row.
    private func answered(_ request: PermissionRequest, _ answer: PermissionAsk.Answer, note: String? = nil, in conversation: Conversation) -> Bool {
        guard let index = conversation.transcript.answerAsk(requestID: request.requestID, answer, note: note) else { return false }
        redraw(index, in: conversation)
        if let closed = conversation.transcript.closeSteps() { redraw(closed, in: conversation) }
        scrollToEndSoon(conversation)
        return true
    }

    /// The text of a file a request would change, for its preview's line numbers and for what a Write replaces.
    /// Small text files only: the preview is read on the main thread when the request arrives.
    static func previewText(_ path: String) -> String? {
        guard let size = (try? FileManager.default.attributesOfItem(atPath: path))?[.size] as? Int, size <= 1_000_000 else { return nil }
        return try? String(contentsOfFile: path, encoding: .utf8)
    }

    /// Notification buttons answer a permission without bringing the window forward. Questions and plans need their
    /// row, so they are left waiting.
    func answer(allow: Bool, conversationID: String? = nil) {
        let conversation = conversationID.flatMap { conversations[$0] } ?? current
        guard let conversation, conversation.pendingAnswer?.isPermission == true else { return }
        perform(allow ? .allow(rules: []) : .deny(reason: ""), in: conversation, fromNotification: true)
    }
}
