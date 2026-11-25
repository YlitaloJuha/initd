import AppKit

/// What a conversation is about: a repo, or one read-only branch of it that belongs to someone else.
struct ChatTarget {
    let repo: Repo
    var readOnlyRef: String?
    var author: String?
    /// The user's home repo, when there is one: its house rules are given to the session.
    var home: URL?

    var id: String { repo.id + "@" + (readOnlyRef ?? "") }
    var isReadOnly: Bool { readOnlyRef != nil }
    var title: String { readOnlyRef ?? repo.name }
}

/// One conversation per target. Each owns its text storage and its `claude` process, so a session
/// keeps streaming while you look elsewhere and is simply there when you come back.
final class Conversation {
    let target: ChatTarget
    let storage = NSTextStorage()
    let session: ClaudeSession
    var isRunning = false
    /// What waits for the user right now: a tool to allow, a question to answer or a plan to approve. The one place
    /// to read the needs-you state of a conversation (sidebar, dock, notifications).
    var pendingAnswer: PendingAnswer?
    /// The request behind `pendingAnswer`, whatever its kind.
    var pending: PermissionRequest? { pendingAnswer?.request }
    /// The next message starts in plan mode: Claude plans, then asks (ExitPlanMode) before changing anything.
    /// Turns itself off once a plan is approved.
    var planFirst = false
    /// True while the session is in plan mode because of Plan first, so turning the toggle off puts it back.
    var planModeFromToggle = false
    var textBlockStart: Int?
    /// The folded line that stands for a run of consecutive steps, how many it stands for, and how many failed.
    var stepRange: NSRange?
    var stepCount = 0
    var stepFailures = 0
    var latestStep = ""
    /// The retry line, replaced in place while the CLI retries.
    var retryRange: NSRange?
    /// True for one turn started by the Push or Pull Request button: pushing is allowed without a prompt.
    var remoteGranted = false
    /// True once the user pressed Stop in this turn.
    var stopRequested = false
    /// What Claude is doing right now, for the window subtitle ("Thinking…", "Compacting…"); nil for plain working.
    var activity: String?
    /// A message the CLI wrote itself in this turn, so an error result saying the same is not shown twice.
    var lastCLIMessage: String?

    // What the CLI last said about the session, for the parts of the app that show it.
    /// From the latest `system/init`: model, permission mode, version, tools and commands.
    var sessionInfo: SessionInfo?
    /// The latest turn's result: cost so far, usage, context window, errors.
    var lastResult: TurnResult?
    /// The plan's usage windows, from the latest rate-limit event.
    var rateLimit: RateLimit?
    /// How full the context window is, in tokens, as of the latest model call, compaction or clear.
    var contextTokens: Int?
    /// Every message sent in this run of the app, with the uuid Claude Code stores it under (for rewind and queueing).
    var prompts: [SentPrompt] = []
    /// Lines the parser did not recognise; a newer CLI may have added something worth reading.
    var unknownLines = 0
    /// File name of the house rules this session was started with, if any.
    private(set) var houseRules: String?

    init(target: ChatTarget) {
        self.target = target
        var arguments: [String] = []
        var system: [String] = []
        if let home = target.home {
            if home != target.repo.url { arguments += ["--add-dir", home.path] }
            if let rules = HouseRules.load(from: home) {
                houseRules = rules.name
                system.append("These are the user's house rules, from their home repo at \(home.path). Follow them in every repo:\n\n\(rules.text)")
            }
            system += HomeRepo.sessionInstructions(home: home, repo: target.repo.name)
        }
        if let ref = target.readOnlyRef {
            arguments += ["--disallowedTools", "Edit", "Write", "NotebookEdit"]
            system.append(
                "The user is viewing the branch \(ref) read-only; it belongs to \(target.author ?? "a colleague"). "
                    + "Inspect it with git commands that take a ref (git log, git show, git diff main...\(ref)). "
                    + "Never check it out, modify files, commit or push."
            )
        }
        if !target.isReadOnly { system.append(GitPolicy.instruction) }
        if !system.isEmpty { arguments += ["--append-system-prompt", system.joined(separator: "\n\n")] }
        session = ClaudeSession(directory: target.repo.url, extraArguments: arguments)
    }

    /// Matches the CLI's echo of a message to the prompt it belongs to. The CLI keeps the uuid the app sent; should a
    /// version assign its own, the first unconfirmed prompt with the same text takes it.
    func confirmPrompt(uuid: String, text: String) {
        if let index = prompts.firstIndex(where: { $0.uuid == uuid }) {
            prompts[index].echoed = true
        } else if let index = prompts.firstIndex(where: { !$0.echoed && $0.text == text }) {
            prompts[index].uuid = uuid
            prompts[index].echoed = true
        }
    }
}

/// A message the user sent, and the uuid Claude Code stores it under.
struct SentPrompt: Equatable {
    var uuid: String
    let text: String
    /// True once the CLI echoed it back, which means it started working on it.
    var echoed = false
}
