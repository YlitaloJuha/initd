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
            // The fixture repo's own file, so the preview carries its line numbers.
            let cart = (current?.target.workingCopy.path ?? "/Users/dev/demo") + "/src/cart.ts"
            prompt = "Round each line of the cart to whole cents."
            request = PermissionRequest(requestID: "preview", toolName: "Edit", description: "Round each line to whole cents before multiplying", input: [
                "file_path": .string(cart),
                "old_string": .string("  return Math.round(price * quantity * 100) / 100;"),
                "new_string": .string("  const cents = Math.round(price * 100);\n  return (cents * quantity) / 100;"),
            ], suggestions: [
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

    /// Opens the latest answered permission back to its preview, as a click on its line does. Waits for one to be
    /// answered (a fake turn answered by `answerask`), checking every half second for up to a minute.
    func previewOpenAsk(query: Bool = false, tries: Int = 120) {
        guard let conversation = current else { return }
        let entries = conversation.transcript.entries
        let answered: (TranscriptEntry) -> Bool = { entry in
            switch entry {
            case .ask(let ask): !query && ask.isAnswered
            case .query(let asked): query && asked.isAnswered
            default: false
            }
        }
        if let index = entries.indices.last(where: { answered(entries[$0]) }) {
            conversation.transcript.expanded.insert(index)
            redraw(index, in: conversation)
            return
        }
        guard tries > 0 else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.previewOpenAsk(query: query, tries: tries - 1) }
    }

    /// Answers the question or plan waiting in front, step by step as its keys and buttons would (launch action
    /// `answerquery`). Waits for one, checking every half second for up to a minute.
    func previewAnswerQuery(_ steps: [String], after delay: Double, tries: Int = 120) {
        guard let conversation = current, let pending = conversation.pendingAnswer, !pending.isPermission,
              let index = conversation.transcript.query(requestID: pending.request.requestID)?.index else {
            guard tries > 0 else { return }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.previewAnswerQuery(steps, after: delay, tries: tries - 1) }
            return
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self, weak conversation] in
            guard let self, let conversation, conversation.pending?.requestID == pending.request.requestID else { return }
            for step in steps {
                let (name, value) = step.firstIndex(of: "=").map { (String(step[..<$0]), String(step[step.index(after: $0)...])) } ?? (step, "")
                switch name {
                case "send", "approve": self.confirmQuery(in: conversation)
                case "skip": self.perform(.skipQuestion, in: conversation)
                case "keep": self.perform(.keepPlanning(feedback: value), in: conversation)
                case "words": self.send(value, in: conversation)
                case "other":
                    let state = self.queryState(pending, in: conversation)
                    guard let draft = state.draft, let other = state.views[TranscriptRenderer.otherKey(draft.focused)] as? OtherRow else { continue }
                    other.text = value
                    NotificationCenter.default.post(name: NSControl.textDidChangeNotification, object: other.field.field)
                default:
                    if let number = Int(name) { self.pickNumber(number, row: index, in: conversation) }
                }
            }
        }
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

    private func showPreview(prompt: String, request: PermissionRequest) {
        guard let conversation = current else { return }
        startTurn(prompt, in: conversation)
        conversation.isRunning = true
        permissionRequested(request, in: conversation)
    }

    func previewComposer(_ text: String) {
        composer.text = text.replacingOccurrences(of: "\\n", with: "\n")
    }

    /// A finished turn: a prompt, four steps (one failed and retried), a short reply and the footer.
    func previewSteps() {
        guard let conversation = current else { return }
        startTurn("Find out why the auth test is flaky.", in: conversation)
        conversation.isRunning = true
        let calls: [(String, [String: JSONValue], String, Bool)] = [
            ("Read", ["file_path": .string("/Users/dev/demo/auth/session_test.go")], "func TestSessionExpiry(t *testing.T) {\n\tstart := time.Now()\n\ttime.Sleep(990 * time.Millisecond)\n\t…", false),
            ("Grep", ["pattern": .string("time.Sleep"), "path": .string("auth")], "auth/session_test.go:14", false),
            ("Read", ["file_path": .string("/Users/dev/demo/auth/session.go")], "func (s *Session) Expired() bool {\n\treturn time.Now().After(s.expires)\n}", false),
            ("Bash", ["command": .string("go test ./auth -count=30"), "description": .string("Run the auth tests 30 times")], "--- FAIL: TestSessionExpiry (1.00s)\nFAIL\nFAIL\tdemo/auth\t31.2s", true),
        ]
        for (index, call) in calls.enumerated() {
            let id = "preview-\(index)"
            handle(StreamEvent.toolStarted(ToolCall(id: id, name: call.0, input: call.1)), in: conversation)
            handle(StreamEvent.toolFinished(ToolOutcome(toolUseID: id, isError: call.3, excerpt: call.2)), in: conversation)
        }
        handle(StreamEvent.textStart, in: conversation)
        handle(StreamEvent.text("The test compares token expiry against the real clock, so a slow machine tips it over.\n\n"
            + "Pass a clock into `Session` instead of calling `time.Now()` inside `Expired`, then the test can move time itself."), in: conversation)
        handle(StreamEvent.blockEnd, in: conversation)
        handle(StreamEvent.turnDone(TurnResult(subtype: "success", isError: false, durationMs: 14_200, totalCostUSD: 0.042)), in: conversation)
    }

    /// The finished turn of `previewSteps` with a review block under it: three files (one changed by a command), a
    /// failed test run and the flags they raise. No CLI, so "Undo turn" shows as unavailable.
    func previewReviewBlock() {
        previewSteps()
        guard let conversation = current else { return }
        var record = TurnRecord(id: "preview", started: Date().addingTimeInterval(-14), ended: Date(), durationMs: 14_200)
        record.files = [
            TurnFile(path: "auth/session.go", added: 6, removed: 2, byTool: true),
            TurnFile(path: "auth/session_test.go", added: 9, removed: 3, byTool: true),
            TurnFile(path: "go.sum", added: 2, removed: 0, byTool: false),
        ]
        record.commands = [TurnCommand(command: "go test ./auth -count=30", failed: true, isTest: true, excerpt: "--- FAIL: TestSessionExpiry (1.00s)\nFAIL")]
        record.flags = TurnFlags.compute(record)
        add(.review(record), to: conversation)
    }

    /// Plays a recorded stream (`scripts/fixtures/stream/*.jsonl`) straight into the conversation, without a CLI.
    /// `argument`: "<path>|<prompt>". Lines that are instructions for the fake CLI are skipped.
    func previewTranscript(_ argument: String) {
        guard let conversation = current else { return }
        let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
        guard let path = parts.first, let text = try? String(contentsOfFile: path, encoding: .utf8) else {
            appendNote("No stream at \(argument)")
            return
        }
        startTurn(parts.count > 1 ? parts[1] : "Show me", in: conversation)
        conversation.isRunning = true
        var parser = StreamParser()
        for line in text.split(separator: "\n") where !line.contains("\"fake\":") {
            for event in parser.parse(String(line)) {
                if case .permissionRequest = event { continue } // a card would wait for an answer nobody gives
                handle(event, in: conversation)
            }
        }
    }

    /// Opens the last steps group, and one of its steps (1-based) to its input and output.
    func previewExpandSteps(_ argument: String) {
        guard let conversation = current else { return }
        let transcript = conversation.transcript
        guard let index = transcript.entries.lastIndex(where: { $0.kind == .steps }) else { return }
        transcript.expanded.insert(index)
        if let step = Int(argument), step > 0 { transcript.openSteps.insert("\(index)/\(step - 1)") }
        redraw(index, in: conversation)
    }

    /// Scrolls the transcript to its top, to picture the start of a long conversation.
    func previewScrollToTop() {
        table.scrollRowToVisible(0)
    }

    /// Scrolls to a fraction of the way down (0…1), to picture the middle of a long conversation.
    func previewScroll(to fraction: Double) {
        view.layoutSubtreeIfNeeded()
        let clip = scrollView.contentView
        let y = (table.frame.height - clip.bounds.height) * CGFloat(min(1, max(0, fraction)))
        clip.scroll(to: NSPoint(x: 0, y: y))
        scrollView.reflectScrolledClipView(clip)
    }

    /// A long conversation without a model: a recorded stream played `times` times, each as its own turn.
    /// `argument`: "<path>|<times>".
    func previewLongTranscript(_ argument: String) {
        let parts = argument.split(separator: "|").map(String.init)
        guard let path = parts.first else { return }
        let times = parts.count > 1 ? Int(parts[1]) ?? 20 : 20
        let started = Date()
        for turn in 1...max(1, times) {
            previewTranscript("\(path)|Turn \(turn): run it again and tell me what happened.")
            guard let conversation = current, conversation.isRunning else { continue }
            handle(StreamEvent.turnDone(TurnResult(subtype: "success", isError: false, durationMs: 4_200, totalCostUSD: nil)), in: conversation)
        }
        NSLog("initd: long transcript of %d turns (%d rows) built in %.0f ms", times, current?.transcript.entries.count ?? 0, Date().timeIntervalSince(started) * 1000)
    }

    // MARK: Find and selection

    /// `find:<text>`: the find bar open on `text`, its matches counted, and a second later the first one selected and
    /// in view, as Return in the bar would. Then `findnext` and `findprevious` are ⌘G and ⇧⌘G. The bar takes its
    /// text from the shared find pasteboard when it opens (typing cannot be simulated here), so this sets it, as Use
    /// Selection for Find does.
    func previewFind(_ text: String) {
        let pasteboard = NSPasteboard(name: .find)
        pasteboard.clearContents()
        pasteboard.setString(text, forType: .string)
        selector.perform(.showFindInterface)
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in self?.selector.perform(.nextMatch) }
    }

    /// `selectacross:<from>|<to>`: selects from the first `from` to the end of the first `to` after it, as a drag
    /// from one to the other would, and shows its start.
    func previewSelectAcross(_ argument: String) {
        guard let conversation = current else { return }
        let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
        guard parts.count == 2 else { return }
        let corpus = TranscriptCorpus(rows: conversation.transcript.entries.indices.map { shownText($0, in: conversation) })
        let from = corpus.string.range(of: parts[0])
        guard from.location != NSNotFound else { return appendNote("Nothing in the transcript reads “\(parts[0])”") }
        let after = NSRange(location: from.location, length: corpus.string.length - from.location)
        let to = corpus.string.range(of: parts[1], options: [], range: after)
        guard to.location != NSNotFound else { return appendNote("Nothing after it reads “\(parts[1])”") }
        view.window?.makeFirstResponder(table)
        selector.select(corpus.selection(of: NSRange(location: from.location, length: NSMaxRange(to) - from.location)))
        selector.reveal(NSRange(location: from.location, length: 0))
    }

    /// `selectall`: Select All in the conversation.
    func previewSelectAll() {
        view.window?.makeFirstResponder(table)
        selector.selectAll()
    }

    /// `copyselection:<file>`: what Copy would put on the pasteboard, written to `file` instead.
    func writeSelection(to file: String) {
        try? selector.selectedText.write(toFile: file, atomically: true, encoding: .utf8)
    }

    // MARK: Measures

    /// Times opening the conversation in front the way a restore does: its saved form decoded, then shown from
    /// nothing (no rendered rows, no heights) at its end and drawn once. Written to `file`.
    func measureOpen(to file: String) {
        guard let conversation = current, let data = conversation.transcript.encoded() else { return }
        let started = Date()
        let entries = Transcript.decode(data) ?? []
        let decoded = Date()
        // As `restore` and `show(session:)` do it.
        conversation.rows.forgetAll(rows: entries.count)
        selector.reset()
        table.reloadData()
        view.layoutSubtreeIfNeeded()
        scrollToEnd()
        settleRowHeights()
        scrollToEnd()
        view.window?.displayIfNeeded()
        let painted = Date()
        let report = """
        rows: \(entries.count), saved: \(data.count / 1024) KB
        decode ms: \(String(format: "%.1f", decoded.timeIntervalSince(started) * 1000))
        first paint ms: \(String(format: "%.1f", painted.timeIntervalSince(decoded) * 1000)) (reload, layout, scroll to end, draw)
        """
        try? report.write(toFile: file, atomically: true, encoding: .utf8)
    }

    /// Writes how long scrolling through the whole conversation takes, row by row from the top, to `file`: a rough
    /// measure of how smoothly a long conversation scrolls (each step lays out the rows that come into view).
    func measureScrolling(to file: String) {
        view.layoutSubtreeIfNeeded()
        let clip = scrollView.contentView
        let step = max(1, clip.bounds.height / 4)
        var y: CGFloat = 0
        var frames: [Double] = []
        // The end moves while scrolling: rows coming into view replace their estimated heights with real ones.
        while y < table.frame.height - clip.bounds.height {
            let start = Date()
            clip.scroll(to: NSPoint(x: 0, y: y))
            scrollView.reflectScrolledClipView(clip)
            table.displayIfNeeded()
            view.window?.displayIfNeeded()
            frames.append(Date().timeIntervalSince(start) * 1000)
            y += step
        }
        let sorted = frames.sorted()
        let report = """
        rows: \(table.numberOfRows), height: \(Int(table.frame.height)) pt, steps of \(Int(step)) pt: \(frames.count)
        per step ms: median \(String(format: "%.2f", sorted.isEmpty ? 0 : sorted[sorted.count / 2])), \
        p95 \(String(format: "%.2f", sorted.isEmpty ? 0 : sorted[min(sorted.count - 1, sorted.count * 95 / 100)])), \
        max \(String(format: "%.2f", sorted.last ?? 0))
        """
        try? report.write(toFile: file, atomically: true, encoding: .utf8)
    }
}
