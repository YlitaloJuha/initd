import Foundation

/// One session: a conversation with an agent about one repo, in one working copy. Each open one is a tab above the
/// conversation; a session started from another one (`parentID`) sits beside it (`SessionTabs`).
///
/// A session runs in its repo's own folder, or in a worktree of its own branch (`workingCopy` differs from `repo`).
/// A read-only session looks at someone else's branch (`readOnlyRef`) and never edits.
struct SessionRecord: Codable, Equatable, Identifiable {
    /// A lowercase UUID. Also the session's folder name and the key for its pins, needs-you state and audit log.
    let id: String
    /// The repo's folder (`Repo.id`).
    var repo: String
    /// Where the agent runs: the repo's folder, or a worktree of it.
    var workingCopy: String
    /// The session's own branch, when it has one (a worktree session); nil when it works on whatever the repo's
    /// folder has checked out.
    var branch: String?
    /// What the session's branch started from.
    var base: String?
    /// The session it was split off from.
    var parentID: String?
    /// The first message, on one line and cut short; empty until something is sent.
    var title: String
    let created: Date
    /// When a message was last sent; put-aside sessions are listed by it, and a repo opens on its latest.
    var lastUsed: Date
    /// The lead CLI. Saved session and fork IDs belong to this provider.
    var agent: String
    var model: String?
    var effort: String?
    /// Someone else's branch, looked at read-only, and whose it is.
    var readOnlyRef: String?
    var author: String?
    /// The agent's own session id, to resume it.
    var cliSessionID: String?
    /// For a session split off from another: the parent's agent session, copied (forked) on the first launch so this
    /// one starts knowing the conversation so far. Cleared once this session has an id of its own.
    var forkFrom: String?
    /// Put aside: listed under Earlier, its process ended.
    var archived: Bool
    /// How many messages the user sent.
    var turns: Int
    /// What the session has cost so far in US dollars, by Claude Code's estimate: each turn's share, summed
    /// (`SessionCost`). Nil for a session saved before costs were kept, until it is worked out from its footers.
    var costUSD: Double?
    /// The files the session changed and their line counts, for the Agent Sessions tool window. Nil until a turn
    /// changes something (and for sessions saved before this was kept).
    var changes: SessionChanges?

    static let defaultAgent = "claude"

    init(id: String = UUID().uuidString.lowercased(), repo: String, workingCopy: String? = nil, branch: String? = nil, base: String? = nil,
         parentID: String? = nil, title: String = "", created: Date = Date(), lastUsed: Date? = nil, agent: String = defaultAgent,
         model: String? = nil, effort: String? = nil, readOnlyRef: String? = nil, author: String? = nil, cliSessionID: String? = nil,
         archived: Bool = false, turns: Int = 0, costUSD: Double? = nil, changes: SessionChanges? = nil) {
        self.id = id
        self.repo = repo
        self.workingCopy = workingCopy ?? repo
        self.branch = branch
        self.base = base
        self.parentID = parentID
        self.title = title
        self.created = created
        self.lastUsed = lastUsed ?? created
        self.agent = agent
        self.model = model
        self.effort = effort
        self.readOnlyRef = readOnlyRef
        self.author = author
        self.cliSessionID = cliSessionID
        self.archived = archived
        self.turns = turns
        self.costUSD = costUSD
        self.changes = changes
    }

    var isReadOnly: Bool { readOnlyRef != nil }
    /// True when the session runs in a worktree of its own, not in the repo's folder.
    var hasOwnWorkingCopy: Bool { workingCopy != repo }
    /// Nothing sent yet and nothing made for it: a draft that is never written to disk. A session with a worktree of
    /// its own is kept from the start, so its folder is never forgotten.
    var isEmpty: Bool { turns == 0 && title.isEmpty && !hasOwnWorkingCopy }

    /// What its tab and the menus call it.
    var displayTitle: String {
        if !title.isEmpty { return title }
        if let readOnlyRef { return readOnlyRef }
        if let branch, hasOwnWorkingCopy { return branch }
        return "New session"
    }

    /// "today · 3 messages": when it was last used, then how long it is.
    func detail(now: Date = Date(), calendar: Calendar = .current) -> String {
        let count = turns == 1 ? "1 message" : "\(turns) messages"
        return ArchivedConversation.day(lastUsed, now: now, calendar: calendar) + " · " + count
    }

    /// Takes in a message the user sent: the first one names the session.
    mutating func noteSent(_ text: String, at date: Date = Date()) {
        if title.isEmpty { title = ConversationArchive.title(from: text) }
        turns += 1
        lastUsed = date
    }
}

/// Which sessions a repo opens on, which are put aside, and which idle processes end. Pure functions over a list, so
/// they can be tested. The open sessions' order, as tabs, is `SessionTabs`.
enum SessionOrder {
    /// A repo's sessions put aside, most recently used first.
    static func archived(_ records: [SessionRecord], repo: String) -> [SessionRecord] {
        records.filter { $0.repo == repo && $0.archived }.sorted(by: newestFirst)
    }

    /// The session a repo opens on: its most recently used own session (not read-only, not put aside, not a draft).
    static func latest(_ records: [SessionRecord], repo: String) -> SessionRecord? {
        records.filter { $0.repo == repo && !$0.archived && !$0.isReadOnly && !$0.isEmpty }.sorted(by: newestFirst).first
    }

    /// How many sessions keep an idle agent process. Each is a few hundred megabytes; an ended one resumes on its next
    /// message.
    static let idleProcessLimit = 4

    /// Which idle processes to end: those of the sessions shown least recently, beyond `limit`. Only idle sessions
    /// are passed in; one that works or waits for an answer always keeps its process.
    static func idleToEnd(_ idle: [(id: String, lastShown: Date)], limit: Int = idleProcessLimit) -> [String] {
        idle.sorted { ($0.lastShown, $0.id) > ($1.lastShown, $1.id) }.dropFirst(limit).map(\.id).sorted()
    }

    static func newestFirst(_ a: SessionRecord, _ b: SessionRecord) -> Bool {
        (a.lastUsed, a.id) > (b.lastUsed, b.id)
    }
}
