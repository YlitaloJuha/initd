import Foundation

/// One state per conversation, decided from facts the app already has, and the same state on every surface: the
/// sidebar's repo rows, the reader's chip, the Dock badge, the menu bar item, notifications, catch-up and
/// Go ▸ Next That Needs You. Nothing here guesses: a state follows from whether a turn runs, what waits for an answer,
/// how the last turn ended and whether the user has looked since.
enum NeedsYou {
    /// What a conversation waits for. Only these count as "needs you" (the Dock badge, the accent).
    enum Kind: Int, Equatable, Comparable {
        case permission, question, plan

        static func < (a: Kind, b: Kind) -> Bool { a.rawValue < b.rawValue }
    }

    enum State: Equatable {
        case idle
        /// A turn is running; the latest step when there is one.
        case working(String?)
        /// Claude waits for the user: the kind and the one-line reason ("Wants to run npm test").
        case waiting(Kind, String)
        /// The turn ended in an error (or the CLI ended without a result) and the user has not looked since.
        case failed(String)
        /// The turn finished and the user has not looked since: the first line of Claude's answer.
        case ready(String)
        /// The user stopped the turn and has not looked since. Quiet: no mark, no notification.
        case stopped

        /// Needs the user now. The only states drawn in the accent and counted on the Dock.
        var needsYou: Bool { if case .waiting = self { return true } else { return false } }

        /// Worth a row in catch-up and a stop for Next That Needs You: waiting, failed or an unread result.
        var wantsAttention: Bool {
            switch self {
            case .waiting, .failed, .ready: return true
            case .idle, .working, .stopped: return false
            }
        }

        /// Precedence, most urgent first: waiting, failed, working, ready, stopped, idle. A repo row shows the most
        /// urgent state among its conversations.
        var rank: Int {
            switch self {
            case .waiting: return 0
            case .failed: return 1
            case .working: return 2
            case .ready: return 3
            case .stopped: return 4
            case .idle: return 5
            }
        }

        /// The one-line reason, for a row's second line, the menu bar and accessibility. Empty when idle.
        var line: String {
            switch self {
            case .idle: return ""
            case .working(let step): return step.map { "Working · \($0)" } ?? "Working"
            case .waiting(_, let text): return text
            case .failed(let message): return message.isEmpty ? "Stopped with an error" : "Stopped: \(message)"
            case .ready(let summary): return summary.isEmpty ? "Finished" : "Finished: \(summary)"
            case .stopped: return "Stopped by you"
            }
        }
    }

    // MARK: Reason lines

    /// The reason a conversation waits, in the words of the sidebar: "Wants to run npm test", "Asks: Which database?",
    /// "Plan ready".
    static func waitingLine(_ pending: PendingAnswer) -> String {
        switch pending.kind {
        case .permission: return permissionLine(pending.request)
        case .question(let questions):
            let header = questions.first?.header.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            let question = questions.first?.question ?? ""
            return "Asks: " + (header.isEmpty ? clip(question, 50) : clip(header, 50))
        case .plan: return "Plan ready"
        }
    }

    static func kind(_ pending: PendingAnswer) -> Kind {
        switch pending.kind {
        case .permission: return .permission
        case .question: return .question
        case .plan: return .plan
        }
    }

    /// What a tool request would do, by the tool's real name.
    static func permissionLine(_ request: PermissionRequest) -> String {
        let input = request.input
        switch request.toolName {
        case "Bash":
            if let command = input["command"]?.string, !command.isEmpty { return "Wants to run " + clip(command, 60) }
        case "Edit", "Write", "MultiEdit", "NotebookEdit":
            if let path = input["file_path"]?.string ?? input["notebook_path"]?.string, !path.isEmpty {
                return "Wants to edit " + (path as NSString).lastPathComponent
            }
        case "WebFetch":
            if let address = input["url"]?.string, let host = URL(string: address)?.host { return "Wants to fetch " + host }
        case "WebSearch":
            return "Wants to search the web"
        default:
            break
        }
        return "Wants to use " + request.label
    }

    /// The first line of a text, at most `limit` characters, with an ellipsis when cut.
    static func clip(_ text: String, _ limit: Int) -> String {
        let line = text.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.first { !$0.isEmpty } ?? ""
        return line.count > limit ? String(line.prefix(limit - 1)) + "…" : line
    }

    // MARK: Facts in, states out

    /// What the app knows about one conversation at a moment. Read from `Conversation` by the window controller.
    struct Facts: Equatable {
        var id: String
        var repoID: String
        /// Repo name, or "repo · branch" for a read-only branch conversation.
        var title: String
        var isRunning: Bool
        var pending: PendingAnswer?
        var stopRequested = false
        /// The latest turn's result, as the conversation holds it (it keeps the previous one while a turn runs).
        var result: TurnResult?
        var step: String?
        /// The user is looking at this conversation right now: it is in front, in view, in an active window.
        var inFront = false
    }

    /// What a surface shows for one conversation.
    struct Entry: Equatable {
        var id: String
        var repoID: String
        var title: String
        var state: State
        /// Since when the state holds: when the wait began, the turn started or the result arrived.
        var since: Date
    }

    /// A notification to post: one per change into a state that wants attention, never twice for the same thing.
    struct Notice: Equatable {
        enum Level: Equatable { case passive, active, timeSensitive }

        var conversationID: String
        var title: String
        var body: String
        var isPermission: Bool
        var level: Level
        /// What makes this notice unique: the request for a wait, the moment for a result.
        var key: String
    }

    /// How a finished turn ended, from the result it left. `resultAtStart` is the result the conversation held when the
    /// turn began: the same value now means the CLI ended without writing one. Slash commands leave no outcome.
    static func outcome(resultAtStart: TurnResult?, result: TurnResult?, stopAsked: Bool) -> State? {
        guard let result, result != resultAtStart else {
            return stopAsked ? .stopped : .failed("Claude Code ended before the turn finished")
        }
        if result.isInterrupted || (stopAsked && result.isError) { return .stopped }
        if result.localCommand != nil { return nil }
        if result.isError { return .failed(clip(result.errorMessage ?? "", 80)) }
        return .ready(clip(result.text ?? "", 80))
    }

    /// Remembers what each conversation was doing, so that a change (a turn ending, a new request) is seen once.
    /// Feed it every conversation's facts whenever anything changes; it returns the notices to post.
    struct Tracker {
        private struct Memory {
            var wasRunning = false
            var resultAtStart: TurnResult?
            var stopAsked = false
            var outcome: State?
            var outcomeAt: Date
            var startedAt: Date
            var waitingKey: String?
            var waitingSince: Date
            var entry: Entry
        }

        private var memory: [String: Memory] = [:]
        private var posted: Set<String> = []

        init() {}

        /// Every conversation's entry, by conversation id.
        var entries: [String: Entry] { memory.mapValues(\.entry) }

        func state(of id: String) -> State { memory[id]?.entry.state ?? .idle }

        /// How many conversations wait for the user: the Dock badge.
        var needsYouCount: Int { memory.values.filter { $0.entry.state.needsYou }.count }

        @discardableResult
        mutating func update(_ facts: [Facts], now: Date) -> [Notice] {
            var notices: [Notice] = []
            var next: [String: Memory] = [:]
            for fact in facts {
                let blank = Entry(id: fact.id, repoID: fact.repoID, title: fact.title, state: .idle, since: now)
                var m = memory[fact.id] ?? Memory(outcomeAt: now, startedAt: now, waitingSince: now, entry: blank)

                if fact.isRunning && !m.wasRunning {
                    m.resultAtStart = fact.result
                    m.stopAsked = false
                    m.outcome = nil
                    m.startedAt = now
                }
                if fact.isRunning && fact.stopRequested { m.stopAsked = true }
                if !fact.isRunning && m.wasRunning {
                    m.outcome = NeedsYou.outcome(resultAtStart: m.resultAtStart, result: fact.result, stopAsked: m.stopAsked)
                    m.outcomeAt = now
                    if let notice = Self.notice(for: m.outcome, fact: fact, at: now) { notices.append(notice) }
                }
                m.wasRunning = fact.isRunning

                if let pending = fact.pending {
                    let key = fact.id + "|wait|" + pending.request.requestID
                    if key != m.waitingKey {
                        m.waitingKey = key
                        m.waitingSince = now
                        notices.append(Self.notice(for: pending, fact: fact, key: key))
                    }
                } else {
                    m.waitingKey = nil
                }
                // Looking at the conversation is reading its result.
                if fact.inFront { m.outcome = nil }

                let state = Self.state(fact, outcome: m.outcome)
                let since: Date
                switch state {
                case .waiting: since = m.waitingSince
                case .working: since = m.startedAt
                case .failed, .ready, .stopped: since = m.outcomeAt
                case .idle: since = m.entry.state == .idle ? m.entry.since : now
                }
                m.entry = Entry(id: fact.id, repoID: fact.repoID, title: fact.title, state: state, since: since)
                next[fact.id] = m
            }
            memory = next // conversations that are gone (a new session replaced them) are forgotten
            let fresh = notices.filter { !posted.contains($0.key) }
            posted.formUnion(fresh.map(\.key))
            return fresh
        }

        /// The user has seen this conversation's result (it came to the front).
        mutating func markSeen(_ id: String, now: Date = Date()) {
            guard var m = memory[id], m.outcome != nil else { return }
            m.outcome = nil
            switch m.entry.state {
            case .failed, .ready, .stopped:
                m.entry.state = .idle
                m.entry.since = now
            case .idle, .working, .waiting:
                break
            }
            memory[id] = m
        }

        /// The state a conversation is in: a wait first, then a running turn, then an unread outcome, else idle.
        static func state(_ fact: Facts, outcome: State?) -> State {
            if let pending = fact.pending { return .waiting(NeedsYou.kind(pending), NeedsYou.waitingLine(pending)) }
            if fact.isRunning { return .working(fact.step.flatMap { $0.isEmpty ? nil : $0 }) }
            return outcome ?? .idle
        }

        private static func notice(for pending: PendingAnswer, fact: Facts, key: String) -> Notice {
            let request = pending.request
            switch pending.kind {
            case .permission:
                return Notice(conversationID: fact.id, title: "\(fact.title) needs you",
                              body: "Claude wants to use \(request.label): \(StreamText.detail(request))",
                              isPermission: true, level: .timeSensitive, key: key)
            case .question(let questions):
                return Notice(conversationID: fact.id, title: "\(fact.title): Claude asks", body: questions.first?.question ?? "",
                              isPermission: false, level: .timeSensitive, key: key)
            case .plan:
                return Notice(conversationID: fact.id, title: "\(fact.title): plan ready",
                              body: "Read the plan, then start building or keep planning.", isPermission: false, level: .timeSensitive, key: key)
            }
        }

        private static func notice(for outcome: State?, fact: Facts, at now: Date) -> Notice? {
            let key = fact.id + "|end|" + String(now.timeIntervalSinceReferenceDate)
            switch outcome {
            case .ready(let summary):
                return Notice(conversationID: fact.id, title: "\(fact.title) is done", body: summary, isPermission: false, level: .passive, key: key)
            case .failed(let message):
                return Notice(conversationID: fact.id, title: "\(fact.title) stopped", body: message, isPermission: false, level: .active, key: key)
            default:
                return nil
            }
        }
    }

    // MARK: Aggregates

    /// The entry a repo row shows: the most urgent of its conversations; among equals, the one waiting longest.
    static func byRepo(_ entries: [Entry]) -> [String: Entry] {
        var result: [String: Entry] = [:]
        for entry in entries {
            guard let held = result[entry.repoID] else {
                result[entry.repoID] = entry
                continue
            }
            if (entry.state.rank, entry.since, entry.id) < (held.state.rank, held.since, held.id) { result[entry.repoID] = entry }
        }
        return result
    }

    /// The conversations worth a stop, in the order Next That Needs You visits them: waiting (oldest first), then
    /// failed, then unread results.
    static func attentionOrder(_ entries: [Entry]) -> [Entry] {
        entries.filter(\.state.wantsAttention).sorted { a, b in
            (a.state.rank, a.since, a.id) < (b.state.rank, b.since, b.id)
        }
    }

    /// The conversation after `current` in that order, wrapping round; the first when `current` is not in it.
    /// Nil when nothing wants attention, or only `current` does.
    static func next(after current: String?, in entries: [Entry]) -> String? {
        let order = attentionOrder(entries).map(\.id)
        guard !order.isEmpty else { return nil }
        guard let current, let index = order.firstIndex(of: current) else { return order[0] }
        let following = order[(index + 1) % order.count]
        return following == current ? nil : following
    }
}
