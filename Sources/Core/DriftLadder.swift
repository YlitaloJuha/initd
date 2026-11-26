import Foundation

/// What the model watcher does about a reading, one step at a time: watch; when the signals trigger, ask the judge
/// once; if it agrees, offer a focused compact (asked first by default, because a compact is lossy and cannot be
/// undone); after the compact, watch a few turns; if the signals come back, suggest what the user could do instead.
/// Suggestions never run by themselves. Pure: the conversation pane carries out the effects it returns.
struct DriftLadder: Equatable {
    enum Stage: Equatable {
        /// Nothing to show.
        case watching
        /// The judge is reading the digest.
        case judging(DriftReading)
        /// The judge agreed and a compact may help: the card asks.
        case offerCompact(DriftReading, DriftVerdict)
        /// The compact was accepted (or is automatic); `sent` once it went to the CLI.
        case compacting(DriftReading, DriftVerdict, sent: Bool)
        /// After the compact: the next turns are watched with fresh counters.
        case observing(DriftVerdict, turnsLeft: Int)
        /// The signals came back after a compact, or the judge said a compact would not help: the card suggests.
        case suggesting(DriftReading, DriftVerdict?)
        /// The signals trigger but the judge could not run (its limit, a failure): the status bar alone shows it.
        case signalsOnly(DriftReading, why: String)
    }

    enum Effect: Equatable {
        /// Ask the judge about this reading.
        case runJudge(DriftReading)
        /// Send this `/compact` to the session when it is idle.
        case sendCompact(String)
        /// The compact is done: count again from the next turn.
        case resetSignals
    }

    private(set) var stage = Stage.watching
    private(set) var judgeCalls = 0
    private(set) var judgeCostUSD = 0.0
    private(set) var compacts = 0
    /// What was counted when the judge last looked, or the user last dismissed; only more than this asks again.
    private(set) var settled: [String: Int] = [:]
    private var turnsSinceJudge = DriftLimits.turnsBetweenJudgeCalls

    init() {}

    // MARK: Inputs

    /// A turn ended. `enabled` is the Settings toggle: while it is off nothing is shown and nothing is asked.
    mutating func turnEnded(_ reading: DriftReading, enabled: Bool, autoCompact: Bool) -> [Effect] {
        turnsSinceJudge += 1
        guard enabled else {
            stage = .watching
            return []
        }
        switch stage {
        case .watching:
            return consider(reading)
        case .signalsOnly(_, let why):
            if !reading.triggers { stage = .watching } else { stage = .signalsOnly(reading, why: why) }
            return []
        case .compacting(let at, let verdict, let sent):
            // Accepted while a turn ran: it goes now.
            if !sent, let command = verdict.compactCommand { stage = .compacting(at, verdict, sent: true); return [.sendCompact(command)] }
            return []
        case .observing(let verdict, let left):
            if reading.triggers {
                stage = .suggesting(reading, verdict)
            } else {
                stage = left > 1 ? .observing(verdict, turnsLeft: left - 1) : .watching
            }
            return []
        case .judging, .offerCompact, .suggesting:
            return []
        }
    }

    /// The judge answered.
    mutating func judged(_ verdict: DriftVerdict, autoCompact: Bool) -> [Effect] {
        guard case .judging(let reading) = stage else { return [] }
        judgeCostUSD += verdict.costUSD ?? 0
        turnsSinceJudge = 0
        settled = reading.fingerprint
        guard verdict.degrading else {
            stage = .watching
            return []
        }
        guard verdict.compactHelps, compacts == 0, let command = verdict.compactCommand else {
            stage = .suggesting(reading, verdict)
            return []
        }
        if autoCompact {
            stage = .compacting(reading, verdict, sent: false)
            return [.sendCompact(command)]
        }
        stage = .offerCompact(reading, verdict)
        return []
    }

    /// The judge could not answer (failure, timeout, not signed in): the reading is shown, without a card.
    mutating func judgeFailed(_ why: String) {
        guard case .judging(let reading) = stage else { return }
        turnsSinceJudge = 0
        settled = reading.fingerprint
        stage = .signalsOnly(reading, why: why)
    }

    /// The user chose Compact on the card.
    mutating func acceptCompact() -> [Effect] {
        guard case .offerCompact(let reading, let verdict) = stage, let command = verdict.compactCommand else { return [] }
        stage = .compacting(reading, verdict, sent: false)
        return [.sendCompact(command)]
    }

    /// The pane sent the compact (it waits while a turn runs).
    mutating func compactSent() {
        if case .compacting(let reading, let verdict, _) = stage { stage = .compacting(reading, verdict, sent: true) }
    }

    /// The CLI reported the compaction the watcher asked for.
    mutating func compacted() -> [Effect] {
        guard case .compacting(_, let verdict, true) = stage else { return [] }
        compacts += 1
        settled = [:]
        stage = .observing(verdict, turnsLeft: DriftLimits.observeTurns)
        return [.resetSignals]
    }

    /// The compact the watcher asked for failed: say what else could be done.
    mutating func compactFailed() {
        guard case .compacting(let reading, let verdict, true) = stage else { return }
        stage = .suggesting(reading, verdict)
    }

    /// The user dismissed the card or the state: quiet until there is more evidence than now.
    mutating func dismiss() {
        switch stage {
        case .offerCompact(let reading, _), .suggesting(let reading, _), .signalsOnly(let reading, _), .judging(let reading):
            settled = reading.fingerprint
        case .watching, .compacting, .observing:
            break
        }
        stage = .watching
    }

    /// `/clear` or a new session: a fresh start, but the judge's calls and cost for this conversation stay counted.
    mutating func reset() {
        stage = .watching
        settled = [:]
        compacts = 0
        turnsSinceJudge = DriftLimits.turnsBetweenJudgeCalls
    }

    private mutating func consider(_ reading: DriftReading) -> [Effect] {
        guard reading.triggers, reading.hasNewEvidence(since: settled) else { return [] }
        guard judgeCalls < DriftLimits.judgeCalls else {
            stage = .signalsOnly(reading, why: "The check has run \(DriftLimits.judgeCalls) times in this conversation, its limit.")
            return []
        }
        guard turnsSinceJudge >= DriftLimits.turnsBetweenJudgeCalls else { return [] }
        judgeCalls += 1
        stage = .judging(reading)
        return [.runJudge(reading)]
    }

    // MARK: What the user sees

    /// The reading behind what is shown, if anything is.
    var reading: DriftReading? {
        switch stage {
        case .judging(let reading), .offerCompact(let reading, _), .suggesting(let reading, _), .signalsOnly(let reading, _): return reading
        case .compacting(let reading, _, _): return reading
        case .watching, .observing: return nil
        }
    }

    /// The quiet "drifting" state in the status bar and on Glim.
    var showsDrifting: Bool { reading != nil }

    /// The status bar's words: "Checking for drift", or the first sign in short ("Drifting? · cart.ts read 6×").
    /// The full reasons are in its tooltip and menu.
    var statusText: String? {
        switch stage {
        case .judging: return "Checking for drift"
        case .compacting: return "Compacting"
        default: return reading.map { "Drifting? · " + ($0.signals.first?.short ?? "signs") }
        }
    }

    /// "Checks in this conversation: 1 of 3, $0.04."
    var costLine: String {
        let cost = judgeCostUSD == 0 ? "" : judgeCostUSD < 0.01 ? ", under $0.01" : String(format: ", $%.2f", judgeCostUSD)
        return "Checks in this conversation: \(judgeCalls) of \(DriftLimits.judgeCalls)" + cost
    }
}

// MARK: - Suggestions

/// Something the user could do when a compact did not help. Each carries its reason; none runs by itself.
enum DriftSuggestion: Equatable {
    /// Claude writes a handoff (goal, decisions, open items) and a new session starts with it.
    case startFresh
    /// Break the work into pieces that each fit a fresh context.
    case splitTask
    /// Put back the files of the latest turn, where the signs showed.
    case undoLastTurn
    /// A higher effort for the next turn.
    case raiseEffort(String)

    var title: String {
        switch self {
        case .startFresh: return "Start fresh with a handoff"
        case .splitTask: return "Split the task"
        case .undoLastTurn: return "Undo last turn"
        case .raiseEffort(let level): return "Raise effort to \(level)"
        }
    }

    var reason: String {
        switch self {
        case .startFresh: return "Claude writes the goal, decisions and open items; a new session starts from that alone."
        case .splitTask: return "Smaller pieces each fit in a fresh context."
        case .undoLastTurn: return "The signs show in the last turn; this puts its files back."
        case .raiseEffort: return "More thinking may get past the step it keeps repeating. Each turn costs more."
        }
    }

    /// The effort after `level`, or nil at the top. Claude Code's default counts as medium.
    static func higherEffort(than level: String?) -> String? {
        switch level ?? "medium" {
        case "low", "medium": return "high"
        case "high": return "xhigh"
        default: return nil
        }
    }

    /// In the order that fits what the judge saw: a lost goal wants a fresh start first; a loop, a smaller task or
    /// more thinking; contradictions, the last turn undone.
    static func list(kind: DriftVerdict.Kind?, canUndoLastTurn: Bool, effort: String?) -> [DriftSuggestion] {
        var out: [DriftSuggestion] = []
        let raise = higherEffort(than: effort).map(DriftSuggestion.raiseEffort)
        switch kind {
        case .lostGoal?:
            out = [.startFresh, .splitTask]
        case .looping?:
            out = [.splitTask, .startFresh] + (raise.map { [$0] } ?? [])
        case .contradicting?:
            out = (canUndoLastTurn ? [.undoLastTurn] : []) + [.startFresh]
        default:
            out = [.startFresh, .splitTask] + (raise.map { [$0] } ?? [])
        }
        if canUndoLastTurn, !out.contains(.undoLastTurn) { out.append(.undoLastTurn) }
        return out
    }

    /// What Claude is asked to write before a fresh start. The reply goes into the new session's composer for the
    /// user to read and send.
    static let handoffRequest = """
    Write a handoff for a fresh session that will continue this work without this conversation. Use these headings: \
    Goal, Decisions (with the reason for each), Done so far, Open items, Files that matter. Keep it under 300 words, \
    plain and specific. Do not change any files.
    """

    /// The first message of the fresh session, around the handoff Claude wrote.
    static func freshStart(_ handoff: String) -> String {
        "Continue this work from the handoff below, written at the end of an earlier session.\n\n" + handoff.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Put in the composer by "Split the task", for the user to edit and send.
    static let splitRequest = "Let's split what is left of this task into smaller steps that each fit one session. List them with what each needs, and stop there."
}
