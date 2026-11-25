import AppKit

/// Previews for launch options: each puts the conversation in one state without a model call, for screenshots.
extension ChatViewController {
    /// `kind`: "" a routine command with a suggested rule, "risky" a delete, "fetch" a web page, "edit" a file edit,
    /// "long" a long command that wraps.
    func previewPermission(_ kind: String = "") {
        let request: PermissionRequest
        let prompt: String
        switch kind {
        case "risky":
            prompt = "Clean the build output and rebuild."
            request = PermissionRequest(requestID: "preview", toolName: "Bash", description: "Remove the old build folder",
                                        input: ["command": .string("rm -rf build && npm run build")], suggestions: [])
        case "fetch":
            prompt = "Check the release notes for the new API."
            request = PermissionRequest(requestID: "preview", toolName: "WebFetch", input: ["url": .string("https://example.com/docs/releases"), "prompt": .string("Summarise the breaking changes")], suggestions: [
                .object(["type": .string("addRules"), "behavior": .string("allow"), "destination": .string("session"),
                         "rules": .array([.object(["toolName": .string("WebFetch"), "ruleContent": .string("domain:example.com")])])]),
            ])
        case "edit":
            prompt = "Fix the typo in the readme."
            request = PermissionRequest(requestID: "preview", toolName: "Edit", input: ["file_path": .string("/Users/dev/demo/README.md"), "old_string": .string("teh"), "new_string": .string("the")], suggestions: [
                .object(["type": .string("setMode"), "mode": .string("acceptEdits"), "destination": .string("session")]),
            ])
        case "long":
            prompt = "Run the integration tests against the local database."
            request = PermissionRequest(requestID: "preview", toolName: "Bash", description: "Run integration tests with a fresh database",
                                        input: ["command": .string("DATABASE_URL=postgres://localhost:5432/demo_test npm run test:integration -- --runInBand --reporter=verbose --testPathPattern=src/server/routes")], suggestions: [])
        default:
            prompt = "Run the build and tell me if it passes."
            request = PermissionRequest(requestID: "preview", toolName: "Bash", description: "Build the project",
                                        input: ["command": .string("npm run build")], suggestions: [
                .object(["type": .string("addRules"), "behavior": .string("allow"), "destination": .string("localSettings"),
                         "rules": .array([.object(["toolName": .string("Bash"), "ruleContent": .string("npm run build:*")])])]),
            ])
        }
        showPreview(prompt: prompt, request: request)
    }

    func previewQuestion() {
        let option = { (label: String, description: String) -> JSONValue in .object(["label": .string(label), "description": .string(description)]) }
        let input: [String: JSONValue] = ["questions": .array([
            .object(["question": .string("Which database should the new service use?"), "header": .string("Database"), "multiSelect": .bool(false),
                     "options": .array([option("Postgres", "Matches the main app; migrations already set up"), option("SQLite", "One file, no server; fine for a prototype")])]),
            .object(["question": .string("Which checks should run before each commit?"), "header": .string("Checks"), "multiSelect": .bool(true),
                     "options": .array([option("Tests", "The unit tests, about 20 seconds"), option("Lint", "ESLint with the repo's rules"), option("Types", "tsc --noEmit")])]),
        ])]
        let request = PermissionRequest(requestID: "preview", toolName: "AskUserQuestion", input: input, suggestions: [], requiresUserInteraction: true)
        showPreview(prompt: "Set up the new billing service.", request: request)
    }

    func previewPlan() {
        let plan = """
        # Plan: add a health check endpoint

        ## Change
        1. Add `GET /health` in `src/server/routes.ts`, returning `{ status: "ok" }`.
        2. Add a test in `src/server/routes.test.ts`.

        ## Not changing
        - The existing routes and their middleware.
        """
        let request = PermissionRequest(requestID: "preview", toolName: "ExitPlanMode", input: ["plan": .string(plan)], suggestions: [])
        showPreview(prompt: "Add a health check endpoint.", request: request)
    }

    /// Writes the pane's and the card's sizes into the conversation, to check a layout at a given width.
    func measureCard() {
        view.layoutSubtreeIfNeeded()
        let card = view.subviews.compactMap { $0 as? NSStackView }.first?.arrangedSubviews.first { $0 is AnswerCard }
        let size = card.map { "\(Int($0.frame.width)) × \(Int($0.frame.height)) pt" } ?? "none"
        appendNote("Pane \(Int(view.frame.width)) pt wide; card \(size)")
    }

    private func showPreview(prompt: String, request: PermissionRequest) {
        guard let conversation = current else { return }
        append(prompt + "\n", ChatStyle.prompt, to: conversation)
        conversation.isRunning = true
        permissionRequested(request, in: conversation)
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
