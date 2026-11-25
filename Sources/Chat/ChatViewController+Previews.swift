import AppKit

/// Previews for launch options: each puts the conversation in one state without a model call, for screenshots.
extension ChatViewController {
    func previewPermission() {
        guard let conversation = current else { return }
        append("Run the build and tell me if it passes.\n", ChatStyle.prompt, to: conversation)
        conversation.isRunning = true
        conversation.pending = PermissionRequest(requestID: "preview", toolName: "Bash", input: ["command": .string("npm run build")], suggestions: [])
        stateChanged(conversation)
    }

    func previewComposer(_ text: String) {
        composer.text = text.replacingOccurrences(of: "\\n", with: "\n")
    }

    func previewSteps() {
        guard let conversation = current else { return }
        append("Find out why the auth test is flaky.\n", ChatStyle.prompt, to: conversation)
        for step in ["Read · session_test.go", "Grep · time.Sleep", "Read · session.go", "Bash · go test ./auth -count=30"] { addStep(step, in: conversation) }
        handle(StreamEvent.text("The test compares token expiry against the real clock, so a slow machine tips it over."), in: conversation)
        handle(StreamEvent.blockEnd, in: conversation)
        save(conversation)
    }
}
