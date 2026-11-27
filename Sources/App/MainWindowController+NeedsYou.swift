import AppKit
import Combine

/// Needs you: one state per conversation (decided by `NeedsYou.Tracker` in Sources/Core) and every surface that shows
/// it: the sidebar's repo rows, the reader's chip, the Dock badge, the menu bar item, notifications, catch-up's triage
/// and Go ▸ Next That Needs You. Conversations keep running in the background; their states are read from all of them,
/// not only the one in front.
extension MainWindowController {
    /// Called once from `wire()`.
    func wireNeedsYou() {
        // Whether the user can see the conversation in front depends on the app being active.
        for name in [NSApplication.didBecomeActiveNotification, NSApplication.didResignActiveNotification] {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in self?.activityChanged() }
        }
        NotificationCenter.default.addObserver(forName: NSWindow.didDeminiaturizeNotification, object: window, queue: .main) { [weak self] _ in
            self?.activityChanged()
        }
        // Catch-up's triage is rebuilt whenever one of its sources changes.
        catchUp.$news.map { _ in () }
            .merge(with: pullRequests.$groups.map { _ in () }, HealthStore.shared.$alarms.map { _ in () }, store.$repos.map { _ in () })
            .receive(on: RunLoop.main)
            .sink { [weak self] in self?.rebuildTriage() }
            .store(in: &bag)
        deskActions.triage = { [weak self] action in self?.perform(action) }
    }

    /// The conversation the user is looking at right now: in front, in view, in a visible window of the active app.
    /// Scripts run the app in the background (`-background YES`), so there the window counts as seen.
    var frontConversationID: String? {
        guard !holdFront, let window, window.isVisible, !window.isMiniaturized,
              NSApp.isActive || UserDefaults.standard.bool(forKey: "background"),
              main.visible.conversation // the Claude tool window shows, whatever is in the editor
        else { return nil }
        return chat.current?.target.id
    }

    /// Reads every conversation's facts, moves the states on, and brings every surface up to date.
    func syncNeedsYou() {
        let front = frontConversationID
        let facts = chat.conversations.values.map { conversation -> NeedsYou.Facts in
            let target = conversation.target
            let step = conversation.activity ?? (conversation.latestStep.isEmpty ? nil : conversation.latestStep)
            // "demo · Fix the cart rounding": the repo first (Triage groups by it), then which of its sessions.
            let named = !conversation.record.title.isEmpty || target.isReadOnly
            return NeedsYou.Facts(
                id: target.id, repoID: target.repo.id, title: named ? "\(target.repo.name) · \(conversation.record.displayTitle)" : target.repo.name,
                isRunning: conversation.isRunning, pending: conversation.pendingAnswer, stopRequested: conversation.stopRequested,
                result: conversation.lastResult, step: step, inFront: target.id == front
            )
        }
        let notices = needsYou.update(facts, now: Date())
        let entries = needsYou.entries.values.sorted { $0.id < $1.id }

        var running: [Repo.ID: Bool] = [:]
        for conversation in chat.conversations.values where conversation.isRunning {
            running[conversation.target.repo.id] = (running[conversation.target.repo.id] ?? false) || conversation.pendingAnswer != nil
        }
        // A turn that ended may have written a secret: those repos are scanned again.
        for id in activity.repos.keys where running[id] == nil {
            if let repo = store.repos.first(where: { $0.id == id }) { HealthStore.shared.scanSecrets(repo, force: true) }
        }
        if activity.repos != running { activity.repos = running }
        let byRepo = NeedsYou.byRepo(entries.filter { $0.state != .idle })
        if activity.states != byRepo { activity.states = byRepo }
        if activity.conversations != entries { activity.conversations = entries }

        attention.update(entries.map { Attention.SessionLine(id: $0.id, title: $0.title, state: $0.state) })
        for notice in notices { attention.notify(notice) }
        updateGlim() // the status bar's Claude slot (MainWindowController+Glim.swift)

        // While the conversation is out of view, the reader's chip says what Claude is doing.
        let chip: ConversationChip
        switch chat.current.map({ needsYou.state(of: $0.target.id) }) ?? .idle {
        case .waiting: chip = .waiting
        case .working: chip = .working
        case .idle, .failed, .ready, .stopped: chip = .idle
        }
        reader.chip = main.conversationHidden ? chip : nil
        rebuildTriage()
    }

    // MARK: Go ▸ Next That Needs You

    /// The conversation Next That Needs You would bring forward, if any.
    var nextNeedingYou: String? {
        NeedsYou.next(after: frontConversationID ?? (main.overlay == nil ? chat.current?.target.id : nil), in: activity.conversations)
    }

    /// Go ▸ Next That Needs You (⌘J): waiting conversations first, oldest first; then failed turns; then unread results.
    @objc func showNextNeedingYou(_ sender: Any?) {
        guard let id = nextNeedingYou else { return }
        open(conversation: id)
    }

    // MARK: Catch-up

    func rebuildTriage() {
        var input = Triage.Input(viewer: pullRequests.viewer, now: Date())
        input.conversations = activity.conversations.map { Triage.Conversation(id: $0.id, title: $0.title, state: $0.state, since: $0.since) }
        input.repos = catchUp.news.map { item in
            Triage.Repo(id: item.repo.id, name: item.repo.name, branch: item.repo.branch, base: item.base, hasCommits: !item.baseSHA.isEmpty,
                        newOnBase: item.newOnBase, subjects: item.subjects, behind: item.behind, ahead: item.ahead, uncommitted: item.uncommitted)
        }
        input.pullRequests = pullRequests.closed ? [] : pullRequests.groups.flatMap(\.rows)
        input.alarms = HealthStore.shared.alarms.compactMap { id, place in
            store.repos.first { $0.id == id }.map { Triage.Alarm(repoID: id, repoName: $0.name, place: place) }
        }
        let screen = Triage.screen(input)
        if catchUp.triage != screen { catchUp.triage = screen }
        if activity.catchUpCount != screen.needsYou.count { activity.catchUpCount = screen.needsYou.count }
    }

    /// The one action of a catch-up row.
    func perform(_ action: Triage.Action) {
        switch action {
        case .answer(let id), .openConversation(let id):
            open(conversation: id)
        case .review, .openPullRequest:
            showPullRequests(nil)
        case .openOnGitHub(let url):
            NSWorkspace.shared.open(url)
        case .rebase(let id):
            if let item = catchUp.news.first(where: { $0.repo.id == id }) { deskActions.rebase?(item) }
        case .health(let id):
            if let repo = store.repos.first(where: { $0.id == id }) { showHealth(of: repo) }
        case .openRepo(let id):
            store.mode = .repos
            store.selectedID = id
        }
    }

    // MARK: Launch actions

    func needsYouLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        // "needs:permission,question,unread,failed" puts conversations in those states, one per repo (the repo in front
        // first, then by name; "question@plc-line" picks the repo). Also "plan" and "working".
        case "needs": fakeNeeds(argument)
        // "needsreport:<file>" writes what the Dock badge, the menu bar item and Go ▸ Next That Needs You show now.
        case "needsreport": writeNeedsReport(to: argument)
        case "next": showNextNeedingYou(nil)
        default: return false
        }
        return true
    }

    private func fakeNeeds(_ argument: String) {
        let active = store.activeRepo
        let repos = store.repos.sorted { a, b in
            (a.id == active?.id ? 0 : 1, a.name.lowercased()) < (b.id == active?.id ? 0 : 1, b.name.lowercased())
        }
        guard !repos.isEmpty else { return }
        holdFront = true // faking happens behind the user's back: nothing counts as seen until it is done
        var taken: [Repo.ID: Int] = [:]
        for (index, token) in argument.split(separator: ",").map(String.init).enumerated() {
            let parts = token.split(separator: "@", maxSplits: 1).map(String.init)
            let repo = parts.count > 1 ? repos.first { $0.name == parts[1] } ?? repos[index % repos.count] : repos[index % repos.count]
            let count = taken[repo.id, default: 0]
            taken[repo.id] = count + 1
            // A second state in the same repo goes to a read-only branch conversation of it.
            if count == 0 {
                chat.showRepo(repo, home: store.home?.url)
            } else {
                chat.showReadOnly(repo, ref: "review/\(parts[0])", author: "aiko", home: store.home?.url)
            }
            guard let conversation = chat.current else { continue }
            fake(parts[0], in: conversation)
        }
        holdFront = false
        showSelection()
        activityChanged()
    }

    private func fake(_ state: String, in conversation: Conversation) {
        func request(_ tool: String, _ input: [String: JSONValue]) -> PermissionRequest {
            PermissionRequest(requestID: "needs-\(state)-\(conversation.target.id)", toolName: tool, input: input, suggestions: [])
        }
        let prompts = ["permission": "Run the tests and fix what fails.", "question": "Add a cache for the order totals.",
                       "plan": "Add a health check endpoint.", "unread": "Round cart totals per line.", "failed": "Update the dependencies.",
                       "working": "Find out why the auth test is flaky."]
        chat.append((prompts[state] ?? "Look around.") + "\n", ChatStyle.prompt, to: conversation)
        conversation.isRunning = true
        chat.stateChanged(conversation)
        switch state {
        case "permission":
            conversation.pendingAnswer = PendingAnswer(request("Bash", ["command": .string("npm run build"), "description": .string("Build the app")]))
        case "question":
            let question: JSONValue = .object([
                "question": .string("Which database should the cache use?"), "header": .string("Which database?"), "multiSelect": .bool(false),
                "options": .array([.object(["label": .string("Postgres"), "description": .string("Already running in production")]),
                                   .object(["label": .string("SQLite"), "description": .string("A file next to the app")])]),
            ])
            conversation.pendingAnswer = PendingAnswer(request("AskUserQuestion", ["questions": .array([question])]))
        case "plan":
            conversation.pendingAnswer = PendingAnswer(request("ExitPlanMode", ["plan": .string("# Health check\n\n- Add `GET /health`.\n- Test it.")]))
        // A turn that ends: set directly rather than through the stream, so the fake is never saved with the conversation.
        case "unread":
            conversation.lastResult = TurnResult(subtype: "success", isError: false, text: "Cart totals are now rounded per line; 3 files changed and make test passes.",
                                                 durationMs: 42_000)
            conversation.isRunning = false
        case "failed":
            let message = "API Error: rate limited. Try again in a few minutes."
            conversation.lastResult = TurnResult(subtype: "error_during_execution", isError: true, text: message, durationMs: 9_000)
            conversation.isRunning = false
            chat.append(message + "\n", ChatStyle.error, to: conversation)
        default:
            break // working: the turn simply keeps running
        }
        chat.stateChanged(conversation)
    }

    private func writeNeedsReport(to path: String) {
        let item = NSMenuItem(title: "Next That Needs You", action: #selector(showNextNeedingYou(_:)), keyEquivalent: "")
        let lines = [
            "dock badge: " + (NSApp.dockTile.badgeLabel ?? "none"),
            "menu bar: " + attention.menuBarTitle,
            "needs you: \(needsYou.needsYouCount)",
            "catch-up count: \(activity.catchUpCount)",
            "Go ▸ Next That Needs You: " + (validateMenuItem(item) ? "enabled, opens \(nextNeedingYou ?? "-")" : "disabled"),
        ] + activity.conversations.map { "\($0.id): \($0.state.line.isEmpty ? "idle" : $0.state.line)" }
        try? (lines.joined(separator: "\n") + "\n").write(toFile: (path as NSString).expandingTildeInPath, atomically: true, encoding: .utf8)
    }
}
