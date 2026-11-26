import Foundation

/// Every number the model watcher decides by, in one place. Conservative on purpose: a false alarm teaches the user
/// to ignore the watcher (alert override rates and habituation in the human-in-the-loop research), so each signal has
/// a "present" level that only counts when the context is under pressure, and a higher "trips" level that counts alone.
enum DriftLimits {
    /// How many finished turns the signals look back over.
    static let window = 6

    /// The same file and range read again with no edit to it in between (`DriftSignal.Kind.rereads`), counted over
    /// the last `rereadTurns` turns only: a shared file looked up once in each of many turns is ordinary work, the
    /// same file read again and again in a short span is the loop.
    static let rereadTurns = 3
    static let rereadPresent = 4
    static let rereadTrips = 6
    /// The same call failing again with no successful edit anywhere in between (`repeatedFailure`).
    static let repeatedFailurePresent = 2
    static let repeatedFailureTrips = 3
    /// Failed tool calls in a row that have not been followed by a success yet (`failureStreak`).
    static let failureStreakPresent = 3
    static let failureStreakTrips = 5
    /// Edits that put back exactly what an earlier edit replaced, not asked for by the user (`revertedEdit`).
    static let revertedEditPresent = 1
    static let revertedEditTrips = 2
    /// Corrections, denials, stops and undos by the user in the last `steeringTurns` turns (`steering`). Claude Code's
    /// own guidance: after two failed corrections, start again with a better prompt.
    static let steeringTurns = 4
    static let steeringPresent = 2
    static let steeringTrips = 3
    /// Below this many earlier turns there is no baseline to compare the recent rate with.
    static let steeringBaselineTurns = 4
    /// A call a rule refused (a deny rule, a read-only conversation) attempted again (`deniedRetry`).
    static let deniedRetryPresent = 1
    static let deniedRetryTrips = 2

    /// Context pressure. The owner's default is 800,000 tokens; it is a setting. A smaller window counts as under
    /// pressure from this share of it, so the threshold can be reached on every model.
    static let contextTokens = 800_000
    static let contextShare = 0.8
    /// Each compaction summarises away detail; from this many, the session counts as under pressure.
    static let compactionsPressure = 2

    /// The judge: at most this many calls per conversation, with at least this many turns between them.
    static let judgeCalls = 3
    static let turnsBetweenJudgeCalls = 3
    /// After the watcher's compact, this many turns are watched for the signals coming back.
    static let observeTurns = 3

    /// The judge's digest: never more than this many characters, and this many recent turns.
    static let digestCharacters = 12_000
    static let digestTurns = 5
    /// Turns kept in memory per conversation; older ones only count towards the steering baseline.
    static let keptTurns = 40
}

// MARK: - What the watcher keeps of a session

/// One top-level tool call, as the signals need it. Subagents' calls are left out: they run in their own context.
struct DriftCall: Equatable {
    var id: String
    var name: String
    /// What the call acted on: the file for Read and the edit tools, the command for Bash, else its input as JSON.
    var target: String
    /// Read only: "offset:limit", empty for the whole file.
    var range = ""
    /// The text pairs an Edit or MultiEdit replaces, kept only to spot an edit that is put back.
    var edits: [DriftEdit] = []
    /// Nil until the result arrives.
    var failed: Bool?
    /// Refused by the user or by a rule; a refusal is not a failure of the call.
    var denied = false
    /// A call a rule refused earlier, attempted again.
    var retriesDenied = false
    /// Compactions before this call in the conversation, so reads before a compaction do not count after it.
    var epoch = 0

    var key: String { name + "|" + target }
    var isEdit: Bool { DriftWatch.editTools.contains(name) }
    var succeeded: Bool { failed == false && !denied }
}

struct DriftEdit: Equatable {
    var old: String
    var new: String
}

/// What the user did to steer a turn.
enum DriftSteering: String, Equatable {
    case correction, denial, interrupt, undo
}

/// One turn: the user's message to the result.
struct DriftTurn: Equatable {
    var number: Int
    var prompt: String
    var steering: [DriftSteering] = []
    var calls: [DriftCall] = []
    /// The final text of Claude's reply.
    var reply: String?
    var costUSD: Double?
    var durationMs: Int?
    var contextTokens: Int?
}

// MARK: - Signals

/// One symptom, counted.
struct DriftSignal: Equatable {
    enum Kind: String, CaseIterable, Codable {
        case rereads, repeatedFailure, failureStreak, revertedEdit, steering, deniedRetry

        /// The name in "Not useful" menus and Settings.
        var title: String {
            switch self {
            case .rereads: return "Re-reading an unchanged file"
            case .repeatedFailure: return "The same call failing again"
            case .failureStreak: return "Failures in a row"
            case .revertedEdit: return "Edits put back"
            case .steering: return "Corrections from you"
            case .deniedRetry: return "Retrying a refused action"
            }
        }
    }

    var kind: Kind
    var count: Int
    /// What it is about: a file name or a command, when there is one.
    var subject: String?
    /// Past the level that counts on its own.
    var trips: Bool

    /// The reason in plain words, for the status bar and the card: "read cart.ts 6 times without changing it".
    var reason: String {
        switch kind {
        case .rereads: return "read \(subject ?? "a file") \(count) times without changing it"
        case .repeatedFailure: return "\(subject ?? "the same call") failed \(count) times, nothing changed between"
        case .failureStreak: return "\(count) failed tool calls in a row"
        case .revertedEdit: return count == 1 ? "1 edit put back an earlier edit" : "\(count) edits put back earlier edits"
        case .steering: return "you corrected or stopped Claude \(count) times in \(DriftLimits.steeringTurns) turns"
        case .deniedRetry: return "retried a refused action \(count) " + (count == 1 ? "time" : "times") + (subject.map { " (\($0))" } ?? "")
        }
    }

    /// The same in a few words, for the status bar: "cart.ts read 6×".
    var short: String {
        switch kind {
        case .rereads: return "\(subject ?? "a file") read \(count)×"
        case .repeatedFailure: return "\(subject ?? "a call") failed \(count)×"
        case .failureStreak: return "\(count) failures in a row"
        case .revertedEdit: return count == 1 ? "an edit put back" : "\(count) edits put back"
        case .steering: return "\(count) corrections"
        case .deniedRetry: return "refused action retried"
        }
    }
}

/// The signals at one moment, with the context they were counted in.
struct DriftReading: Equatable {
    var signals: [DriftSignal] = []
    var contextTokens: Int?
    var contextWindow: Int?
    /// Compactions since the watcher last reset.
    var compactions = 0
    /// The context threshold in force when this was read.
    var contextThreshold = DriftLimits.contextTokens

    /// The share of the window in use, 0…1, when both are known.
    var contextShare: Double? {
        guard let contextTokens, let contextWindow, contextWindow > 0 else { return nil }
        return Double(contextTokens) / Double(contextWindow)
    }

    /// The tokens from which the context counts as full: the threshold, or `contextShare` of a window too small to
    /// reach it (a 200K window counts from 160K).
    var effectiveThreshold: Int {
        guard let contextWindow, contextWindow > 0 else { return contextThreshold }
        return min(contextThreshold, Int(Double(contextWindow) * DriftLimits.contextShare))
    }

    var contextHigh: Bool { (contextTokens ?? 0) >= effectiveThreshold }

    var pressure: Bool { contextHigh || compactions >= DriftLimits.compactionsPressure }

    /// The trigger. A signal past its own threshold counts at any context size; under pressure any signal counts.
    /// Context alone never does: degradation with length is real but task-dependent, and smallest for frontier
    /// models on code, so a full context is a reason to look harder, not a finding.
    var triggers: Bool { signals.contains(where: \.trips) || (pressure && !signals.isEmpty) }

    /// Every reason, signals first: "read cart.ts 6 times without changing it", "context 82 %".
    var reasons: [String] {
        var lines = signals.map(\.reason)
        if pressure, !signals.isEmpty {
            if contextHigh, let share = contextShare { lines.append("context \(Int((share * 100).rounded())) %") }
            else if contextHigh, let contextTokens { lines.append("context \(contextTokens / 1000)K tokens") }
            if compactions >= DriftLimits.compactionsPressure { lines.append("compacted \(compactions) times") }
        }
        return lines
    }

    /// What was counted, by kind, so a later reading can tell new evidence from what was already judged.
    var fingerprint: [String: Int] {
        var out: [String: Int] = [:]
        for signal in signals { out[signal.kind.rawValue] = max(out[signal.kind.rawValue] ?? 0, signal.count) }
        if pressure { out["pressure"] = 1 }
        return out
    }

    /// True when this reading counts something the earlier fingerprint did not, or counts more of it.
    func hasNewEvidence(since earlier: [String: Int]) -> Bool {
        signals.contains { $0.count > (earlier[$0.kind.rawValue] ?? 0) }
    }
}

// MARK: - The watch

/// Everything the watcher keeps of one conversation, fed from the stream and from what the user did, and the
/// signals counted from it. Pure and deterministic: the same events always give the same reading.
struct DriftWatch: Equatable {
    static let editTools: Set<String> = ["Edit", "Write", "MultiEdit", "NotebookEdit"]

    private(set) var turns: [DriftTurn] = []
    /// The first user message since the conversation (or its context) began: the session's goal.
    private(set) var goal: String?
    /// The plan the user approved, if any.
    private(set) var plan: String?
    /// Turns numbered below this are left out of the signals (after the watcher's compact, or `/clear`).
    private(set) var since = 1
    private(set) var compactions = 0
    private(set) var contextTokens: Int?
    private(set) var contextWindow: Int?
    private var epoch = 0
    private var open: DriftTurn?
    private var nextNumber = 1
    private var lastTotalCost: Double?
    /// Calls a rule refused, by `DriftCall.key`.
    private var refusedByRule: Set<String> = []

    init() {}

    // MARK: Feeding

    /// A message the user sent. Slash commands are not turns.
    mutating func userMessage(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.hasPrefix("/") else { return }
        closeOpenTurn()
        var turn = DriftTurn(number: nextNumber, prompt: trimmed)
        nextNumber += 1
        if goal == nil { goal = trimmed }
        if Self.isCorrection(trimmed) { turn.steering.append(.correction) }
        open = turn
    }

    /// Seeds the goal from a restored conversation, so a relaunch keeps it.
    mutating func seedGoal(_ text: String) {
        if goal == nil, !text.isEmpty { goal = text }
    }

    mutating func planApproved(_ markdown: String) { plan = markdown }

    mutating func observe(_ event: StreamEvent) {
        switch event {
        case .toolStarted(let call) where call.parentToolUseID == nil:
            var item = DriftCall(id: call.id, name: call.name, target: Self.target(call), epoch: epoch)
            if call.name == "Read" {
                let offset = call.input["offset"]?.int.map(String.init) ?? ""
                let limit = call.input["limit"]?.int.map(String.init) ?? ""
                item.range = offset.isEmpty && limit.isEmpty ? "" : offset + ":" + limit
            }
            item.edits = Self.edits(call)
            item.retriesDenied = refusedByRule.contains(item.key)
            ensureOpen()
            open?.calls.append(item)
        case .toolFinished(let outcome) where outcome.parentToolUseID == nil:
            update(outcome.toolUseID) { $0.failed = outcome.isError }
        case .permissionDenied(let denial):
            if let id = denial.toolUseID { refuse(id: id, byRule: true) }
        case .usage(let usage):
            contextTokens = usage.contextTokens
        case .compacted(let compaction):
            compactions += 1
            epoch += 1
            if let after = compaction.postTokens { contextTokens = after }
        case .conversationReset:
            clear()
        case .turnDone(let result):
            if let window = result.contextWindow { contextWindow = window }
            // A slash command (`/compact`, `/model`) is not a turn of the conversation.
            guard result.localCommand == nil else { return }
            if let tokens = result.contextTokens { contextTokens = tokens }
            ensureOpen()
            open?.reply = result.text.map { String($0.prefix(1200)) }
            open?.durationMs = result.durationMs
            open?.contextTokens = contextTokens
            if let total = result.totalCostUSD {
                open?.costUSD = max(0, total - (lastTotalCost ?? 0))
                lastTotalCost = total
            }
            if result.isInterrupted { open?.steering.append(.interrupt) }
            closeOpenTurn()
        default:
            break
        }
    }

    /// The user declined a tool call on its card.
    mutating func userDenied(toolUseID: String?) {
        ensureOpen()
        open?.steering.append(.denial)
        if let toolUseID { refuse(id: toolUseID, byRule: false) }
    }

    /// The app refused a call by a rule in code (a read-only conversation).
    mutating func ruleDenied(toolUseID: String?, toolName: String, input: [String: JSONValue]) {
        if let toolUseID, contains(toolUseID) {
            refuse(id: toolUseID, byRule: true)
        } else {
            refusedByRule.insert(toolName + "|" + Self.target(ToolCall(id: "", name: toolName, input: input)))
        }
    }

    /// The user undid the latest turn.
    mutating func turnUndone() {
        if open != nil { open?.steering.append(.undo) } else if !turns.isEmpty { turns[turns.count - 1].steering.append(.undo) }
    }

    /// After the watcher's own compact: the signals start again from the next turn. The goal and history stay.
    mutating func resetSignals() {
        closeOpenTurn()
        since = nextNumber
        compactions = 0
    }

    /// `/clear`: a new context that knows nothing.
    mutating func clear() {
        let history = turns
        self = DriftWatch()
        nextNumber = (history.last?.number ?? 0) + 1
        since = nextNumber
        turns = history // kept only for the steering baseline
    }

    // MARK: Reading

    /// The signals over the last turns, ignoring the kinds the user marked not useful.
    func reading(contextThreshold: Int = DriftLimits.contextTokens, muted: Set<DriftSignal.Kind> = []) -> DriftReading {
        var reading = DriftReading(contextTokens: contextTokens, contextWindow: contextWindow, compactions: compactions, contextThreshold: contextThreshold)
        let window = Array(turns.filter { $0.number >= since }.suffix(DriftLimits.window))
        reading.signals = Self.signals(window, history: turns).filter { !muted.contains($0.kind) }
        return reading
    }

    /// The last `count` finished turns, for the judge's digest.
    func recentTurns(_ count: Int) -> [DriftTurn] { Array(turns.suffix(count)) }

    /// Every user message so far, oldest first.
    var prompts: [String] { turns.map(\.prompt).filter { !$0.isEmpty } }

    /// True when the latest turn alone shows a signal: the drift shows in it, so undoing it is worth offering.
    var latestTurnShowsSignals: Bool {
        guard let last = turns.last, last.number >= since else { return false }
        return !Self.signals([last], history: [last]).isEmpty
    }

    // MARK: The signals

    static func signals(_ window: [DriftTurn], history: [DriftTurn]) -> [DriftSignal] {
        let calls = window.flatMap(\.calls)
        var out: [DriftSignal] = []
        if let signal = rereads(window.suffix(DriftLimits.rereadTurns).flatMap(\.calls)) { out.append(signal) }
        if let signal = repeatedFailure(calls) { out.append(signal) }
        if let signal = failureStreak(calls) { out.append(signal) }
        if let signal = revertedEdits(window) { out.append(signal) }
        if let signal = steering(window, history: history) { out.append(signal) }
        if let signal = deniedRetries(calls) { out.append(signal) }
        return out
    }

    /// Reads of the same file and range with no successful edit to that file since the previous read. A compaction
    /// starts the count again: what was read is no longer in the context, so reading it again is expected.
    static func rereads(_ calls: [DriftCall]) -> DriftSignal? {
        var counts: [String: Int] = [:]
        var best: (count: Int, path: String)?
        var epoch = calls.first?.epoch ?? 0
        for call in calls {
            if call.epoch != epoch {
                counts.removeAll()
                epoch = call.epoch
            }
            if call.isEdit, call.succeeded {
                counts = counts.filter { !$0.key.hasPrefix(call.target + "#") }
            } else if call.name == "Read", !call.denied {
                let key = call.target + "#" + call.range
                counts[key, default: 0] += 1
                if counts[key]! > (best?.count ?? 0) { best = (counts[key]!, call.target) }
            }
        }
        guard let best, best.count >= DriftLimits.rereadPresent else { return nil }
        return DriftSignal(kind: .rereads, count: best.count, subject: fileName(best.path), trips: best.count >= DriftLimits.rereadTrips)
    }

    /// The same call (same tool, same command or file and text) failing again with no successful edit anywhere in
    /// between. A success of the same call starts it again. Polling a command that succeeds is not counted.
    static func repeatedFailure(_ calls: [DriftCall]) -> DriftSignal? {
        var counts: [String: Int] = [:]
        var best: (count: Int, call: DriftCall)?
        for call in calls where !call.denied {
            if call.isEdit, call.succeeded { counts.removeAll() }
            let key = call.key + "|" + call.edits.map(\.old).joined(separator: "\u{1}")
            switch call.failed {
            case true?:
                counts[key, default: 0] += 1
                if counts[key]! > (best?.count ?? 0) { best = (counts[key]!, call) }
            case false?:
                counts[key] = 0
            case nil:
                break
            }
        }
        guard let best, best.count >= DriftLimits.repeatedFailurePresent else { return nil }
        return DriftSignal(kind: .repeatedFailure, count: best.count, subject: describe(best.call), trips: best.count >= DriftLimits.repeatedFailureTrips)
    }

    /// Failed calls in a row at the end of the window: a run that ended in a success has recovered and is not counted.
    /// Refused calls and calls without a result are passed over.
    static func failureStreak(_ calls: [DriftCall]) -> DriftSignal? {
        var streak = 0
        for call in calls where !call.denied {
            switch call.failed {
            case true?: streak += 1
            case false?: streak = 0
            case nil: break
            }
        }
        guard streak >= DriftLimits.failureStreakPresent else { return nil }
        return DriftSignal(kind: .failureStreak, count: streak, trips: streak >= DriftLimits.failureStreakTrips)
    }

    /// Successful edits that put back exactly the text an earlier successful edit to the same file replaced. Not
    /// counted in a turn the user started with a correction: then putting it back was asked for.
    static func revertedEdits(_ window: [DriftTurn]) -> DriftSignal? {
        var earlier: [(file: String, edit: DriftEdit)] = []
        var count = 0
        for turn in window {
            let asked = turn.steering.contains(.correction)
            for call in turn.calls where call.isEdit && call.succeeded {
                for edit in call.edits where !edit.old.isEmpty || !edit.new.isEmpty {
                    if !asked, earlier.contains(where: { $0.file == call.target && $0.edit.new == edit.old && $0.edit.old == edit.new }) { count += 1 }
                    earlier.append((call.target, edit))
                }
            }
        }
        guard count >= DriftLimits.revertedEditPresent else { return nil }
        return DriftSignal(kind: .revertedEdit, count: count, trips: count >= DriftLimits.revertedEditTrips)
    }

    /// Corrections, denials, stops and undos in the last `steeringTurns` turns. It trips only when the recent rate
    /// is higher than earlier in the session (when there is enough of a session to compare with).
    static func steering(_ window: [DriftTurn], history: [DriftTurn]) -> DriftSignal? {
        let recent = Array(window.suffix(DriftLimits.steeringTurns))
        guard let first = recent.first?.number else { return nil }
        let count = recent.reduce(0) { $0 + $1.steering.count }
        guard count >= DriftLimits.steeringPresent else { return nil }
        let before = history.filter { $0.number < first }
        var rising = true
        if before.count >= DriftLimits.steeringBaselineTurns {
            let earlierRate = Double(before.reduce(0) { $0 + $1.steering.count }) / Double(before.count)
            rising = Double(count) / Double(recent.count) > earlierRate
        }
        return DriftSignal(kind: .steering, count: count, trips: count >= DriftLimits.steeringTrips && rising)
    }

    /// Calls a rule refused, attempted again.
    static func deniedRetries(_ calls: [DriftCall]) -> DriftSignal? {
        let retries = calls.filter(\.retriesDenied)
        guard retries.count >= DriftLimits.deniedRetryPresent else { return nil }
        return DriftSignal(kind: .deniedRetry, count: retries.count, subject: retries.last.map(describe), trips: retries.count >= DriftLimits.deniedRetryTrips)
    }

    // MARK: Corrections

    /// Openers that mark a message as a correction of what Claude did. Deliberately few and specific: "No tests yet,
    /// add them" is not a correction, "No, use the other API" is; "Stop the server" and "Undo the migration" are
    /// requests, so neither word is here (an Undo turn the user clicks is counted on its own).
    static let correctionOpeners = [
        "no,", "no.", "no!", "nope", "wrong", "that's wrong", "that is wrong", "that's not", "that is not", "this is wrong",
        "not what i", "i said", "i told you", "i asked", "you didn't", "you did not", "you broke", "why did you",
        "still failing", "still broken", "still not", "it still", "revert that",
    ]
    static let correctionPhrases = ["as i said", "i already said", "i already told", "like i said"]

    static func isCorrection(_ text: String) -> Bool {
        let lower = text.lowercased().replacingOccurrences(of: "’", with: "'").trimmingCharacters(in: .whitespacesAndNewlines)
        if correctionOpeners.contains(where: { opener in
            guard lower.hasPrefix(opener) else { return false }
            // A whole word: "stop" but not "stopwatch", "undo" but not "undone".
            let rest = lower.dropFirst(opener.count)
            return opener.last.map { !$0.isLetter } ?? true || rest.first.map { !$0.isLetter } ?? true
        }) { return true }
        return correctionPhrases.contains { lower.contains($0) }
    }

    // MARK: Helpers

    private mutating func ensureOpen() {
        if open == nil {
            open = DriftTurn(number: nextNumber, prompt: "")
            nextNumber += 1
        }
    }

    private mutating func closeOpenTurn() {
        guard let turn = open else { return }
        turns.append(turn)
        open = nil
        if turns.count > DriftLimits.keptTurns { turns.removeFirst(turns.count - DriftLimits.keptTurns) }
    }

    private func contains(_ id: String) -> Bool {
        open?.calls.contains { $0.id == id } == true || turns.suffix(2).contains { $0.calls.contains { $0.id == id } }
    }

    private mutating func update(_ id: String, _ change: (inout DriftCall) -> Void) {
        if let index = open?.calls.firstIndex(where: { $0.id == id }) {
            change(&open!.calls[index])
            return
        }
        for turn in turns.indices.reversed().prefix(2) {
            if let index = turns[turn].calls.firstIndex(where: { $0.id == id }) {
                change(&turns[turn].calls[index])
                return
            }
        }
    }

    private mutating func refuse(id: String, byRule: Bool) {
        var key: String?
        update(id) {
            $0.denied = true
            key = $0.key
        }
        if byRule, let key { refusedByRule.insert(key) }
    }

    /// The file for file tools, the command for Bash (spaces collapsed), else the input as sorted JSON.
    static func target(_ call: ToolCall) -> String {
        if let path = call.input["file_path"]?.string ?? call.input["notebook_path"]?.string { return TurnPaths.normal(path) }
        if call.name == "Bash", let command = call.input["command"]?.string {
            return command.split(whereSeparator: \.isWhitespace).joined(separator: " ")
        }
        var input = call.input
        input["description"] = nil
        return JSONValue.object(input).json
    }

    static func edits(_ call: ToolCall) -> [DriftEdit] {
        switch call.name {
        case "Edit":
            return [DriftEdit(old: call.input["old_string"]?.string ?? "", new: call.input["new_string"]?.string ?? "")]
        case "MultiEdit":
            return (call.input["edits"]?.array ?? []).map { DriftEdit(old: $0["old_string"]?.string ?? "", new: $0["new_string"]?.string ?? "") }
        default:
            return []
        }
    }

    static func fileName(_ path: String) -> String { (path as NSString).lastPathComponent }

    /// "npm test", "the edit to cart.ts", "WebFetch".
    static func describe(_ call: DriftCall) -> String {
        switch call.name {
        case "Bash": return call.target.count > 40 ? String(call.target.prefix(39)) + "…" : call.target
        case "Read": return "reading " + fileName(call.target)
        case _ where call.isEdit: return "the edit to " + fileName(call.target)
        default: return call.name
        }
    }
}
