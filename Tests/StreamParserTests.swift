import XCTest

/// The stream parser against lines the CLI really printed (2.1.330), kept in scripts/fixtures/stream.
/// Each fixture's events are also kept as text in Tests/Golden/stream, so any change in what the app reads shows up
/// as a diff. To accept a change, delete the golden file and run the tests twice.
final class StreamParserTests: XCTestCase {
    private static let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
    private static let fixtures = root.appendingPathComponent("scripts/fixtures/stream")
    private static let golden = root.appendingPathComponent("Tests/Golden/stream")

    private static var fixtureNames: [String] {
        let files = (try? FileManager.default.contentsOfDirectory(atPath: fixtures.path)) ?? []
        return files.filter { $0.hasSuffix(".jsonl") }.map { String($0.dropLast(6)) }.sorted()
    }

    private func lines(_ name: String) throws -> [String] {
        try String(contentsOf: Self.fixtures.appendingPathComponent(name + ".jsonl"), encoding: .utf8)
            .split(separator: "\n").map(String.init)
    }

    private func events(_ name: String) throws -> [StreamEvent] {
        var parser = StreamParser()
        return try lines(name).flatMap { parser.parse($0) }
    }

    private func lastResult(_ name: String) throws -> TurnResult? {
        try events(name).compactMap { if case .turnDone(let result) = $0 { return result } else { return nil } }.last
    }

    private func parse(_ lines: String...) -> [StreamEvent] {
        var parser = StreamParser()
        return lines.flatMap { parser.parse($0) }
    }

    // MARK: Every fixture

    func testFixturesAreRecordedSanitisedAndFullyUnderstood() throws {
        let names = Self.fixtureNames
        XCTAssertGreaterThanOrEqual(names.count, 10, "fixtures not found at \(Self.fixtures.path)")
        let homePath = try NSRegularExpression(pattern: "/Users/(?!dev\\b)")
        for name in names {
            let text = try String(contentsOf: Self.fixtures.appendingPathComponent(name + ".jsonl"), encoding: .utf8)
            let range = NSRange(text.startIndex..., in: text)
            XCTAssertNil(homePath.firstMatch(in: text, range: range), "\(name) holds a home folder path other than /Users/dev")
            for line in try lines(name) {
                XCTAssertNotNil(try? JSONSerialization.jsonObject(with: Data(line.utf8)), "\(name): not JSON: \(line.prefix(80))")
            }
            let unknown = try events(name).filter { if case .unknown = $0 { return true } else { return false } }
            XCTAssertEqual(unknown, [], "\(name) has lines the parser does not know")
        }
    }

    func testGoldenEvents() throws {
        try FileManager.default.createDirectory(at: Self.golden, withIntermediateDirectories: true)
        for name in Self.fixtureNames {
            let actual = try events(name).map(Self.describe).joined(separator: "\n") + "\n"
            let file = Self.golden.appendingPathComponent(name + ".events.txt")
            let expected = try? String(contentsOf: file, encoding: .utf8)
            if expected == nil || ProcessInfo.processInfo.environment["UPDATE_GOLDEN"] != nil {
                try actual.write(to: file, atomically: true, encoding: .utf8)
                if expected == nil { XCTFail("Wrote \(file.lastPathComponent); check it, then run the tests again") }
                continue
            }
            XCTAssertEqual(actual, expected, "\(name): events differ from \(file.lastPathComponent)")
        }
    }

    // MARK: Slash commands

    func testSlashCommandOutputArrivesOnceFromTheSyntheticMessage() throws {
        let events = try events("slash-model")
        guard case .initialized(let info) = events.first else { return XCTFail("no init first: \(events)") }
        XCTAssertEqual(info.model, "claude-haiku-5-5")
        XCTAssertEqual(info.cliVersion, "2.1.330")
        XCTAssertEqual(info.sessionID, "00000000-0000-4000-8000-000000000001")
        let outputs = events.compactMap { if case .commandOutput(let text) = $0 { return text } else { return nil } }
        XCTAssertEqual(outputs.count, 1)
        XCTAssertTrue(outputs[0].hasPrefix("Current model: `Haiku 5.5`"), outputs[0])
        guard case .turnDone(let result) = events.last else { return XCTFail("no result last") }
        XCTAssertEqual(result.localCommand, "model")
        XCTAssertEqual(result.numTurns, 0)
        XCTAssertFalse(result.isError)
        XCTAssertNil(result.contextTokens, "a slash command makes no model call")
    }

    func testSlashCommandsAsTheAppSendsThem() throws {
        // Recorded with the app's own -traceFile: each message carries the app's uuid.
        let events = try events("slash-commands")
        let outputs = events.compactMap { if case .commandOutput(let text) = $0 { return text } else { return nil } }
        XCTAssertEqual(outputs.count, 2)
        XCTAssertTrue(outputs[0].hasPrefix("Current model:"), outputs[0])
        XCTAssertTrue(outputs[1].hasPrefix("## Context Usage"), outputs[1])
        let echoes = events.compactMap { if case .userEcho(let uuid, let text) = $0 { return (uuid, text) } else { return nil } }
        XCTAssertEqual(echoes.map { String($0.1.prefix(29)) }, ["<command-name>/model</command", "<command-name>/context</comma"])
        let started = events.compactMap { if case .commandLifecycle(let uuid, "started") = $0 { return uuid } else { return nil } }
        XCTAssertEqual(started, echoes.map(\.0), "the echo of each command carries the uuid the app sent")
        let results = events.compactMap { if case .turnDone(let result) = $0 { return result } else { return nil } }
        XCTAssertEqual(results.map(\.localCommand), ["model", "context"])
        XCTAssertEqual(results.map(\.totalCostUSD), [0, 0], "slash commands make no model call")
    }

    func testLocalCommandOutputLineAndResultOnlyOutput() {
        // Shapes from the CLI's own schema: system/local_command_output, and a result that alone carries the output.
        XCTAssertEqual(parse(#"{"type":"system","subtype":"local_command_output","content":"Set model to Opus 5.5\n","uuid":"u","session_id":"s"}"#),
                       [.commandOutput("Set model to Opus 5.5")])
        let events = parse(#"{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":"Effort set to low","local_command":"effort"}"#)
        XCTAssertEqual(events.first, .commandOutput("Effort set to low"))
        XCTAssertEqual(events.count, 2)
    }

    func testCompactionNoteReplacesTheCompactedEcho() throws {
        let events = try events("retry-compact")
        let retries = events.compactMap { if case .retrying(let info) = $0 { return info } else { return nil } }
        XCTAssertEqual(retries, [
            RetryInfo(attempt: 1, maxRetries: 2, delayMs: 565, errorStatus: 529, error: "overloaded"),
            RetryInfo(attempt: 2, maxRetries: 2, delayMs: 1054, errorStatus: 529, error: "overloaded"),
        ])
        XCTAssertTrue(events.contains(.compacted(Compaction(trigger: "manual", preTokens: 28085, postTokens: 8015))))
        XCTAssertTrue(events.contains(.status(StatusUpdate(status: "compacting"))))
        XCTAssertFalse(events.contains { if case .commandOutput = $0 { return true } else { return false } }, "\"Compacted\" was already said by the note")
        let results = events.compactMap { if case .turnDone(let result) = $0 { return result } else { return nil } }
        XCTAssertEqual(results.map(\.localCommand), [nil, "compact"])
    }

    // MARK: Results

    func testResultGivesCostContextTokensAndWindow() throws {
        guard let result = try lastResult("tool-error") else { return XCTFail("no result") }
        XCTAssertEqual(result.contextTokens, 2 + 873 + 27_228, "input + cache creation + cache read of the last call")
        XCTAssertEqual(result.contextWindow, 1_000_000)
        XCTAssertEqual(result.totalCostUSD ?? 0, 0.0033169, accuracy: 0.000001)
        XCTAssertEqual(result.numTurns, 2)
        XCTAssertEqual(result.terminalReason, "completed")
    }

    func testErrorResultWithOnlyErrorsShowsThatText() throws {
        guard let result = try lastResult("error-result") else { return XCTFail("no result") }
        XCTAssertTrue(result.isError)
        XCTAssertEqual(result.subtype, "error_max_turns")
        XCTAssertNil(result.text)
        XCTAssertEqual(result.errorMessage, "Reached maximum number of turns (1)")
    }

    func testAPIErrorIsACLIMessageAndTheResultSaysTheSame() throws {
        let events = try events("api-error")
        let messages = events.compactMap { if case .cliMessage(let text, let isError) = $0 { return (text, isError) } else { return nil } }
        XCTAssertEqual(messages.count, 1)
        XCTAssertTrue(messages[0].1)
        XCTAssertTrue(messages[0].0.hasPrefix("API Error: 529 Overloaded."), messages[0].0)
        guard let result = try lastResult("api-error") else { return XCTFail("no result") }
        XCTAssertEqual(result.errorMessage, messages[0].0)
        XCTAssertEqual(result.terminalReason, "api_error")
    }

    func testInterruptedTurn() throws {
        let events = try events("interrupt")
        guard let result = try lastResult("interrupt") else { return XCTFail("no result") }
        XCTAssertTrue(result.isInterrupted)
        XCTAssertEqual(result.subtype, "error_during_execution")
        XCTAssertTrue(events.contains { if case .controlResponse(let reply) = $0 { return reply.ok } else { return false } })
    }

    func testErrorMessageFallsBackToAPlainPhrase() {
        XCTAssertEqual(TurnResult(subtype: "error_max_budget_usd", isError: true).errorMessage, "Stopped at the spending limit.")
        XCTAssertEqual(TurnResult(subtype: "error_during_execution", isError: true, text: "  ").errorMessage, "Claude Code stopped with an error.")
        XCTAssertNil(TurnResult(subtype: "success", isError: false, text: "Fine").errorMessage)
    }

    // MARK: Tools

    func testFailedToolStep() throws {
        let events = try events("tool-error")
        let started = events.compactMap { if case .toolStarted(let call) = $0 { return call } else { return nil } }
        XCTAssertEqual(started.map(\.name), ["Bash"])
        XCTAssertEqual(started[0].input["command"], .string("ls /nonexistent-initd-probe"))
        let finished = events.compactMap { if case .toolFinished(let outcome) = $0 { return outcome } else { return nil } }
        XCTAssertEqual(finished.count, 1)
        XCTAssertTrue(finished[0].isError)
        XCTAssertEqual(finished[0].toolUseID, started[0].id)
        XCTAssertTrue(finished[0].excerpt.hasPrefix("Exit code 1"), finished[0].excerpt)
    }

    func testReadOnAPictureCarriesTheImage() throws {
        // Recorded with Haiku reading docs/chart.png (a 320 × 180 PNG of 2,032 bytes).
        let events = try events("image-read")
        let started = events.compactMap { if case .toolStarted(let call) = $0 { return call } else { return nil } }
        XCTAssertEqual(started.map(\.name), ["Read"])
        XCTAssertEqual(started[0].input["file_path"], .string("/Users/dev/demo/docs/chart.png"))
        let finished = events.compactMap { if case .toolFinished(let outcome) = $0 { return outcome } else { return nil } }
        XCTAssertEqual(finished.count, 1)
        XCTAssertEqual(finished[0].toolUseID, started[0].id)
        XCTAssertEqual(finished[0].excerpt, "", "an image result has no text")
        XCTAssertEqual(finished[0].images.count, 1)
        XCTAssertEqual(finished[0].images[0].mediaType, "image/png")
        XCTAssertEqual(finished[0].images[0].data.count, 2032)
        XCTAssertEqual(Array(finished[0].images[0].data.prefix(4)), [0x89, 0x50, 0x4E, 0x47], "PNG signature")
        let text = events.compactMap { if case .text(let text) = $0 { return text } else { return nil } }.joined()
        XCTAssertTrue(text.hasSuffix("![Chart](docs/chart.png)"), text)
    }

    func testImageBlocksNextToTextAndOtherSources() {
        let png = Data([0x89, 0x50, 0x4E, 0x47]).base64EncodedString()
        let events = parse(#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"t1","type":"tool_result","content":[{"type":"text","text":"Screenshot taken"},{"type":"image","source":{"type":"base64","media_type":"image/jpeg","data":"\#(png)"}},{"type":"image","source":{"type":"url","url":"https://example.com/a.png"}}]}]},"parent_tool_use_id":null}"#)
        guard case .toolFinished(let outcome) = events.first else { return XCTFail("no result: \(events)") }
        XCTAssertEqual(outcome.excerpt, "Screenshot taken")
        XCTAssertEqual(outcome.images, [ToolImage(mediaType: "image/jpeg", data: Data([0x89, 0x50, 0x4E, 0x47]))], "a URL source is never fetched")
    }

    func testStreamedTextIsNotRepeatedByTheWholeMessage() throws {
        let events = try events("tool-error")
        let text = events.compactMap { if case .text(let text) = $0 { return text } else { return nil } }.joined()
        XCTAssertEqual(text, "The command failed with exit code 1 because `/nonexistent-initd-probe` does not exist.")
        XCTAssertEqual(events.filter { $0 == .textStart }.count, 1)
        XCTAssertEqual(events.filter { $0 == .blockEnd }.count, 1)
    }

    func testTextThatOnlyArrivesWhole() throws {
        // The /clear recording ran without partial messages: the reply exists only as a whole message.
        let events = try events("clear")
        let text = events.compactMap { if case .text(let text) = $0 { return text } else { return nil } }
        XCTAssertEqual(text, ["OK"])
    }

    func testSubagentStepsKeepTheirParent() throws {
        let events = try events("subagent")
        let started = events.compactMap { if case .toolStarted(let call) = $0 { return call } else { return nil } }
        XCTAssertEqual(started.map(\.name), ["Agent", "Read"])
        XCTAssertNil(started[0].parentToolUseID)
        XCTAssertEqual(started[1].parentToolUseID, started[0].id)
        XCTAssertEqual(StreamText.describe(started[1]), "Subagent · Read · README.md")
        let finished = events.compactMap { if case .toolFinished(let outcome) = $0 { return outcome } else { return nil } }
        XCTAssertEqual(finished.map(\.parentToolUseID), [started[0].id, nil])
        let tasks = events.compactMap { if case .task(let task) = $0 { return task.kind } else { return nil } }
        XCTAssertEqual(tasks, ["task_started", "task_progress", "task_updated", "task_notification"])
        XCTAssertTrue(events.contains { if case .thinkingProgress = $0 { return true } else { return false } })
        XCTAssertFalse(events.contains { if case .thinking = $0 { return true } else { return false } }, "thinking text arrives empty")
    }

    // MARK: Permissions

    func testPermissionRequestKeepsEveryField() throws {
        let requests = try events("permission-bash").compactMap { if case .permissionRequest(let request) = $0 { return request } else { return nil } }
        XCTAssertEqual(requests.count, 1)
        let request = requests[0]
        XCTAssertEqual(request.toolName, "Bash")
        XCTAssertEqual(request.displayName, "Bash")
        XCTAssertEqual(request.description, "List nonexistent probe path to test error handling")
        XCTAssertEqual(request.blockedPath, "/nonexistent-initd-probe")
        XCTAssertEqual(request.toolUseID, "toolu_01Fozy5ai9kJ3E14sNfa7rjY")
        XCTAssertEqual(request.suggestions, [])
        XCTAssertEqual(StreamText.detail(request), "ls /nonexistent-initd-probe")
    }

    func testDisplayNameDoesNotReplaceTheToolName() {
        let events = parse(#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","display_name":"Shell","title":"Run a command","input":{"command":"git status"},"permission_suggestions":[{"type":"addRules","rules":[{"toolName":"Bash","ruleContent":"git status"}],"behavior":"allow","destination":"session"}],"decision_reason":{"type":"mode"}}}"#)
        guard case .permissionRequest(let request)? = events.first else { return XCTFail("\(events)") }
        XCTAssertEqual(request.toolName, "Bash")
        XCTAssertEqual(request.displayName, "Shell")
        XCTAssertEqual(request.label, "Shell")
        XCTAssertEqual(request.title, "Run a command")
        XCTAssertEqual(request.suggestions.first?["destination"], .string("session"))
        XCTAssertEqual(request.decisionReason, #"{"type":"mode"}"#)
    }

    func testQuestionAndPlanRequests() throws {
        let question = try events("question").compactMap { if case .permissionRequest(let request) = $0 { return request } else { return nil } }
        XCTAssertEqual(question.map(\.toolName), ["AskUserQuestion"])
        XCTAssertTrue(question[0].requiresUserInteraction)
        XCTAssertEqual(question[0].input["questions"]?.array?.first?["question"], .string("Which colour do you prefer?"))
        let plan = try events("plan").compactMap { if case .permissionRequest(let request) = $0 { return request } else { return nil } }
        XCTAssertEqual(plan.map(\.toolName), ["ExitPlanMode"])
        XCTAssertTrue(plan[0].input["plan"]?.string?.hasPrefix("# Plan: one-line addition to README.md") == true)
    }

    func testOtherControlLines() {
        XCTAssertEqual(parse(#"{"type":"control_request","request_id":"r2","request":{"subtype":"mcp_message"}}"#), [.controlRequest(requestID: "r2", subtype: "mcp_message")])
        XCTAssertEqual(parse(#"{"type":"control_cancel_request","request_id":"r3"}"#), [.permissionWithdrawn(requestID: "r3")])
        XCTAssertEqual(parse(#"{"type":"control_response","response":{"subtype":"error","request_id":"r4","error":"nope"}}"#),
                       [.controlResponse(ControlReply(requestID: "r4", ok: false, payload: nil, error: "nope"))])
        XCTAssertEqual(parse(#"{"type":"system","subtype":"permission_denied","tool_name":"Bash","tool_use_id":"t","decision_reason":"Denied by rule","message":"No"}"#),
                       [.permissionDenied(Denial(toolName: "Bash", toolUseID: "t", reason: "Denied by rule", message: "No"))])
    }

    // MARK: Session

    func testClearGivesANewSessionID() throws {
        let events = try events("clear")
        guard case .conversationReset = events.first else { return XCTFail("no reset first") }
        let ids = events.compactMap { if case .initialized(let info) = $0 { return info.sessionID } else { return nil } }
        XCTAssertEqual(ids.count, 2)
        XCTAssertEqual(Set(ids).count, 1, "both inits after the reset carry the new id")
        let results = events.compactMap { if case .turnDone(let result) = $0 { return result } else { return nil } }
        XCTAssertEqual(results.first?.localCommand, "clear")
        XCTAssertEqual(results.first?.sessionID, ids[0])
    }

    func testReplayedMessageKeepsTheClientUUID() throws {
        let events = try events("tool-error")
        let lifecycle = events.compactMap { if case .commandLifecycle(let uuid, let state) = $0 { return "\(uuid) \(state)" } else { return nil } }
        let echoes = events.compactMap { if case .userEcho(let uuid, let text) = $0 { return (uuid, text) } else { return nil } }
        XCTAssertEqual(echoes.count, 1)
        XCTAssertTrue(echoes[0].1.hasPrefix("Run this exact shell command"))
        XCTAssertEqual(lifecycle, ["\(echoes[0].0) queued", "\(echoes[0].0) started"], "the echo carries the uuid the app sent")
    }

    func testRateLimitAndUsage() throws {
        let events = try events("tool-error")
        let limits = events.compactMap { if case .rateLimit(let limit) = $0 { return limit } else { return nil } }
        XCTAssertEqual(limits.first?.fiveHour?.utilization, 0.42)
        XCTAssertEqual(limits.first?.sevenDay?.utilization, 0.12)
        XCTAssertEqual(limits.first?.status, "allowed")
        let calls = events.compactMap { if case .usage(let usage) = $0 { return usage.contextTokens } else { return nil } }
        XCTAssertEqual(calls.count, 2, "one per model call, not one per line")
    }

    func testJunkLinesAreQuiet() {
        XCTAssertEqual(parse("", "not json", #"{"fake":"await"}"#), [])
        XCTAssertEqual(parse(#"{"type":"brand_new"}"#), [.unknown(type: "brand_new", subtype: nil)])
    }

    // MARK: Text

    func testStreamText() {
        XCTAssertEqual(StreamText.tokens(950), "950")
        XCTAssertEqual(StreamText.tokens(28_085), "28k")
        XCTAssertEqual(StreamText.tokens(1_000_000), "1M")
        XCTAssertEqual(StreamText.tokens(1_250_000), "1.3M")
        XCTAssertEqual(StreamText.retry(RetryInfo(attempt: 2, maxRetries: 10, delayMs: 7_400, errorStatus: 529, error: "overloaded")), "Service busy · retrying 2 of 10 in 8 s")
        XCTAssertEqual(StreamText.retry(RetryInfo(attempt: 1, maxRetries: 2, delayMs: 565, errorStatus: 500, error: "mystery")), "Request failed (500) · retrying 1 of 2 in 1 s")
        XCTAssertEqual(StreamText.compaction(Compaction(trigger: "manual", preTokens: 28_085, postTokens: 8_015)), "Compacted · 28k → 8k tokens")
        XCTAssertEqual(StreamText.compaction(Compaction(trigger: "auto", preTokens: 182_000, postTokens: nil)), "Compacted automatically · was 182k tokens")
        XCTAssertEqual(StreamText.steps(count: 1, failures: 0, latest: "Read · a.swift"), "→ Read · a.swift")
        XCTAssertEqual(StreamText.steps(count: 1, failures: 1, latest: "Bash · ls"), "→ Bash · ls · failed")
        XCTAssertEqual(StreamText.steps(count: 6, failures: 1, latest: "Bash · make"), "→ 6 steps · 1 failed · Bash · make")
    }

    func testJSONValueRoundTrip() throws {
        let text = #"{"a":true,"b":1,"c":1.5,"d":null,"e":["x"],"f":{"g":"h"}}"#
        let value = JSONValue(try JSONSerialization.jsonObject(with: Data(text.utf8)))
        XCTAssertEqual(value["a"], .bool(true))
        XCTAssertEqual(value["b"], .int(1))
        XCTAssertEqual(value["c"], .double(1.5))
        XCTAssertEqual(value.json, text)
    }

    // MARK: Golden form

    /// One stable line per event: keys sorted, long text cut.
    private static func describe(_ event: StreamEvent) -> String {
        func q(_ text: String?, _ limit: Int = 120) -> String {
            guard let text else { return "-" }
            let cut = text.count > limit ? String(text.prefix(limit)) + "…" : text
            return cut.debugDescription
        }
        func j(_ object: [String: JSONValue]) -> String { q(JSONValue.object(object).json) }
        switch event {
        case .initialized(let i):
            return "initialized session=\(i.sessionID) model=\(i.model ?? "-") mode=\(i.permissionMode ?? "-") version=\(i.cliVersion ?? "-") cwd=\(i.cwd ?? "-") tools=\(i.tools) commands=\(i.slashCommands) skills=\(i.skills)"
        case .conversationReset(let id): return "conversationReset \(id)"
        case .status(let s): return "status \(s.status ?? "-") mode=\(s.permissionMode ?? "-") compact=\(s.compactResult ?? "-")"
        case .thinkingProgress(let tokens): return "thinkingProgress \(tokens)"
        case .thinking(let text): return "thinking \(q(text))"
        case .textStart: return "textStart"
        case .text(let text): return "text \(q(text))"
        case .blockEnd: return "blockEnd"
        case .cliMessage(let text, let isError): return "cliMessage error=\(isError) \(q(text))"
        case .commandOutput(let text): return "commandOutput \(q(text))"
        case .toolStarted(let c): return "toolStarted \(c.name) id=\(c.id) parent=\(c.parentToolUseID ?? "-") input=\(j(c.input))"
        case .toolFinished(let o):
            let images = o.images.isEmpty ? "" : " images=" + o.images.map { "\($0.mediaType):\($0.data.count)" }.joined(separator: ",")
            return "toolFinished id=\(o.toolUseID) error=\(o.isError) parent=\(o.parentToolUseID ?? "-") \(q(o.excerpt))\(images)"
        case .usage(let u): return "usage input=\(u.inputTokens) cacheCreation=\(u.cacheCreationTokens) cacheRead=\(u.cacheReadTokens) output=\(u.outputTokens)"
        case .task(let t): return "task \(t.kind) id=\(t.taskID) tool=\(t.toolUseID ?? "-") status=\(t.status ?? "-") \(q(t.description))"
        case .permissionRequest(let p):
            return "permissionRequest \(p.requestID) tool=\(p.toolName) display=\(p.displayName ?? "-") toolUse=\(p.toolUseID ?? "-") blocked=\(p.blockedPath ?? "-") interaction=\(p.requiresUserInteraction) suggestions=\(q(JSONValue.array(p.suggestions).json)) input=\(j(p.input))"
        case .permissionWithdrawn(let id): return "permissionWithdrawn \(id)"
        case .permissionDenied(let d): return "permissionDenied \(d.toolName) \(q(d.reason))"
        case .controlRequest(let id, let subtype): return "controlRequest \(id) \(subtype)"
        case .controlResponse(let r): return "controlResponse \(r.requestID) ok=\(r.ok) payload=\(q(r.payload?.json)) error=\(q(r.error))"
        case .retrying(let r): return "retrying \(r.attempt)/\(r.maxRetries) delay=\(r.delayMs) status=\(r.errorStatus.map(String.init) ?? "-") \(r.error ?? "-")"
        case .compacted(let c): return "compacted \(c.trigger ?? "-") \(c.preTokens.map(String.init) ?? "-")→\(c.postTokens.map(String.init) ?? "-")"
        case .notification(let text, let priority): return "notification \(priority ?? "-") \(q(text))"
        case .rateLimit(let r): return "rateLimit \(r.status ?? "-") fiveHour=\(r.fiveHour?.utilization ?? -1) sevenDay=\(r.sevenDay?.utilization ?? -1)"
        case .commandLifecycle(let uuid, let state): return "commandLifecycle \(uuid) \(state)"
        case .userEcho(let uuid, let text): return "userEcho \(uuid) \(q(text))"
        case .turnDone(let r):
            let cost = r.totalCostUSD.map { String(format: "%.6f", $0) } ?? "-"
            return "turnDone \(r.subtype) error=\(r.isError) turns=\(r.numTurns.map(String.init) ?? "-") cost=\(cost) context=\(r.contextTokens.map(String.init) ?? "-")/\(r.contextWindow.map(String.init) ?? "-") command=\(r.localCommand ?? "-") reason=\(r.terminalReason ?? "-") denials=\(r.permissionDenials.map(\.toolName)) message=\(q(r.errorMessage)) text=\(q(r.text, 60))"
        case .unknown(let type, let subtype): return "unknown \(type) \(subtype ?? "-")"
        }
    }
}
