import XCTest

final class ProviderParityTests: XCTestCase {
    func testSessionAndReviewerBelongToDifferentProviders() throws {
        for lead in ChatProvider.allCases {
            let record = SessionRecord(repo: "/f", agent: lead.rawValue, cliSessionID: lead.rawValue + "-id")
            let restored = try JSONDecoder().decode(SessionRecord.self, from: JSONEncoder().encode(record))
            XCTAssertEqual(restored.provider, lead)
            XCTAssertNotEqual(restored.provider.other, lead)
            XCTAssertEqual(restored.cliSessionID, record.cliSessionID)
        }
        XCTAssertEqual(SessionRecord(repo: "/f").provider, .claude)
    }

    func testSubscriptionStatusHonoursLoginMethodAndExit() {
        let c = ChatProvider.claude
        let x = ChatProvider.codex
        XCTAssertEqual(x.account(exit: 0, output: "", error: "Logged in using ChatGPT\n"), .ready("ChatGPT"))
        XCTAssertEqual(x.account(exit: 0, output: "Logged in using an API key", error: ""), .otherLogin)
        XCTAssertEqual(x.account(exit: 1, output: "", error: "Not logged in"), .signedOut)
        XCTAssertEqual(x.account(exit: 1, output: "Logged in using ChatGPT", error: ""), .unknown)
        XCTAssertEqual(c.account(exit: 0, output: #"{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"max"}"#, error: ""), .ready("Max"))
        XCTAssertEqual(c.account(exit: 0, output: #"{"loggedIn":true,"authMethod":"api_key"}"#, error: ""), .otherLogin)
        XCTAssertEqual(c.account(exit: 1, output: #"{"loggedIn":false}"#, error: ""), .signedOut)
        XCTAssertEqual(c.account(exit: -1, output: "", error: ""), .missing)
        XCTAssertEqual(c.account(exit: 0, output: "unknown", error: ""), .unknown)
        XCTAssertEqual(c.login, ["auth", "login", "--claudeai"])
        XCTAssertEqual(x.login, ["login"])
    }

    func testSubscriptionEnvironmentDoesNotSelectApiBilling() {
        let values = ["OPENAI_API_KEY": "test", "ANTHROPIC_API_KEY": "test", "CODEX_API_KEY": "test",
                      "ANTHROPIC_BASE_URL": "test", "PATH": "/usr/bin"]
        XCTAssertEqual(ChatProvider.subscriptionEnvironment(values), ["PATH": "/usr/bin"])
    }

    func testCodexThreadParametersAndScopedTools() {
        let options = LaunchOptions(model: "test-model", effort: "medium", tools: .init(port: 54321, token: "test-only"))
        let start = CodexProtocol.thread(folder: "/multi", resume: nil, fork: false, options: options, instructions: "rules", readOnly: false)
        XCTAssertEqual(start["method"]?.string, "thread/start")
        XCTAssertEqual(start["params"]?["cwd"]?.string, "/multi")
        XCTAssertEqual(start["params"]?["sandbox"]?.string, "workspace-write")
        XCTAssertEqual(start["params"]?["approvalPolicy"]?.string, "untrusted")
        XCTAssertFalse(start.json.contains("test-only"))
        let tools = start["params"]?["config"]?["mcp_servers"]?["initd"]?["enabled_tools"]?.array ?? []
        XCTAssertTrue(tools.contains(.string("open_files")))
        XCTAssertFalse(tools.contains(.string("run")))
        for fork in [true, false] {
            let request = CodexProtocol.thread(folder: "/multi", resume: "original", fork: fork, options: options,
                                               instructions: "plan", readOnly: true)
            XCTAssertEqual(request["method"]?.string, fork ? "thread/fork" : "thread/resume")
            XCTAssertEqual(request["params"]?["threadId"]?.string, "original")
            XCTAssertEqual(request["params"]?["sandbox"]?.string, "read-only")
            XCTAssertEqual(request["params"]?["approvalPolicy"]?.string, "never")
        }
        let turn = CodexProtocol.turn("Explain", thread: "original", options: options)
        XCTAssertEqual(turn["params"]?["input"]?.array?.first?["text"]?.string, "Explain")
        XCTAssertEqual(turn["params"]?["model"]?.string, "test-model")
        XCTAssertEqual(turn["params"]?["effort"]?.string, "medium")
    }

    func testStreamingCompletesPartialTextOnlyOnce() {
        var stream = CodexStream()
        let delta = JSONValue(["itemId": "a", "delta": "Hello "])
        let end = JSONValue(["item": ["type":"agentMessage", "id":"a", "text":"Hello world"]])
        XCTAssertEqual(stream.events("item/agentMessage/delta", delta), [.textStart, .text("Hello ")])
        XCTAssertEqual(stream.events("item/completed", end), [.text("world"), .blockEnd])
        XCTAssertEqual(stream.events("item/completed", end), [])
        XCTAssertEqual(stream.events("item/agentMessage/delta", delta), [])
        XCTAssertEqual(stream.events("item/completed", JSONValue(["item":["type":"agentMessage","id":"b","text":"Done"]])),
                       [.textStart, .text("Done"), .blockEnd])
    }

    func testApprovalIsExplicitAndIdsRoundTrip() throws {
        let request = try XCTUnwrap(CodexProtocol.approval("item/commandExecution/requestApproval", id: .int(5),
                                                         params: JSONValue(["command": "git status"])))
        XCTAssertEqual(request.toolName, "CodexCommand")
        XCTAssertEqual(request.input["command"]?.string, "git status")
        XCTAssertEqual(CodexProtocol.decision(.int(5), allow: false)["result"]?["decision"]?.string, "decline")
        XCTAssertEqual(CodexProtocol.decision(.string("a"), allow: true)["id"], .string("a"))
        XCTAssertNil(CodexProtocol.approval("unknown", id: .int(4), params: .null))
    }

    func testInterruptedAndErroredTurnsAreNotSuccesses() {
        XCTAssertTrue(CodexProtocol.end(JSONValue(["status":"interrupted"])).isInterrupted)
        XCTAssertTrue(CodexProtocol.end(.null).isError)
        XCTAssertFalse(CodexProtocol.end(JSONValue(["status":"completed"])).isError)
        let result = CodexProtocol.end(JSONValue(["status":"failed","error":["message":"Needs login"]]))
        XCTAssertEqual(result.errorMessage, "Needs login")
    }

    func testIdenticalAnswersHaveIndependentOutcomes() {
        var first = CodexProtocol.end(JSONValue(["status":"completed"]))
        first.text = "Done"
        first.clientTurnID = "first"
        var next = first
        next.clientTurnID = "second"
        XCTAssertEqual(NeedsYou.outcome(resultAtStart: first, result: next, stopAsked: false), .ready("Done"))
    }

    func testCodexAccountUsageDoesNotAssumeWindowLengths() throws {
        let limits = try XCTUnwrap(CodexProtocol.limits(JSONValue([
            "primary":["windowDurationMins":300, "usedPercent":54],
            "secondary":["windowDurationMins":10080, "usedPercent":76]
        ])))
        XCTAssertEqual(limits.fiveHour?.utilization, 0.54)
        XCTAssertEqual(limits.sevenDay?.utilization, 0.76)
        XCTAssertNil(CodexProtocol.limits(JSONValue(["primary":["windowDurationMins":60,"usedPercent":41]])))
        XCTAssertEqual(ClaudeStatus(model: "example-code-model", provider: .codex).modelName, "example-code-model")
    }

    func testCouncilParseIsReviewerSpecific() throws {
        let verdict = CouncilVerdict(decision: .concerns, explanation: "Check A.", feedback: "Add B.")
        let json = try JSONEncoder().encode(verdict)
        let data = try JSONSerialization.jsonObject(with: json)
        let ok = try JSONSerialization.data(withJSONObject: ["subtype":"success","structured_output":data])
        let bad = try JSONSerialization.data(withJSONObject: ["subtype":"success","structured_output":data,"is_error":true])
        XCTAssertEqual(CouncilVerdict.parseReview(ok, from: .claude), verdict)
        XCTAssertNil(CouncilVerdict.parseReview(bad, from: .claude))
        XCTAssertNil(CouncilVerdict.parseReview(ok, from: .codex))
        XCTAssertEqual(CouncilVerdict.parseReview(json, from: .codex), verdict)
        let q = CouncilExchange(question: "What?", answer: "A", ended: Date())
        XCTAssertTrue(verdict.draft(for: q, reviewer: .claude).contains("from Claude"))
        XCTAssertFalse(verdict.draft(for: q, reviewer: .claude).contains("Codex"))
    }
}
