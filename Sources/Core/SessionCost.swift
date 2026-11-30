import Foundation

/// What a session has cost so far, as the sessions list shows it. The CLI reports `total_cost_usd` as a running total
/// for its process, which starts again at zero when the process is relaunched (resuming the session, or after an idle
/// one was ended). So each turn's share is the difference from the last total of the same process, and the session's
/// cost is the sum of those shares, kept in its `SessionRecord`.
struct ProcessCost: Equatable {
    /// The latest running total the current process reported; nil until its first turn ends.
    private(set) var total: Double?

    /// This turn's share of `reported`, the running total the CLI just sent. Nil when it sent none.
    mutating func turn(reported: Double?) -> Double? {
        let share = TranscriptText.turnCost(total: reported, previousTotal: total)
        if let reported { total = reported }
        return share
    }

    /// The process ended: the next one counts from zero.
    mutating func processEnded() {
        total = nil
    }
}

enum SessionCost {
    /// The session's cost after a turn that cost `turn`. A turn with no reported cost changes nothing.
    static func adding(_ turn: Double?, to sum: Double?) -> Double? {
        guard let turn, turn > 0 else { return sum }
        return (sum ?? 0) + turn
    }

    /// For a session saved before costs were kept: the sum of its turns' footers, which have always carried each
    /// turn's cost. Zero when none did (a very old conversation, or one with no finished turn).
    static func fromFooters(_ entries: [TranscriptEntry]) -> Double {
        entries.reduce(0) { sum, entry in
            guard case .turnEnd(let footer) = entry, let cost = footer.costUSD, cost > 0 else { return sum }
            return sum + cost
        }
    }

    /// "$0.07", "$12.40", "$140"; under half a cent reads "<$0.01". Nil for nothing to show (no cost, or zero).
    static func label(_ usd: Double?) -> String? {
        guard let usd, usd > 0 else { return nil }
        if usd < 0.005 { return "<$0.01" }
        if usd >= 100 { return String(format: "$%.0f", usd) }
        return String(format: "$%.2f", usd)
    }
}

/// The live line under the running turn: "Working for 24 s · Running make test". Its parts are worded here, from the
/// stream's events, so they can be tested.
enum WorkingLine {
    /// "Working for 24 s", then what Claude is doing, when known.
    static func text(elapsed: TimeInterval, doing: String?) -> String {
        let seconds = max(0, Int(elapsed))
        let time = seconds < 60 ? "\(seconds) s" : TranscriptText.duration(ms: seconds * 1000)
        let head = "Working for \(time)"
        guard let doing, !doing.isEmpty else { return head }
        return head + " · " + doing
    }

    /// What the line says and what Glim acts out. While a permission, question or plan waits for the user, the turn is
    /// not working, so the line says only that it waits, with Glim in its waiting pose and no clock.
    static func shown(elapsed: TimeInterval, doing: String?, action: Glim.Action, waiting: Bool) -> (text: String, action: Glim.Action) {
        waiting ? (Self.waiting, .waiting) : (text(elapsed: elapsed, doing: doing), action)
    }

    /// Whether the status bar's Claude slot spells out "Waiting for you". Not while the conversation is in view: the
    /// working line above the composer says it there, and a state lives in one place. The slot keeps its accent mark.
    static func statusSaysWaiting(conversationInView: Bool) -> Bool {
        !conversationInView
    }

    static let thinking = "Thinking"
    static let replying = "Writing the reply"
    static let compacting = "Compacting the conversation"
    static let waiting = "Waiting for you"

    /// What a tool call does, in a few words: "Running make test", "Reading src/cart.ts", "Searching for TODO".
    /// `root` is the repo's folder; paths inside it read from it.
    static func doing(_ call: ToolCall, root: String?) -> String {
        let input = call.input
        let path = (input["file_path"]?.string ?? input["notebook_path"]?.string).map { PermissionCardModel.relative($0, to: root) }
        func short(_ text: String) -> String { PermissionAsk.cut(PermissionAsk.firstLine(text), to: 48) }
        let words: String
        switch call.name {
        case "Bash": words = input["command"]?.string.map { "Running " + short($0) } ?? "Running a command"
        case "BashOutput": words = "Reading a command's output"
        case "Read": words = path.map { "Reading " + short($0) } ?? "Reading a file"
        case "Edit", "MultiEdit", "NotebookEdit": words = path.map { "Editing " + short($0) } ?? "Editing a file"
        case "Write": words = path.map { "Writing " + short($0) } ?? "Writing a file"
        case "Grep": words = input["pattern"]?.string.map { "Searching for " + short($0) } ?? "Searching"
        case "Glob": words = input["pattern"]?.string.map { "Finding files " + short($0) } ?? "Finding files"
        case "LS": words = "Listing a folder"
        case "WebFetch": words = input["url"]?.string.map { "Fetching " + short(PermissionAsk.shortAddress($0)) } ?? "Fetching a page"
        case "WebSearch": words = input["query"]?.string.map { "Searching the web for " + short($0) } ?? "Searching the web"
        case "Task", "Agent": words = input["description"]?.string.map { "Running a subagent: " + short($0) } ?? "Running a subagent"
        case "TodoWrite": words = "Updating the to-do list"
        case "AskUserQuestion": words = "Asking you"
        case "ExitPlanMode": words = "Presenting the plan"
        case "Skill": words = input["skill"]?.string.map { "Using the " + short($0) + " skill" } ?? "Using a skill"
        case let name where InitdTool.named(name) != nil:
            words = InitdTool.named(name)?.doing(input) ?? name
        default:
            // An MCP tool reads "mcp__server__tool": its own name, then where it comes from.
            let parts = call.name.components(separatedBy: "__")
            words = parts.count >= 3 && parts[0] == "mcp" ? "Using \(parts[2...].joined(separator: "__")) (\(parts[1]))" : "Using \(call.name)"
        }
        return words
    }
}
