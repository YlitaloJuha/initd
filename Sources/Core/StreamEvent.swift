import Foundation

/// One thing the Claude Code CLI said on its stream-json output, typed. `StreamParser` turns each line into zero or
/// more of these. Field names follow what CLI 2.1.330 really printed (recordings in `scripts/fixtures/stream`).
enum StreamEvent: Equatable {
    /// `system/init`, sent again at the start of every turn and after `/clear`. Carries the session id to resume.
    case initialized(SessionInfo)
    /// `/clear`: the conversation starts again. The next `initialized` carries the new session id.
    case conversationReset(newConversationID: String)
    /// `system/status`: waiting for the model, compacting, or a permission mode change.
    case status(StatusUpdate)
    /// `system/thinking_tokens`: the model is thinking; the text itself is not sent, only an estimate of its length.
    case thinkingProgress(estimatedTokens: Int)
    /// Thinking text, when the CLI sends any (2.1.330 sends it empty, and empty text is not reported).
    case thinking(String)

    /// A reply block starts, grows and ends (top level only).
    case textStart
    case text(String)
    case blockEnd
    /// A message the CLI wrote itself rather than the model, such as "API Error: 529 …".
    case cliMessage(String, isError: Bool)
    /// The output of a slash command such as `/model` or `/context`.
    case commandOutput(String)

    /// A tool call, from the top level or from a subagent (then `parentToolUseID` is set).
    case toolStarted(ToolCall)
    /// The result of a tool call: whether it failed, and the start of its output.
    case toolFinished(ToolOutcome)
    /// Token use of one model call at the top level; its input side is how full the context is.
    case usage(CallUsage)
    /// `system/task_*`: a subagent or background task started, progressed or finished. Also `system/task_summary`
    /// (a live phrase for the running turn, in `summary`) and `system/post_turn_summary` (a summary of the turn that
    /// ended: `status` is its category, `summary` its detail, `needsAction` what the user should do, if anything).
    case task(TaskUpdate)

    /// `control_request/can_use_tool`: the CLI asks the app whether a tool may run.
    case permissionRequest(PermissionRequest)
    /// `control_cancel_request`: a permission request was answered elsewhere; drop its prompt.
    case permissionWithdrawn(requestID: String)
    /// `system/permission_denied`: a tool was refused by a rule, without asking.
    case permissionDenied(Denial)
    /// Any other request the CLI sends to the app. The app answers it with an error so the CLI never waits.
    case controlRequest(requestID: String, subtype: String)
    /// A reply to one of the app's own control requests (interrupt, set_model, get_context_usage, …).
    case controlResponse(ControlReply)

    /// `system/api_retry`: a model call failed and will be tried again.
    case retrying(RetryInfo)
    /// `system/compact_boundary`: older messages were summarised.
    case compacted(Compaction)
    /// `system/notification`: a short message from the CLI meant for the user.
    case notification(text: String, priority: String?)
    /// `rate_limit_event`: how much of the plan's usage windows is used.
    case rateLimit(RateLimit)

    /// `command_lifecycle`: a message the app sent (by its uuid) was queued, started, completed or cancelled.
    case commandLifecycle(uuid: String, state: String)
    /// The CLI's echo of a message the app sent (`--replay-user-messages`), with the uuid it is stored under.
    case userEcho(uuid: String, text: String)
    /// `result`: the turn is over.
    case turnDone(TurnResult)

    /// A line of a kind this version of the app does not know.
    case unknown(type: String, subtype: String?)
}

struct SessionInfo: Equatable {
    var sessionID: String
    var model: String?
    var permissionMode: String?
    var cliVersion: String?
    var cwd: String?
    var outputStyle: String?
    var apiKeySource: String?
    var tools: [String] = []
    var slashCommands: [String] = []
    var skills: [String] = []
    var agents: [String] = []
    var mcpServers: [MCPServer] = []
    var capabilities: [String] = []

    struct MCPServer: Equatable {
        var name: String
        var status: String?
    }
}

struct StatusUpdate: Equatable {
    /// "requesting", "compacting", or nil when idle.
    var status: String?
    /// Set when the permission mode changed ("default", "plan", "acceptEdits", …).
    var permissionMode: String?
    /// Set after a compaction ("success", …).
    var compactResult: String?
}

struct ToolCall: Equatable {
    var id: String
    var name: String
    var input: [String: JSONValue]
    /// The subagent call this one belongs to; nil at the top level.
    var parentToolUseID: String?
}

struct ToolOutcome: Equatable {
    var toolUseID: String
    var isError: Bool
    /// The first 2,000 characters of the output.
    var excerpt: String
    var parentToolUseID: String?
    /// Pictures the tool returned: Read on an image file, a screenshot from an MCP tool. CLI 2.1.330 sends each as
    /// `{"type":"image","source":{"type":"base64","media_type":"image/png","data":"…"}}` inside the result's content.
    var images: [ToolImage] = []
}

/// A picture in a tool result, decoded from the base64 the CLI sent.
struct ToolImage: Equatable {
    /// "image/png", "image/jpeg", …
    var mediaType: String
    var data: Data
}

struct CallUsage: Equatable {
    var inputTokens = 0
    var cacheCreationTokens = 0
    var cacheReadTokens = 0
    var outputTokens = 0

    /// Everything the model read for this call: how full the context window is.
    var contextTokens: Int { inputTokens + cacheCreationTokens + cacheReadTokens }
}

struct TaskUpdate: Equatable {
    /// The system subtype: "task_started", "task_progress", "task_updated" or "task_notification".
    var kind: String
    var taskID: String
    var toolUseID: String?
    var description: String?
    /// "completed", "failed", … when the task ends.
    var status: String?
    var summary: String?
    /// `post_turn_summary` only: what the user needs to do, as the CLI words it.
    var needsAction: String?
}

struct PermissionRequest: Equatable {
    var requestID: String
    /// The tool's real name ("Bash", "Edit", "mcp__server__tool"). Every rule checks this, never the display name.
    var toolName: String
    var displayName: String?
    var title: String?
    var description: String?
    var input: [String: JSONValue]
    /// The CLI's own scoped "always allow" rules for this request, as sent.
    var suggestions: [JSONValue]
    var blockedPath: String?
    var decisionReason: String?
    var toolUseID: String?
    var agentID: String?
    var requiresUserInteraction = false

    /// What to call the tool in the interface.
    var label: String { displayName ?? toolName }
}

struct Denial: Equatable {
    var toolName: String
    var toolUseID: String?
    var reason: String?
    var message: String?
}

struct ControlReply: Equatable {
    var requestID: String
    var ok: Bool
    var payload: JSONValue?
    var error: String?
}

struct RetryInfo: Equatable {
    var attempt: Int
    var maxRetries: Int
    var delayMs: Int
    var errorStatus: Int?
    /// The CLI's category: "overloaded", "rate_limit", "server_error", "connection_error", "authentication_failed", …
    var error: String?
}

struct Compaction: Equatable {
    /// "manual" for /compact, "auto" when the context filled up.
    var trigger: String?
    var preTokens: Int?
    var postTokens: Int?
}

struct RateLimit: Equatable {
    var status: String?
    var rateLimitType: String?
    var resetsAt: Int?
    var isUsingOverage: Bool?
    var fiveHour: Window?
    var sevenDay: Window?

    struct Window: Equatable {
        /// 0…1
        var utilization: Double
        /// Seconds since 1970.
        var resetsAt: Int?
        var status: String?
    }
}

struct TurnResult: Equatable {
    /// "success", "error_max_turns", "error_max_budget_usd", "error_during_execution", …
    var subtype: String
    var isError: Bool
    /// The final text (also the output of a slash command).
    var text: String?
    var errors: [String] = []
    var numTurns: Int?
    var durationMs: Int?
    /// Cumulative for the process, so the latest value replaces the previous one; never add them up.
    var totalCostUSD: Double?
    var usage: CallUsage?
    /// How full the context was after the turn's last model call; nil when the turn made no call.
    var contextTokens: Int?
    var modelUsage: [String: ModelUsage] = [:]
    var permissionDenials: [Denial] = []
    /// The slash command this result belongs to ("model", "compact", "clear", …).
    var localCommand: String?
    var terminalReason: String?
    var stopReason: String?
    var sessionID: String?
    /// Distinguish successive Codex results with identical text and duration.
    var clientTurnID: String?

    struct ModelUsage: Equatable {
        var inputTokens: Int?
        var outputTokens: Int?
        var cacheReadInputTokens: Int?
        var cacheCreationInputTokens: Int?
        var costUSD: Double?
        var contextWindow: Int?
        var maxOutputTokens: Int?
    }

    /// The size of the context window of the model that did the work.
    var contextWindow: Int? { modelUsage.values.compactMap(\.contextWindow).max() }

    /// True when the user stopped the turn.
    var isInterrupted: Bool { terminalReason?.hasPrefix("aborted") == true }

    /// What to tell the user when the turn failed: the CLI's own words when it gave any.
    var errorMessage: String? {
        guard isError else { return nil }
        if let text = text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty { return text }
        let joined = errors.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }.joined(separator: "\n")
        if !joined.isEmpty { return joined }
        switch subtype {
        case "error_max_turns": return "Stopped after the turn limit."
        case "error_max_budget_usd": return "Stopped at the spending limit."
        case "error_during_execution": return "Claude Code stopped with an error."
        default: return "Claude Code reported an error (\(subtype))."
        }
    }
}
