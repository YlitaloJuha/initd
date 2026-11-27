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
        case _ where forbiddenByRepo(request, in: conversation) != nil:
            // The home repo's rules for this repo: a file it may not have is refused, never asked about.
            let rule = forbiddenByRepo(request, in: conversation) ?? ""
            session.deny(request, message: RepoPolicy.refusal(rule))
            audit(request, allowed: false, by: .repoRule(rule: rule), in: conversation)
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

    /// The home repo's rule a request breaks by writing a file this repo may not have, or nil.
    private func forbiddenByRepo(_ request: PermissionRequest, in conversation: Conversation) -> String? {
        let policy = conversation.policy
        guard !policy.forbiddenFiles.isEmpty else { return nil }
        let root = conversation.target.workingCopy.path
        switch request.toolName {
        case "Write", "Edit", "MultiEdit", "NotebookEdit":
            let path = request.input["file_path"]?.string ?? request.input["notebook_path"]?.string ?? ""
            return path.isEmpty ? nil : policy.forbidden(path, root: root)
        case "Bash":
            return request.input["command"]?.string.flatMap { policy.forbiddenWrite(in: $0, root: root) }
        default:
            return nil
        }
    }

    private func wait(for pending: PendingAnswer, in conversation: Conversation) {
        if case .plan(let plan) = pending.kind, let markdown = plan.markdown {
            // The plan goes in the transcript, where it can be read at length and stays afterwards.
            append("Claude's plan\n", ChatStyle.note, to: conversation)
            append(ChatStyle.markdown(markdown), to: conversation)
            append("\n", ChatStyle.body, to: conversation)
        }
        conversation.pendingAnswer = pending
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
                let names = RuleSuggestion.offered(rules).map(\.rule).joined(separator: ", ")
                append("Allowed similar requests: \(names)\n", ChatStyle.note, to: conversation)
                audit(request, allowed: true, by: .allowSimilar(rules: RuleSuggestion.offered(rules).map(\.rule)), in: conversation)
            } else {
                audit(request, allowed: true, by: byUser, in: conversation)
            }
        case (.deny(let reason), _):
            session.deny(request, message: DenyMessage.declined(reason: reason))
            audit(request, allowed: false, by: byUser, note: reason, in: conversation)
            let why = reason.trimmingCharacters(in: .whitespacesAndNewlines)
            append("Declined: \(request.label)" + (why.isEmpty ? "" : " · \(why)") + "\n", ChatStyle.note, to: conversation)
        case (.answer(let answers), .question(let questions)):
            session.respond(request, QuestionReply.allow(input: request.input, questions: questions, answers: answers))
            let summary = QuestionReply.summary(questions: questions, answers: answers)
            audit(request, allowed: true, by: byUser, note: "Answered: \(summary)", in: conversation)
            append("You answered · \(summary)\n", ChatStyle.note, to: conversation)
        case (.skipQuestion, .question):
            session.deny(request, message: DenyMessage.skippedQuestion)
            audit(request, allowed: false, by: byUser, note: "Skipped the question", in: conversation)
            append("You skipped Claude's question; it will go on with its best judgement.\n", ChatStyle.note, to: conversation)
        case (.approvePlan, .plan):
            session.allow(request)
            audit(request, allowed: true, by: byUser, note: "Approved the plan", in: conversation)
            // Leave plan mode explicitly; whether allowing ExitPlanMode does it by itself under -p is not verified.
            session.setPermissionMode(ClaudeSession.defaultPermissionMode)
            conversation.planFirst = false
            conversation.planModeFromToggle = false
            append("You approved the plan. Claude starts building.\n", ChatStyle.note, to: conversation)
        case (.keepPlanning(let feedback), .plan):
            session.deny(request, message: DenyMessage.keepPlanning(feedback: feedback))
            audit(request, allowed: false, by: byUser, note: "Keep planning. " + feedback, in: conversation)
            let notes = feedback.trimmingCharacters(in: .whitespacesAndNewlines)
            append("You asked Claude to keep planning" + (notes.isEmpty ? "" : " · \(notes)") + "\n", ChatStyle.note, to: conversation)
        default:
            return
        }
        conversation.pendingAnswer = nil
        stateChanged(conversation)
    }

    /// Notification buttons answer a permission without bringing the window forward. Questions and plans need the
    /// card, so they are left waiting.
    func answer(allow: Bool, conversationID: String? = nil) {
        let conversation = conversationID.flatMap { conversations[$0] } ?? current
        guard let conversation, conversation.pendingAnswer?.isPermission == true else { return }
        perform(allow ? .allow(rules: []) : .deny(reason: ""), in: conversation, fromNotification: true)
    }
}
