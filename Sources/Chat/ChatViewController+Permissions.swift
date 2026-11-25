import AppKit

/// What happens when Claude asks to use a tool: the rules that answer at once, and the prompt that waits for the user.
extension ChatViewController {
    private static let questionRefusal = "initd cannot show AskUserQuestion to the user yet, so nobody saw the question and nothing was chosen. "
        + "Ask it in plain text in your reply instead, then wait for the user's answer."
    private static let planRefusal = "initd cannot show a plan for approval yet, so the user has not seen or approved this plan. "
        + "Set the plan out in your reply instead, then wait for the user to say whether to go ahead."

    func permissionRequested(_ request: PermissionRequest, in conversation: Conversation) {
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

    func alwaysAllowPending() {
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
}
