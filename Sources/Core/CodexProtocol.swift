import Foundation

/// Codex app-server v2 uses newline-delimited JSON-RPC on the local process pipes.
/// Keep the protocol and permission boundary independent of AppKit.
enum CodexProtocol {
    static func request(_ id: Int, _ method: String, _ params: [String: JSONValue] = [:]) -> JSONValue {
        .object(["id": .int(id), "method": .string(method), "params": .object(params)])
    }

    static let initialize = request(1, "initialize", ["clientInfo": .object([
        "name": .string("initd"), "title": .string("initd"), "version": .string("0.1.0")
    ])])

    static func thread(folder: String, resume: String?, fork: Bool, options: LaunchOptions,
                       instructions: String, readOnly: Bool) -> JSONValue {
        var params: [String: JSONValue] = [
            "cwd": .string(folder), "modelProvider": .string("openai"), "approvalPolicy": .string(readOnly ? "never" : "untrusted"),
            "sandbox": .string(readOnly ? "read-only" : "workspace-write"),
            "developerInstructions": .string(instructions)
        ]
        if let model = options.model { params["model"] = .string(model) }
        if let resume { params["threadId"] = .string(resume) }
        if let tools = options.tools {
            // Pass the session credential through the child environment only. The reader
            // checks per-message grants again when a tool is called.
            let reader: JSONValue = .object([
                "url": .string("http://127.0.0.1:\(tools.port)/mcp"),
                "bearer_token_env_var": .string("INITD_CHAT_MCP"),
                "enabled_tools": .array(InitdTool.offered(readOnly: true).map { .string($0.rawValue) })
            ])
            params["config"] = .object(["mcp_servers": .object(["initd": reader])])
        }
        let method = resume == nil ? "thread/start" : fork ? "thread/fork" : "thread/resume"
        return request(3, method, params)
    }

    static func turn(_ text: String, thread: String, options: LaunchOptions) -> JSONValue {
        var params: [String: JSONValue] = ["threadId": .string(thread),
            "input": .array([.object(["type": .string("text"), "text": .string(text)])])]
        if let model = options.model { params["model"] = .string(model) }
        if let effort = options.effort { params["effort"] = .string(effort) }
        return request(4, "turn/start", params)
    }

    static func approval(_ method: String, id: JSONValue, params: JSONValue) -> PermissionRequest? {
        guard method == "item/commandExecution/requestApproval" || method == "item/fileChange/requestApproval" else { return nil }
        let command = method.contains("commandExecution")
        let reason = params["reason"]?.string
        let target = command ? params["command"]?.string : params["grantRoot"]?.string
        let label = command ? "Run command" : "Allow file changes"
        // Never translate an escalation request into Claude's automatic git approval.
        return PermissionRequest(requestID: id.json, toolName: command ? "CodexCommand" : "CodexEdit",
                                 displayName: "Codex · " + label, title: target ?? label, description: reason,
                                 input: [command ? "command" : "file_path": .string(target ?? reason ?? label)],
                                 suggestions: [], toolUseID: params["itemId"]?.string)
    }

    static func decision(_ id: JSONValue, allow: Bool) -> JSONValue {
        .object(["id": id, "result": .object(["decision": .string(allow ? "accept" : "decline")])])
    }

    static func models(_ result: JSONValue) -> [ModelCatalog.Choice] {
        (result["data"]?.array ?? []).compactMap { model in
            guard model["hidden"]?.bool != true, let name = model["model"]?.string, !name.isEmpty else { return nil }
            return ModelCatalog.Choice(id: name, name: model["displayName"]?.string ?? name)
        }
    }

    static func limits(_ value: JSONValue) -> RateLimit? {
        var result = RateLimit()
        for key in ["primary", "secondary"] {
            guard let window = value[key], let used = window["usedPercent"]?.double else { continue }
            let item = RateLimit.Window(utilization: min(1, max(0, used / 100)), resetsAt: window["resetsAt"]?.int)
            switch window["windowDurationMins"]?.int {
            case 300: result.fiveHour = item
            case 10080: result.sevenDay = item
            default: break
            }
        }
        return result.fiveHour == nil && result.sevenDay == nil ? nil : result
    }

    static func end(_ turn: JSONValue) -> TurnResult {
        let status = turn["status"]?.string
        let interrupted = status == "interrupted"
        let failed = status != "completed"
        return TurnResult(subtype: failed ? "failed" : "success", isError: failed,
                          text: failed ? turn["error"]?["message"]?.string ?? "Codex did not complete the turn." : nil,
                          durationMs: turn["durationMs"]?.int, terminalReason: interrupted ? "aborted" : nil)
    }
}

/// A completed item can repeat text already streamed. Only emit the outstanding suffix.
struct CodexStream {
    private(set) var lastAnswer: String?
    private var streamed: [String: String] = [:]
    private var closed = Set<String>()

    mutating func events(_ method: String, _ params: JSONValue) -> [StreamEvent] {
        let item = params["item"] ?? .null
        guard let id = params["itemId"]?.string ?? item["id"]?.string, !closed.contains(id) else { return [] }
        let kind = item["type"]?.string
        if method == "item/agentMessage/delta", let text = params["delta"]?.string, !text.isEmpty {
            let starting = streamed[id] == nil
            streamed[id, default: ""] += text
            return starting ? [.textStart, .text(text)] : [.text(text)]
        }
        guard method == "item/started" || method == "item/completed" else { return [] }
        let done = method == "item/completed"
        if done { closed.insert(id) }
        switch kind {
        case "agentMessage", "plan":
            guard done else { return [] }
            let previous = streamed.removeValue(forKey: id) ?? ""
            let text = item["text"]?.string ?? ""
            lastAnswer = text.isEmpty ? previous : text
            var result: [StreamEvent] = []
            if previous.isEmpty && !text.isEmpty { result.append(.textStart) }
            if text.hasPrefix(previous), text != previous { result.append(.text(String(text.dropFirst(previous.count)))) }
            result.append(.blockEnd)
            return result
        case "commandExecution", "fileChange", "mcpToolCall", "webSearch":
            let failed = ["failed", "declined"].contains(item["status"]?.string ?? "")
            if done {
                let output = item["aggregatedOutput"]?.string ?? item["error"]?["message"]?.string ?? ""
                return [.toolFinished(ToolOutcome(toolUseID: id, isError: failed, excerpt: String(output.prefix(2000))))]
            }
            let name: String
            var input: [String: JSONValue] = [:]
            switch kind {
            case "commandExecution": name = "Bash"; input["command"] = item["command"]
            case "fileChange": name = "Edit"; input["file_path"] = item["changes"]?.array?.first?["path"]
            case "mcpToolCall": name = item["tool"]?.string ?? "MCP"
            default: name = "WebSearch"; input["query"] = item["query"]
            }
            return [.toolStarted(ToolCall(id: id, name: name, input: input))]
        default: return []
        }
    }
}
