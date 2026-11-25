import XCTest

/// Questions, plans, permission replies and rule suggestions: what initd reads from a request and the exact JSON it
/// sends back. Requests come from real recordings (scripts/fixtures/stream, CLI 2.1.330).
final class DecisionTests: XCTestCase {
    private static let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("scripts/fixtures/stream")

    private func requests(_ name: String) throws -> [PermissionRequest] {
        var parser = StreamParser()
        let text = try String(contentsOf: Self.fixtures.appendingPathComponent(name + ".jsonl"), encoding: .utf8)
        return text.split(separator: "\n").flatMap { parser.parse(String($0)) }.compactMap {
            if case .permissionRequest(let request) = $0 { return request } else { return nil }
        }
    }

    // MARK: Questions

    func testParsesTheRecordedSingleQuestion() throws {
        let request = try XCTUnwrap(requests("question").first)
        let questions = try XCTUnwrap(UserQuestion.parse(request.input))
        XCTAssertEqual(questions, [UserQuestion(question: "Which colour do you prefer?", header: "Colour",
                                                options: [.init(label: "Red", description: "Choose red"), .init(label: "Blue", description: "Choose blue")],
                                                multiSelect: false)])
        guard case .question = PendingAnswer(request).kind else { return XCTFail("not a question") }
    }

    func testParsesTheRecordedPairWithOneMultiSelect() throws {
        let request = try XCTUnwrap(requests("question-multi").first)
        let questions = try XCTUnwrap(UserQuestion.parse(request.input))
        XCTAssertEqual(questions.count, 2)
        XCTAssertEqual(questions.map(\.multiSelect), [true, false])
        XCTAssertEqual(questions[0].options.map(\.label), ["Red", "Green", "Blue"])
        XCTAssertEqual(questions[1].header, "Size")
    }

    func testUnreadableQuestionInputStaysAPermission() {
        let request = PermissionRequest(requestID: "1", toolName: "AskUserQuestion", input: ["questions": .string("nope")], suggestions: [])
        XCTAssertNil(UserQuestion.parse(request.input))
        XCTAssertTrue(PendingAnswer(request).isPermission)
    }

    /// The exact line sent in the recorded session (question-multi): the CLI answered "Your questions have been
    /// answered: "Which colours do you like?"="Red, Blue", …", so this shape and the ", " join are verified.
    func testAnswerJSONMatchesWhatTheCLIAccepted() throws {
        let request = try XCTUnwrap(requests("question-multi").first)
        let questions = try XCTUnwrap(UserQuestion.parse(request.input))
        let reply = QuestionReply.allow(input: request.input, questions: questions,
                                        answers: [QuestionAnswer(labels: ["Red", "Blue"]), QuestionAnswer(labels: ["Large"])])
        let line = reply.line(requestID: request.requestID)
        XCTAssertEqual(line["type"]?.string, "control_response")
        XCTAssertEqual(line["response"]?["request_id"]?.string, request.requestID)
        let decision = try XCTUnwrap(line["response"]?["response"])
        XCTAssertEqual(decision["behavior"]?.string, "allow")
        XCTAssertEqual(decision["updatedInput"]?["questions"], request.input["questions"], "questions go back as received")
        XCTAssertEqual(decision["updatedInput"]?["answers"]?.json, #"{"Which colours do you like?":"Red, Blue","Which size do you prefer?":"Large"}"#)
        XCTAssertNil(decision["updatedPermissions"])
    }

    func testSingleAnswerExactLine() {
        let input: [String: JSONValue] = ["questions": .array([.object(["question": .string("Q?"), "header": .string("H"), "options": .array([]), "multiSelect": .bool(false)])])]
        let questions = UserQuestion.parse(input)!
        let line = QuestionReply.allow(input: input, questions: questions, answers: [QuestionAnswer(labels: ["Blue"])]).line(requestID: "r1")
        XCTAssertEqual(line.json, #"{"response":{"request_id":"r1","response":{"behavior":"allow","updatedInput":{"answers":{"Q?":"Blue"},"questions":[{"header":"H","multiSelect":false,"options":[],"question":"Q?"}]}},"subtype":"success"},"type":"control_response"}"#)
    }

    func testMultiSelectValueQuotesLabelsThatWouldSplitAndAddsOther() {
        XCTAssertEqual(QuestionAnswer(labels: ["Red", "Blue"]).value, "Red, Blue")
        XCTAssertEqual(QuestionAnswer(labels: ["Tests, then lint", "Types"]).value, #""Tests, then lint", Types"#)
        XCTAssertEqual(QuestionAnswer(labels: [#"Say "hi""#]).value, #""Say \"hi\"""#)
        XCTAssertEqual(QuestionAnswer(labels: ["Red"], other: "  Teal ").value, "Red, Teal")
        XCTAssertEqual(QuestionAnswer(other: "Something else").value, "Something else")
        XCTAssertFalse(QuestionAnswer(other: "   ").isAnswered)
    }

    func testUnansweredQuestionsAreLeftOutAndSummaryUsesHeaders() throws {
        let request = try XCTUnwrap(requests("question-multi").first)
        let questions = try XCTUnwrap(UserQuestion.parse(request.input))
        let answers = [QuestionAnswer(labels: ["Green"]), QuestionAnswer()]
        let reply = QuestionReply.allow(input: request.input, questions: questions, answers: answers)
        XCTAssertEqual(reply.decision["updatedInput"]?["answers"]?.json, #"{"Which colours do you like?":"Green"}"#)
        XCTAssertEqual(QuestionReply.summary(questions: questions, answers: [QuestionAnswer(labels: ["Red", "Blue"]), QuestionAnswer(labels: ["Large"])]),
                       "Colours → Red, Blue · Size → Large")
    }

    func testSkipIsADenyWithTheAssumptionMessage() {
        XCTAssertEqual(PermissionReply.deny(message: DenyMessage.skippedQuestion).decision.json,
                       #"{"behavior":"deny","message":"The user chose not to answer. Continue with your best judgement and say which assumption you made."}"#)
    }

    // MARK: Plans

    func testPlanFromTheRecordedPlanField() throws {
        let request = try XCTUnwrap(requests("plan-approve").first { $0.toolName == "ExitPlanMode" })
        guard case .plan(let plan) = PendingAnswer(request).kind else { return XCTFail("not a plan") }
        XCTAssertTrue(plan.markdown?.hasPrefix("# Plan: append a line to README.md") == true)
    }

    func testPlanFromAFileWhenThereIsNoInlinePlan() throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("initd-plan-\(UUID().uuidString).md")
        try "# From the file\n\n- one step\n".write(to: file, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: file) }
        let plan = PlanProposal(input: ["planFilePath": .string(file.path)])
        XCTAssertEqual(plan.markdown, "# From the file\n\n- one step")
        XCTAssertNil(PlanProposal(input: ["plan": .string("  ")], readFile: { _ in nil }).markdown)
    }

    func testApproveAllowsWithTheInputAndKeepPlanningDeniesWithFeedback() throws {
        let request = try XCTUnwrap(requests("plan-approve").first { $0.toolName == "ExitPlanMode" })
        let approve = PermissionReply.allow(updatedInput: request.input)
        XCTAssertEqual(approve.decision["updatedInput"]?["plan"], request.input["plan"])
        XCTAssertEqual(PermissionReply.deny(message: DenyMessage.keepPlanning(feedback: "Also update the changelog")).decision.json,
                       #"{"behavior":"deny","message":"Keep planning. The user's feedback on the plan: Also update the changelog"}"#)
        XCTAssertTrue(DenyMessage.keepPlanning(feedback: " ").hasPrefix("The user wants to keep planning"))
    }

    // MARK: Deny and allow similar

    func testDenyWithAndWithoutAReason() {
        XCTAssertEqual(DenyMessage.declined(reason: ""), "The user declined this.")
        XCTAssertEqual(DenyMessage.declined(reason: " use the staging database "), "The user declined this and said: use the staging database")
    }

    /// The recorded Edit request suggested switching to accept-edits mode; sent back as `updatedPermissions`, the CLI
    /// reported `permissionMode: acceptEdits` (plan-approve fixture), so the field name is verified.
    func testRecordedSuggestionsAreOfferedAndSentBackUnchanged() throws {
        let edit = try XCTUnwrap(requests("plan-approve").first { $0.toolName == "Edit" })
        let offered = RuleSuggestion.offered(edit.suggestions)
        XCTAssertEqual(offered.map(\.rule), ["Accept edits"])
        XCTAssertEqual(offered.map(\.scope), ["this conversation"])
        let reply = PermissionReply.allow(updatedInput: edit.input, updatedPermissions: offered.map(\.raw))
        XCTAssertEqual(reply.decision["updatedPermissions"]?.json, #"[{"destination":"session","mode":"acceptEdits","type":"setMode"}]"#)

        let bash = try XCTUnwrap(requests("permission-suggestions").first)
        let rules = RuleSuggestion.offered(bash.suggestions)
        XCTAssertEqual(rules.map(\.rule), ["Bash(git hash-object *)"])
        XCTAssertEqual(rules.map(\.scope), ["this repo, just you"])
    }

    func testBlanketRulesAreNeverOffered() {
        func rule(_ tool: String, _ content: String?) -> JSONValue {
            var r: [String: JSONValue] = ["toolName": .string(tool)]
            if let content { r["ruleContent"] = .string(content) }
            return .object(["type": .string("addRules"), "behavior": .string("allow"), "destination": .string("session"), "rules": .array([.object(r)])])
        }
        let kept = RuleSuggestion.offered([
            rule("Bash", nil), rule("Bash", "*"), rule("Bash", "python:*"), rule("Bash", "node *"), rule("Bash", "uv run:*"), rule("Bash", "npx:*"),
            rule("Bash", "sh"), rule("Edit", nil), rule("Write", nil),
            rule("Bash", "npm run test:*"), rule("Read", nil), rule("WebFetch", "domain:example.com"),
            .object(["type": .string("setMode"), "mode": .string("bypassPermissions"), "destination": .string("session")]),
            .object(["type": .string("addRules"), "behavior": .string("deny"), "destination": .string("session"), "rules": .array([.object(["toolName": .string("Bash"), "ruleContent": .string("rm:*")])])]),
            .object(["type": .string("addDirectories"), "directories": .array([.string("/tmp/build")]), "destination": .string("session")]),
        ])
        XCTAssertEqual(kept.map(\.rule), ["Bash(npm run test:*)", "Read", "WebFetch(domain:example.com)", "Access to /tmp/build"])
    }

    // MARK: Pending answer

    func testPendingAnswerKindsAndWaitingText() throws {
        let bash = try XCTUnwrap(requests("permission-bash").first)
        XCTAssertTrue(PendingAnswer(bash).isPermission)
        XCTAssertEqual(PendingAnswer(bash).waitingText, "Waiting for you")
        let question = try XCTUnwrap(requests("question").first)
        XCTAssertEqual(PendingAnswer(question).waitingText, "Claude asked you a question")
        let plan = try XCTUnwrap(requests("plan").first { $0.toolName == "ExitPlanMode" })
        XCTAssertEqual(PendingAnswer(plan).waitingText, "Plan waiting for approval")
    }
}
