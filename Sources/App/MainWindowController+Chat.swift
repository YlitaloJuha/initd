import AppKit

/// The conversation: previews and test entry points.
extension MainWindowController {
    func chatLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "permission": chat.previewPermission(argument) // "permission", or "permission:risky|fetch|edit|long"
        case "steps": chat.previewSteps()
        case "compose": chat.previewComposer(argument)
        case "send": chat.send(argument) // a second message after -initialPrompt, e.g. with a fake CLI: -open "send:/compact"
        case "newSession": chat.newSession() // as File ▸ New Session, also while a turn runs
        case "readonly": // "readonly:<ref>|<question>"
            guard !argument.isEmpty, let repo = store.selected else { break }
            let bits = argument.split(separator: "|", maxSplits: 1).map(String.init)
            chat.show(ChatTarget(repo: repo, readOnlyRef: bits[0], author: nil, home: store.home?.url))
            if bits.count > 1 { chat.send(bits[1]) }
        case "pins":
            pin(Pin(kind: .quote, title: "From house-rules.md", value: "Tests never sleep and never read the wall clock."))
            if let repo = store.activeRepo { pin(Pin(kind: .file, title: "README.md", value: repo.url.appendingPathComponent("README.md").path)) }
            pin(Pin(kind: .page, title: "CI run 88213", value: "http://localhost:8000/runs/88213"))
        case "question": chat.previewQuestion() // AskUserQuestion: two questions, one with several answers
        case "plan": chat.previewPlan() // ExitPlanMode: the plan in the transcript, the card below
        case "planfirst": chat.composer.planFirst = true; chat.current?.planFirst = true; chat.refresh()
        case "measurecard": chat.measureCard() // the pane's width and the card's size, written into the conversation
        // The conversation as a document. Start with `-freshConversation YES` so nothing saved is restored.
        case "emptystate": chat.newSession() // the empty conversation: repo, branch, what Claude starts with, suggestions
        case "transcript": chat.previewTranscript(argument) // "transcript:<fixture.jsonl>|<prompt>": a recorded stream, no CLI
        case "expandsteps": chat.previewExpandSteps(argument) // "expandsteps" opens the last steps line; "expandsteps:2" also its second step
        case "scrolltop": chat.previewScrollToTop()
        case "rememberselection": chat.previewRememberSelection(argument) // selects the text, then the menu's Remember…
        default: return false
        }
        return true
    }
}
