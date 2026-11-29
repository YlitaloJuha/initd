import XCTest

final class ClaudeQueryTests: XCTestCase {
    private let colour = UserQuestion(question: "Which colour do you prefer?", header: "Colour",
                                      options: [.init(label: "Red", description: ""), .init(label: "Blue", description: "")], multiSelect: false)
    private let checks = UserQuestion(question: "Which checks should run?", header: "Checks",
                                      options: [.init(label: "Tests", description: ""), .init(label: "Lint", description: ""), .init(label: "Types", description: "")],
                                      multiSelect: true)

    private func query(_ kind: ClaudeQuery.Kind, _ outcome: ClaudeQuery.Outcome?, answers: [String]? = nil, note: String? = nil) -> ClaudeQuery {
        var query = ClaudeQuery(requestID: "r1", kind: kind)
        query.outcome = outcome
        query.answers = answers
        query.note = note
        return query
    }

    // MARK: Folded lines

    func testAnsweredQuestionsFoldToTheirAnswers() {
        XCTAssertEqual(query(.questions([colour, checks]), .answered, answers: ["Blue", "Tests, Lint"]).foldedLine,
                       "Answered · Colour → Blue · Checks → Tests, Lint")
        // A question with no header is named by its text.
        let bare = UserQuestion(question: "Ship it?", header: "", options: [], multiSelect: false)
        XCTAssertEqual(query(.questions([bare]), .answered, answers: ["Yes"]).foldedLine, "Answered · Ship it? → Yes")
    }

    func testOtherOutcomesFoldToOneLine() {
        XCTAssertEqual(query(.questions([colour]), .ownWords, note: "Green,\nplease").foldedLine, "Answered in your words · “Green, please”")
        XCTAssertEqual(query(.questions([colour, checks]), .skipped).foldedLine, "Skipped · Colour")
        XCTAssertEqual(query(.questions([colour]), .unanswered).foldedLine, "Not answered · Colour")
        let plan = ClaudeQuery.Kind.plan(markdown: "# Plan: add a health check\n\n1. Add the route.")
        XCTAssertEqual(query(plan, .approved).foldedLine, "Plan approved · add a health check")
        XCTAssertEqual(query(plan, .keptPlanning).foldedLine, "Kept planning · add a health check")
        XCTAssertEqual(query(plan, .keptPlanning, note: "Use port 8080").foldedLine, "Kept planning · “Use port 8080”")
        XCTAssertEqual(query(plan, .unanswered).foldedLine, "Plan not answered · add a health check")
        XCTAssertEqual(query(.plan(markdown: nil), .approved).foldedLine, "Plan approved")
    }

    func testTitles() {
        XCTAssertEqual(ClaudeQuery(requestID: "r", kind: .questions([colour])).title, "Claude asks")
        XCTAssertEqual(ClaudeQuery(requestID: "r", kind: .questions([colour, checks])).title, "Claude has 2 questions")
        XCTAssertEqual(ClaudeQuery(requestID: "r", kind: .plan(markdown: nil)).title, "Claude's plan")
    }

    func testMadeFromWhatIsPending() {
        let question = PendingAnswer(PermissionRequest(requestID: "q", toolName: "AskUserQuestion", input: [
            "questions": .array([.object(["question": .string("Which?"), "options": .array([.object(["label": .string("A")])])])]),
        ], suggestions: []))
        XCTAssertEqual(ClaudeQuery(question)?.questions.first?.options.map(\.label), ["A"])
        let plan = PendingAnswer(PermissionRequest(requestID: "p", toolName: "ExitPlanMode", input: ["plan": .string("Do it")], suggestions: []))
        XCTAssertEqual(ClaudeQuery(plan)?.kind, .plan(markdown: "Do it"))
        XCTAssertNil(ClaudeQuery(PendingAnswer(PermissionRequest(requestID: "b", toolName: "Bash", input: [:], suggestions: []))))
    }

    // MARK: Picking

    func testNumberKeysPickInTheFirstUnansweredQuestion() {
        var draft = QuestionDraft([colour, checks])
        XCTAssertEqual(draft.focused, 0)
        XCTAssertTrue(draft.pick(number: 2))
        XCTAssertEqual(draft.values, ["Blue", ""])
        // Answered, the one-answer question passes the keys on to the next.
        XCTAssertEqual(draft.focused, 1)
        XCTAssertTrue(draft.pick(number: 3))
        XCTAssertTrue(draft.pick(number: 1))
        XCTAssertEqual(draft.values, ["Blue", "Tests, Types"], "several answers keep Claude's order")
        XCTAssertTrue(draft.isComplete)
        // All answered, the keys stay on the last question: a second press takes an answer back.
        XCTAssertTrue(draft.pick(number: 1))
        XCTAssertEqual(draft.values, ["Blue", "Types"])
        XCTAssertFalse(draft.pick(number: 4), "no fourth option")
        XCTAssertFalse(draft.pick(number: 0))
    }

    func testOtherReplacesAPickedOptionInAOneAnswerQuestion() {
        var draft = QuestionDraft([colour, checks])
        draft.pick(0, in: 0)
        draft.type("Green", in: 0)
        XCTAssertEqual(draft.values[0], "Green")
        XCTAssertFalse(draft.isPicked(0, in: 0))
        // Picking again drops the typed text.
        draft.pick(1, in: 0)
        XCTAssertEqual(draft.values[0], "Blue")
        // Several answers keep both.
        draft.pick(0, in: 1)
        draft.type("Format", in: 1)
        XCTAssertEqual(draft.values[1], "Tests, Format")
        XCTAssertFalse(QuestionDraft([colour, checks]).isComplete)
    }

    // MARK: A message as the answer

    func testATypedMessageAnswersAsFarAsTheCLIAllows() {
        XCTAssertEqual(TypedAnswer.make(" Green ", for: .questions([colour])), .answers([QuestionAnswer(labels: [], other: "Green")]))
        XCTAssertEqual(TypedAnswer.make("Blue, and only tests", for: .questions([colour, checks])),
                       .decline(message: "The user answered in their own words instead of picking options: Blue, and only tests"))
        XCTAssertEqual(TypedAnswer.make("Smaller steps", for: .plan(markdown: "x")), .keepPlanning(notes: "Smaller steps"))
    }

    // MARK: Which row is live

    func testTheLiveRowIsTheWaitingOneAndTakesKeysOnlyWhileLatest() {
        let waiting = ClaudeQuery(requestID: "r1", kind: .questions([colour]))
        var entries: [TranscriptEntry] = [.prompt(text: "Hi", date: Date()), .reply(markdown: "Let me ask."), .query(waiting)]
        XCTAssertEqual(QueryRows.live(in: entries, pendingID: "r1"), 2)
        XCTAssertEqual(QueryRows.keyed(in: entries, pendingID: "r1"), 2)
        XCTAssertNil(QueryRows.live(in: entries, pendingID: "other"))
        XCTAssertNil(QueryRows.live(in: entries, pendingID: nil))
        // Quiet entries after it leave it the latest thing.
        entries.append(.note(kind: .info, text: "Waits for another session"))
        entries.append(.steps(StepGroup(started: Date())))
        XCTAssertEqual(QueryRows.keyed(in: entries, pendingID: "r1"), 2)
        // A reply after it does not.
        entries.append(.reply(markdown: "More"))
        XCTAssertEqual(QueryRows.live(in: entries, pendingID: "r1"), 2)
        XCTAssertNil(QueryRows.keyed(in: entries, pendingID: "r1"))
        // Answered, it is no longer live.
        var answered = waiting
        answered.outcome = .answered
        XCTAssertNil(QueryRows.live(in: [.query(answered)], pendingID: "r1"))
    }

    // MARK: In the transcript

    func testAnsweringFoldsTheRowAndTheTurnEndClosesOneLeftWaiting() {
        let transcript = Transcript()
        transcript.append(.prompt(text: "Hi", date: Date()))
        let first = transcript.append(.query(ClaudeQuery(requestID: "q1", kind: .questions([colour]))))
        transcript.expanded.insert(first)
        XCTAssertEqual(transcript.answerQuery(requestID: "q1", .answered, answers: ["Red"], note: "  "), first)
        XCTAssertFalse(transcript.expanded.contains(first))
        XCTAssertNil(transcript.answerQuery(requestID: "q1", .skipped), "answered once")
        guard case .query(let done) = transcript.entries[first] else { return XCTFail("no query") }
        XCTAssertEqual(done.answers, ["Red"])
        XCTAssertNil(done.note)

        let second = transcript.append(.query(ClaudeQuery(requestID: "p1", kind: .plan(markdown: "Plan"))))
        XCTAssertEqual(transcript.closeOpenAsks(), [second])
        guard case .query(let closed) = transcript.entries[second] else { return XCTFail("no query") }
        XCTAssertEqual(closed.outcome, .unanswered)
        XCTAssertNil(transcript.markUnanswered(requestID: "p1"))
    }

    func testQueriesAreSavedBesideTheEntries() throws {
        var answered = ClaudeQuery(requestID: "q1", kind: .questions([colour, checks]))
        answered.outcome = .answered
        answered.answers = ["Blue", "Lint"]
        let entries: [TranscriptEntry] = [.prompt(text: "Hi", date: Date(timeIntervalSince1970: 0)), .query(answered),
                                          .reply(markdown: "Blue it is."), .query(ClaudeQuery(requestID: "p", kind: .plan(markdown: "# Plan")))]
        let data = try XCTUnwrap(Transcript.encode(entries))
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
        XCTAssertEqual((json["entries"] as? [Any])?.count, 2, "older builds read only the prompt and the reply")
        XCTAssertEqual((json["queries"] as? [Any])?.count, 2)
        XCTAssertEqual(Transcript.decode(data), entries)
        // Without questions or plans, no field.
        let plain = try XCTUnwrap(Transcript.encode([.reply(markdown: "x")]))
        XCTAssertFalse(String(decoding: plain, as: UTF8.self).contains("queries"))
    }
}
