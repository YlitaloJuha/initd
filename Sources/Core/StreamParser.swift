import Foundation

/// Turns the Claude Code CLI's stream-json output into typed events, one line at a time.
///
/// It keeps a little state between lines, so that each fact reaches the app exactly once:
/// - text that streamed as deltas is not repeated when the whole message follows, and text that arrives only as a
///   whole message (a synthetic CLI message, or a session without partial messages) is still reported;
/// - a slash command's output is reported once, whether it came as a message, a replayed line or only in the result;
/// - the context size of the turn's last model call goes into its result.
/// Only top-level text is reported; a subagent's steps are reported with their parent tool call.
struct StreamParser {
    /// Messages whose text arrived as deltas.
    private var streamedMessages = Set<String>()
    private var currentMessageID: String?
    /// Index of the top-level text block that is open, so only its end is reported.
    private var openTextBlock: Int?
    private var reportedUsage = Set<String>()
    private var lastCallUsage: CallUsage?
    private var commandOutputThisTurn = false
    private var compactedThisTurn = false

    init() {}

    mutating func parse(_ line: String) -> [StreamEvent] {
        guard let data = line.data(using: .utf8),
              let raw = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let type = raw["type"] as? String
        else { return [] }
        let object = JSONValue(raw)
        let parent = object["parent_tool_use_id"]?.string

        switch type {
        case "system": return system(object)
        case "stream_event": return parent == nil ? streamEvent(object["event"] ?? .null) : []
        case "assistant": return assistant(object, parent: parent)
        case "user": return user(object, parent: parent)
        case "control_request": return [controlRequest(object)]
        case "control_cancel_request": return [.permissionWithdrawn(requestID: object["request_id"]?.string ?? "")]
        case "control_response": return [controlResponse(object["response"] ?? .null)]
        case "rate_limit_event": return [.rateLimit(rateLimit(object["rate_limit_info"] ?? .null))]
        case "conversation_reset": return [.conversationReset(newConversationID: object["new_conversation_id"]?.string ?? "")]
        case "command_lifecycle": return [.commandLifecycle(uuid: object["command_uuid"]?.string ?? "", state: object["state"]?.string ?? "")]
        case "result": return result(object)
        case "keep_alive": return []
        default: return [.unknown(type: type, subtype: object["subtype"]?.string)]
        }
    }

    // MARK: System lines

    private mutating func system(_ o: JSONValue) -> [StreamEvent] {
        let subtype = o["subtype"]?.string
        switch subtype {
        case "init":
            return [.initialized(SessionInfo(
                sessionID: o["session_id"]?.string ?? "",
                model: o["model"]?.string,
                permissionMode: o["permissionMode"]?.string,
                cliVersion: o["claude_code_version"]?.string,
                cwd: o["cwd"]?.string,
                outputStyle: o["output_style"]?.string,
                apiKeySource: o["apiKeySource"]?.string,
                tools: strings(o["tools"]),
                slashCommands: strings(o["slash_commands"]),
                skills: strings(o["skills"]),
                agents: strings(o["agents"]),
                mcpServers: (o["mcp_servers"]?.array ?? []).compactMap { server in
                    server["name"]?.string.map { SessionInfo.MCPServer(name: $0, status: server["status"]?.string) }
                },
                capabilities: strings(o["capabilities"])
            ))]
        case "status":
            return [.status(StatusUpdate(status: o["status"]?.string, permissionMode: o["permissionMode"]?.string, compactResult: o["compact_result"]?.string))]
        case "thinking_tokens":
            return [.thinkingProgress(estimatedTokens: o["estimated_tokens"]?.int ?? 0)]
        case "compact_boundary":
            compactedThisTurn = true
            let meta = o["compact_metadata"]
            return [.compacted(Compaction(trigger: meta?["trigger"]?.string, preTokens: meta?["pre_tokens"]?.int, postTokens: meta?["post_tokens"]?.int))]
        case "api_retry":
            return [.retrying(RetryInfo(
                attempt: o["attempt"]?.int ?? 0,
                maxRetries: o["max_retries"]?.int ?? 0,
                delayMs: o["retry_delay_ms"]?.int ?? 0,
                errorStatus: o["error_status"]?.int,
                error: o["error"]?.string
            ))]
        case "local_command_output":
            return commandOutput(o["content"]?.string ?? "")
        case "permission_denied":
            return [.permissionDenied(Denial(
                toolName: o["tool_name"]?.string ?? "",
                toolUseID: o["tool_use_id"]?.string,
                reason: o["decision_reason"]?.string,
                message: o["message"]?.string
            ))]
        case "notification":
            guard let text = o["text"]?.string, !text.isEmpty else { return [] }
            return [.notification(text: text, priority: o["priority"]?.string)]
        case "task_started", "task_progress", "task_updated", "task_notification":
            return [.task(TaskUpdate(
                kind: subtype ?? "",
                taskID: o["task_id"]?.string ?? "",
                toolUseID: o["tool_use_id"]?.string,
                description: o["description"]?.string,
                status: o["status"]?.string ?? o["patch"]?["status"]?.string,
                summary: o["summary"]?.string
            ))]
        case "task_summary":
            // A short live phrase for what the turn is doing; `detail` is null when it clears.
            return [.task(TaskUpdate(kind: "task_summary", taskID: "", summary: o["detail"]?.string))]
        case "post_turn_summary":
            // A summary of the turn that just ended, pointing at the assistant message it summarises.
            return [.task(TaskUpdate(
                kind: "post_turn_summary",
                taskID: o["summarizes_uuid"]?.string ?? "",
                status: o["status_category"]?.string,
                summary: o["status_detail"]?.string,
                needsAction: o["needs_action"]?.string
            ))]
        case "ui_invalidate", "background_tasks_changed", "hook_started", "hook_progress", "hook_response":
            return [] // for the CLI's own screen, or about hooks initd switches off
        default:
            return [.unknown(type: "system", subtype: subtype)]
        }
    }

    // MARK: Streaming

    private mutating func streamEvent(_ event: JSONValue) -> [StreamEvent] {
        switch event["type"]?.string {
        case "message_start":
            currentMessageID = event["message"]?["id"]?.string
            return []
        case "content_block_start":
            guard event["content_block"]?["type"]?.string == "text" else { return [] }
            openTextBlock = event["index"]?.int
            if let id = currentMessageID { streamedMessages.insert(id) }
            let text = event["content_block"]?["text"]?.string ?? ""
            return text.isEmpty ? [.textStart] : [.textStart, .text(text)]
        case "content_block_delta":
            let delta = event["delta"]
            switch delta?["type"]?.string {
            case "text_delta":
                let text = delta?["text"]?.string ?? ""
                return text.isEmpty ? [] : [.text(text)]
            case "thinking_delta":
                let text = delta?["thinking"]?.string ?? ""
                return text.isEmpty ? [] : [.thinking(text)]
            default:
                return [] // tool input as partial JSON, signatures: the whole message carries what is needed
            }
        case "content_block_stop":
            guard let open = openTextBlock, event["index"]?.int == open else { return [] }
            openTextBlock = nil
            return [.blockEnd]
        case "message_delta", "message_stop", "ping":
            return []
        default:
            return [.unknown(type: "stream_event", subtype: event["type"]?.string)]
        }
    }

    // MARK: Messages

    private mutating func assistant(_ o: JSONValue, parent: String?) -> [StreamEvent] {
        let message = o["message"] ?? .null
        let blocks = message["content"]?.array ?? []
        let id = message["id"]?.string ?? ""

        // Written by the CLI itself, not the model: a slash command's output, or a notice such as an API error.
        if message["model"]?.string == "<synthetic>" {
            let text = blocks.compactMap { $0["type"]?.string == "text" ? $0["text"]?.string : nil }.joined(separator: "\n")
            if o["local_command_run"] != nil || o["local_command_source"] != nil { return commandOutput(text) }
            guard parent == nil, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return [] }
            let isError = o["is_api_error_message"]?.bool == true || o["error"]?.string != nil
            return [.cliMessage(text, isError: isError)]
        }

        var events: [StreamEvent] = []
        if parent == nil, let usage = message["usage"], !id.isEmpty, !reportedUsage.contains(id) {
            reportedUsage.insert(id)
            let call = callUsage(usage)
            lastCallUsage = call
            events.append(.usage(call))
        }
        let streamed = streamedMessages.contains(id)
        for block in blocks {
            switch block["type"]?.string {
            case "tool_use":
                events.append(.toolStarted(ToolCall(
                    id: block["id"]?.string ?? "",
                    name: block["name"]?.string ?? "",
                    input: block["input"]?.object ?? [:],
                    parentToolUseID: parent
                )))
            case "text" where parent == nil && !streamed:
                // Text that never streamed: show it whole.
                let text = block["text"]?.string ?? ""
                if !text.isEmpty { events += [.textStart, .text(text), .blockEnd] }
            case "thinking" where parent == nil && !streamed:
                let text = block["thinking"]?.string ?? ""
                if !text.isEmpty { events.append(.thinking(text)) }
            default:
                break
            }
        }
        return events
    }

    private mutating func user(_ o: JSONValue, parent: String?) -> [StreamEvent] {
        let content = o["message"]?["content"]
        if o["isReplay"]?.bool == true {
            let text = content?.string ?? (content?.array ?? []).compactMap { $0["type"]?.string == "text" ? $0["text"]?.string : nil }.joined(separator: "\n")
            for tag in ["local-command-stdout", "local-command-stderr"] where text.hasPrefix("<\(tag)>") {
                let inner = text.replacingOccurrences(of: "<\(tag)>", with: "").replacingOccurrences(of: "</\(tag)>", with: "")
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                // "/compact" echoes "Compacted"; the compaction itself already said so, with numbers.
                if compactedThisTurn && inner.hasPrefix("Compacted") { return [] }
                return commandOutput(inner)
            }
            return [.userEcho(uuid: o["uuid"]?.string ?? "", text: text)]
        }
        // Tool results. Other user lines (a subagent's prompt, the interrupt marker, a compaction summary) say nothing
        // the app shows.
        return (content?.array ?? []).compactMap { block in
            guard block["type"]?.string == "tool_result" else { return nil }
            let output = block["content"]
            let text = output?.string ?? (output?.array ?? []).compactMap { $0["type"]?.string == "text" ? $0["text"]?.string : nil }.joined(separator: "\n")
            let images = (output?.array ?? []).compactMap(Self.image)
            return .toolFinished(ToolOutcome(
                toolUseID: block["tool_use_id"]?.string ?? "",
                isError: block["is_error"]?.bool == true,
                excerpt: String(text.prefix(2000)),
                parentToolUseID: parent,
                images: images
            ))
        }
    }

    /// An image block in a tool result. Only base64 sources carry the picture; a URL source would need a fetch.
    private static func image(_ block: JSONValue) -> ToolImage? {
        guard block["type"]?.string == "image", let source = block["source"], source["type"]?.string == "base64",
              let encoded = source["data"]?.string, let data = Data(base64Encoded: encoded, options: .ignoreUnknownCharacters)
        else { return nil }
        return ToolImage(mediaType: source["media_type"]?.string ?? "image/png", data: data)
    }

    private mutating func commandOutput(_ text: String) -> [StreamEvent] {
        commandOutputThisTurn = true
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? [] : [.commandOutput(trimmed)]
    }

    // MARK: Control

    private func controlRequest(_ o: JSONValue) -> StreamEvent {
        let id = o["request_id"]?.string ?? ""
        let request = o["request"] ?? .null
        let subtype = request["subtype"]?.string ?? ""
        guard subtype == "can_use_tool" else { return .controlRequest(requestID: id, subtype: subtype) }
        let reason: String?
        switch request["decision_reason"] {
        case nil, .null?: reason = nil
        case .string(let text)?: reason = text
        case let other?: reason = other.json
        }
        return .permissionRequest(PermissionRequest(
            requestID: id,
            toolName: request["tool_name"]?.string ?? "",
            displayName: request["display_name"]?.string,
            title: request["title"]?.string,
            description: request["description"]?.string,
            input: request["input"]?.object ?? [:],
            suggestions: request["permission_suggestions"]?.array ?? [],
            blockedPath: request["blocked_path"]?.string,
            decisionReason: reason,
            toolUseID: request["tool_use_id"]?.string,
            agentID: request["agent_id"]?.string,
            requiresUserInteraction: request["requires_user_interaction"]?.bool == true
        ))
    }

    private func controlResponse(_ response: JSONValue) -> StreamEvent {
        .controlResponse(ControlReply(
            requestID: response["request_id"]?.string ?? "",
            ok: response["subtype"]?.string == "success",
            payload: response["response"],
            error: response["error"]?.string
        ))
    }

    private func rateLimit(_ info: JSONValue) -> RateLimit {
        func window(_ value: JSONValue?) -> RateLimit.Window? {
            guard let value, let utilization = value["utilization"]?.double else { return nil }
            return RateLimit.Window(utilization: utilization, resetsAt: value["resetsAt"]?.int, status: value["status"]?.string)
        }
        let windows = info["unifiedWindows"]
        return RateLimit(
            status: info["status"]?.string,
            rateLimitType: info["rateLimitType"]?.string,
            resetsAt: info["resetsAt"]?.int,
            isUsingOverage: info["isUsingOverage"]?.bool,
            fiveHour: window(windows?["five_hour"]),
            sevenDay: window(windows?["seven_day"])
        )
    }

    // MARK: Result

    private mutating func result(_ o: JSONValue) -> [StreamEvent] {
        var events: [StreamEvent] = []
        let text = o["result"]?.string
        let localCommand = o["local_command"]?.string
        // A slash command whose output came only in the result.
        if localCommand != nil, !commandOutputThisTurn, let text { events += commandOutput(text) }

        let numTurns = o["num_turns"]?.int
        let lastCall = o["usage"]?["iterations"]?.array?.last.map(callUsage)
        var result = TurnResult(
            subtype: o["subtype"]?.string ?? "",
            isError: o["is_error"]?.bool == true,
            text: text,
            errors: strings(o["errors"]),
            numTurns: numTurns,
            durationMs: o["duration_ms"]?.int,
            totalCostUSD: o["total_cost_usd"]?.double,
            usage: o["usage"].map(callUsage),
            contextTokens: (lastCall ?? ((numTurns ?? 0) > 0 ? lastCallUsage : nil))?.contextTokens,
            localCommand: localCommand,
            terminalReason: o["terminal_reason"]?.string,
            stopReason: o["stop_reason"]?.string,
            sessionID: o["session_id"]?.string
        )
        for (model, usage) in o["modelUsage"]?.object ?? [:] {
            result.modelUsage[model] = TurnResult.ModelUsage(
                inputTokens: usage["inputTokens"]?.int,
                outputTokens: usage["outputTokens"]?.int,
                cacheReadInputTokens: usage["cacheReadInputTokens"]?.int,
                cacheCreationInputTokens: usage["cacheCreationInputTokens"]?.int,
                costUSD: usage["costUSD"]?.double,
                contextWindow: usage["contextWindow"]?.int,
                maxOutputTokens: usage["maxOutputTokens"]?.int
            )
        }
        result.permissionDenials = (o["permission_denials"]?.array ?? []).map {
            Denial(toolName: $0["tool_name"]?.string ?? "", toolUseID: $0["tool_use_id"]?.string)
        }
        events.append(.turnDone(result))

        // The next turn starts clean.
        streamedMessages.removeAll()
        reportedUsage.removeAll()
        currentMessageID = nil
        openTextBlock = nil
        lastCallUsage = nil
        commandOutputThisTurn = false
        compactedThisTurn = false
        return events
    }

    // MARK: Helpers

    private func strings(_ value: JSONValue?) -> [String] {
        (value?.array ?? []).compactMap(\.string)
    }

    private func callUsage(_ usage: JSONValue) -> CallUsage {
        CallUsage(
            inputTokens: usage["input_tokens"]?.int ?? 0,
            cacheCreationTokens: usage["cache_creation_input_tokens"]?.int ?? 0,
            cacheReadTokens: usage["cache_read_input_tokens"]?.int ?? 0,
            outputTokens: usage["output_tokens"]?.int ?? 0
        )
    }
}
