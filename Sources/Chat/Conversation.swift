import AppKit

/// Which session a conversation is: its repo, where it runs, and whether it only looks at someone else's branch.
/// The changing parts of a session (title, turns, model) live in `Conversation.record`.
struct ChatTarget {
    let repo: Repo
    /// The session's id (`SessionRecord.id`): the key for its conversation, files, pins and needs-you state.
    let sessionID: String
    var readOnlyRef: String?
    var author: String?
    /// Where the agent runs: the repo's folder, or the session's own worktree.
    let workingCopy: URL

    init(repo: Repo, session: SessionRecord) {
        self.repo = repo
        sessionID = session.id
        readOnlyRef = session.readOnlyRef
        author = session.author
        workingCopy = URL(fileURLWithPath: session.workingCopy)
    }

    var id: String { sessionID }
    var isReadOnly: Bool { readOnlyRef != nil }
    var title: String { readOnlyRef ?? repo.name }
}

extension ChatTarget {
    /// What this conversation's prompt is assembled from (the same reading as `launch`).
    var sessionInputs: SessionInputs {
        let branch = readOnlyRef.map { ReadOnlyBranch(ref: $0, author: author, base: "main") }
        return SessionSources.inputs(repo: repo.url, readOnly: branch)
    }
}

/// One conversation per session. Each owns its transcript, its rows' cache and its `claude` process, so a session
/// keeps streaming while you look elsewhere and is simply there when you come back.
final class Conversation {
    let target: ChatTarget
    /// The session as its tab shows it; `onRecordChange` keeps the index (and the disk) current.
    var record: SessionRecord { didSet { if record != oldValue { onRecordChange?(self) } } }
    var onRecordChange: ((Conversation) -> Void)?
    /// When it last came to the front; idle processes of the sessions shown least recently end first.
    var lastShown = Date()
    /// Commits Claude was asked to reword (the commit-summaries rule): once each, never in a loop.
    var rewordAsked: Set<String> = []
    /// The conversation as entries (prompts, steps, replies, notes, pictures); each is one row in the table.
    let transcript = Transcript()
    /// The rows' rendered text, heights and pictures, kept while the conversation lives.
    let rows = TranscriptRowCache()
    /// The running turn's tool calls by id, so a result can be matched to the file its call read or wrote.
    var turnToolCalls: [String: ToolCall] = [:]
    let session: ChatSession
    var provider: ChatProvider { record.provider }
    var unsentText = ""
    var isRunning = false
    /// What waits for the user right now: a tool to allow, a question to answer or a plan to approve. The one place
    /// to read the needs-you state of a conversation (sidebar, dock, notifications).
    var pendingAnswer: PendingAnswer?
    /// The request behind `pendingAnswer`, whatever its kind.
    var pending: PermissionRequest? { pendingAnswer?.request }
    /// A waiting question's answers picked so far and its row's fields and buttons, for the request `id`, so a row
    /// drawn again keeps them (a field keeps its text and its focus). Read through `ChatViewController.queryState`.
    var queryState: QueryState?

    final class QueryState {
        let id: String
        var draft: QuestionDraft?
        var views: [String: NSView] = [:]

        init(id: String, draft: QuestionDraft?) {
            self.id = id
            self.draft = draft
        }
    }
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
    /// What Claude is doing now in a few words, for the working line ("Running make test", "Thinking"), and the
    /// tool call it describes, if any (`WorkingLine`).
    var doing: String?
    var doingToolID: String?
    /// What Glim acts out beside the working line while it says `doing`.
    var doingAction: Glim.Action = .thinking
    /// The running total the CLI's current process last reported, so each turn's share of it can be told.
    var processCost = ProcessCost()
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

    /// Everything this session started with: the appended prompt and the launch arguments.
    let launch: SessionLaunch
    /// What the prompt was assembled from, read once, so a relaunch gives Claude the same prompt (and keeps the cache).
    private let inputs: SessionInputs

    // Composer controls and status.
    /// The model and effort chosen for this conversation, kept in its session record; nil follows Settings.
    var meta: ConversationMeta {
        get { ConversationMeta(model: record.model, effort: record.effort) }
        set {
            record.model = newValue.model
            record.effort = newValue.effort
        }
    }
    /// The latest `get_context_usage` reply.
    var contextUsage: ContextUsage?
    /// The CLI's live phrase for the running turn (`system/task_summary`), cleared when it says so.
    var taskSummary: String?
    /// One-off attachments for the next message (a file and lines from the reader); shown as chips, removable.
    var attachments: [ContextItem] = []
    var sentExtras = TurnExtras()
    var council: CouncilReview?
    var rules: FolderRules { FolderRules.load(target.repo.id) }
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

    init(target: ChatTarget, record: SessionRecord) {
        self.target = target
        self.record = record
        // Built in one place, `SessionAssembler`.
        inputs = target.sessionInputs
        launch = SessionAssembler.launch(inputs)
        let inputs = inputs
        var launchOptions: (String) -> LaunchOptions = { _ in LaunchOptions() }
        switch record.provider {
        case .claude:
            session = ClaudeSession(directory: target.workingCopy) { mode in SessionAssembler.launch(inputs, launchOptions(mode)) }
        case .codex:
            session = CodexSession(folder: target.workingCopy, inputs: inputs) { launchOptions("") }
        }
        launchOptions = { [weak self] mode in self?.launchOptions(permissionMode: mode) ?? LaunchOptions(permissionMode: mode) }
    }

    /// The model the next launch asks for: this conversation's choice, else Settings (or `-model haiku`), else nil
    /// for Claude Code's own default.
    /// A `-model` or `-effort` launch argument wins over everything, so a test run asked for Haiku never runs on a
    /// bigger model a conversation chose earlier.
    var chosenModel: String? { provider == .codex ? meta.model : Self.launchArgument(Settings.model) ?? meta.model ?? Self.nonEmpty(UserDefaults.standard.string(forKey: Settings.model)) }
    var chosenEffort: String? { provider == .codex ? meta.effort : Self.launchArgument(Settings.effort) ?? meta.effort ?? Self.nonEmpty(UserDefaults.standard.string(forKey: Settings.effort)) }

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
            permissionMode: permissionMode,
            tools: InitdToolServer.shared.access(session: target.sessionID, readOnly: target.readOnlyRef != nil)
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
            // Plan usage is the account's: the newest any session reported, not only this one's.
            fiveHour: provider == .codex ? rateLimit?.fiveHour : PlanUsageStore.shared.current.windows.fiveHour,
            sevenDay: provider == .codex ? rateLimit?.sevenDay : PlanUsageStore.shared.current.windows.sevenDay,
            provider: provider
        )
    }

    private static func nonEmpty(_ text: String?) -> String? {
        guard let text, !text.isEmpty else { return nil }
        return text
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
