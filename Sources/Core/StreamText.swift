import Foundation

/// The short lines the conversation shows for stream events: plain text only, so they can be tested here.
enum StreamText {
    /// 950, 28k, 1.2M
    static func tokens(_ count: Int) -> String {
        if count < 1000 { return "\(count)" }
        if count < 1_000_000 { return "\(Int((Double(count) / 1000).rounded()))k" }
        let millions = (Double(count) / 100_000).rounded() / 10
        return millions == millions.rounded() ? "\(Int(millions))M" : "\(millions)M"
    }

    /// "Service busy · retrying 2 of 10 in 8 s"
    static func retry(_ info: RetryInfo) -> String {
        let reason: String
        switch info.error {
        case "overloaded": reason = "Service busy"
        case "rate_limit": reason = "Rate limited"
        case "server_error": reason = "Server error"
        case "connection_error", "ssl_cert_error": reason = "Connection problem"
        case "authentication_failed": reason = "Sign-in problem"
        default: reason = info.errorStatus.map { "Request failed (\($0))" } ?? "Request failed"
        }
        let seconds = max(1, Int((Double(info.delayMs) / 1000).rounded(.up)))
        return "\(reason) · retrying \(info.attempt) of \(info.maxRetries) in \(seconds) s"
    }

    /// "Compacted · 28k → 8k tokens"
    static func compaction(_ compaction: Compaction) -> String {
        let head = compaction.trigger == "auto" ? "Compacted automatically" : "Compacted"
        guard let before = compaction.preTokens else { return head }
        guard let after = compaction.postTokens else { return "\(head) · was \(tokens(before)) tokens" }
        return "\(head) · \(tokens(before)) → \(tokens(after)) tokens"
    }

    /// The folded line for a run of steps: "→ Read · App.swift", "→ 6 steps · 1 failed · Bash · make test".
    static func steps(count: Int, failures: Int, latest: String) -> String {
        if count <= 1 { return "→ " + latest + (failures > 0 ? " · failed" : "") }
        return "→ \(count) steps" + (failures > 0 ? " · \(failures) failed" : "") + " · " + latest
    }

    /// One line for a tool call: "Read · README.md", "Bash · npm test". A subagent's step says so.
    static func describe(_ call: ToolCall) -> String {
        let base = describe(call.name, call.input)
        return call.parentToolUseID == nil ? base : "Subagent · " + base
    }

    static func describe(_ tool: String, _ input: [String: JSONValue]) -> String {
        let detail = ["file_path", "command", "pattern", "path", "url", "description", "query"].lazy.compactMap { input[$0]?.string }.first
        guard var detail else { return tool }
        if detail.hasPrefix("/") { detail = (detail as NSString).lastPathComponent }
        detail = detail.replacingOccurrences(of: "\n", with: " ")
        return "\(tool) · \(detail.prefix(80))"
    }

    /// What a permission request is about, on one line: the command, or the CLI's own description of the call.
    static func detail(_ request: PermissionRequest) -> String {
        let text = request.input["command"]?.string ?? request.description ?? request.input["file_path"]?.string ?? request.input["url"]?.string ?? ""
        return text.replacingOccurrences(of: "\n", with: " ")
    }
}
