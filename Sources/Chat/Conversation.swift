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

extension ChatTarget {
    /// What this conversation's prompt is assembled from (the same reading as `launch`).
    var sessionInputs: SessionInputs {
        let branch = readOnlyRef.map { ReadOnlyBranch(ref: $0, author: author, base: "main") }
        return SessionSources.inputs(repo: repo.url, home: home, readOnly: branch)
    }
}

/// One conversation per target. Each owns its text storage and its `claude` process, so a session
/// keeps streaming while you look elsewhere and is simply there when you come back.
final class Conversation {
    let target: ChatTarget
    let storage = NSTextStorage()
    /// The conversation as entries (prompts, steps, replies, notes); `storage` is their rendering.
    let transcript = Transcript()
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
    /// Messages typed while Claude works, sent when the turn ends or steered into it (ChatViewController+Queue.swift).
    var queue = MessageQueue()
    /// Lines the parser did not recognise; a newer CLI may have added something worth reading.
    var unknownLines = 0
    /// File name of the house rules this session was started with, if any.
    private(set) var houseRules: String?

    /// Everything this session started with: the appended prompt (and its hash) and the launch arguments.
    let launch: SessionLaunch
    /// What the prompt was assembled from, read once, so a relaunch gives Claude the same prompt (and keeps the cache).
    private let inputs: SessionInputs

    // Composer controls and status.
    /// The model and effort chosen for this conversation, kept beside its transcript; nil follows Settings.
    var meta: ConversationMeta { didSet { saveMeta() } }
    /// The latest `get_context_usage` reply.
    var contextUsage: ContextUsage?
    /// The CLI's live phrase for the running turn (`system/task_summary`), cleared when it says so.
    var taskSummary: String?
    /// One-off attachments for the next message (a file and lines from the reader); shown as chips, removable.
    var attachments: [ContextItem] = []
    /// The pins this Claude session has been told about (`ContextItem.key`); nil until first needed.
    var announced: Set<String>?

    // Turn review: what the running turn did, gathered as it happens and made into a `TurnRecord` at its end.
    /// The turn being recorded: its message uuid, when it started and the git snapshot taken before it was sent.
    var recording: (id: String, started: Date, snapshot: TurnSnapshot?)?
    var turnCalls: [ToolCall] = []
    var turnOutcomes: [String: ToolOutcome] = [:]
    var turnBlocked = 0
    /// After an undo: one line of data that goes before the next message, so Claude knows its edits were taken back.
    var undoContext: String?

    // The model watcher (ChatViewController+Watcher.swift). The signals are counted whether or not it is switched on,
    // so turning it on mid-session has history to go on; nothing is shown and nothing is asked while it is off.
    var watch = DriftWatch()
    var ladder = DriftLadder()
    /// The latest judge's answer, for the card and the status menu.
    var verdict: DriftVerdict?
    /// Claude is writing a handoff: when the turn ends, a fresh session starts with it in the composer.
    var awaitingHandoff = false

    init(target: ChatTarget) {
        self.target = target
        // Built in one place, `SessionAssembler`, which the Home screen also shows.
        inputs = target.sessionInputs
        launch = SessionAssembler.launch(inputs)
        houseRules = launch.prompt.parts.first { $0.kind == .houseRules }?.source
        meta = Self.loadMeta(target)
        let inputs = inputs
        var launchOptions: (String) -> LaunchOptions = { _ in LaunchOptions() }
        session = ClaudeSession(directory: target.repo.url) { mode in SessionAssembler.launch(inputs, launchOptions(mode)) }
        launchOptions = { [weak self] mode in self?.launchOptions(permissionMode: mode) ?? LaunchOptions(permissionMode: mode) }
    }

    /// The model the next launch asks for: this conversation's choice, else Settings (or `-model haiku`), else nil
    /// for Claude Code's own default.
    /// A `-model` or `-effort` launch argument wins over everything, so a test run asked for Haiku never runs on a
    /// bigger model a conversation chose earlier.
    var chosenModel: String? { Self.launchArgument(Settings.model) ?? meta.model ?? Self.nonEmpty(UserDefaults.standard.string(forKey: Settings.model)) }
    var chosenEffort: String? { Self.launchArgument(Settings.effort) ?? meta.effort ?? Self.nonEmpty(UserDefaults.standard.string(forKey: Settings.effort)) }

    private static func launchArgument(_ key: String) -> String? {
        nonEmpty(UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)[key] as? String)
    }

    /// The options for a launch in `permissionMode`. Hooks follow "Only initd answers permission prompts"
    /// (`-ownPermissionPrompts YES`).
    func launchOptions(permissionMode: String) -> LaunchOptions {
        LaunchOptions(
            disableAllHooks: UserDefaults.standard.bool(forKey: Settings.ownPrompts),
            model: chosenModel,
            effort: chosenEffort,
            permissionMode: permissionMode
        )
    }

    /// What the status bar and the composer show about Claude for this conversation.
    var claudeStatus: ClaudeStatus {
        ClaudeStatus(
            model: sessionInfo?.model ?? contextUsage?.model ?? chosenModel,
            effort: chosenEffort,
            contextTokens: contextUsage?.totalTokens ?? contextTokens,
            contextWindow: contextUsage?.maxTokens ?? lastResult?.contextWindow,
            contextPercent: contextUsage?.percentage,
            costUSD: lastResult?.totalCostUSD,
            fiveHour: rateLimit?.fiveHour,
            sevenDay: rateLimit?.sevenDay
        )
    }

    private static func nonEmpty(_ text: String?) -> String? {
        guard let text, !text.isEmpty else { return nil }
        return text
    }

    // MARK: Meta

    private static let metaFolder: URL = {
        let folder = AppSupport.folder.appendingPathComponent("conversations")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }()

    /// Beside the transcript, named the same way (`<repo>-<hash>.meta`).
    private static func metaURL(_ target: ChatTarget) -> URL {
        var hash: UInt64 = 5381
        for byte in target.id.utf8 { hash = hash &* 33 &+ UInt64(byte) }
        return metaFolder.appendingPathComponent("\(target.repo.name)-\(String(hash, radix: 16)).meta")
    }

    private static func loadMeta(_ target: ChatTarget) -> ConversationMeta {
        (try? Data(contentsOf: metaURL(target))).flatMap { try? JSONDecoder().decode(ConversationMeta.self, from: $0) } ?? ConversationMeta()
    }

    private func saveMeta() {
        if meta == ConversationMeta() {
            try? FileManager.default.removeItem(at: Self.metaURL(target))
        } else if let data = try? JSONEncoder().encode(meta) {
            try? data.write(to: Self.metaURL(target), options: .atomic)
        }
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
