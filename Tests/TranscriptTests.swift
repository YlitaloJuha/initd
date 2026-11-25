import XCTest

/// The conversation as a document: which group a step joins, how a turn ends, what the short lines say, how a
/// streaming reply is cut, and that a transcript survives saving.
final class TranscriptTests: XCTestCase {
    private let start = Date(timeIntervalSince1970: 1_800_000_000)

    private func step(_ id: String, _ tool: String, _ detail: String = "", failed: Bool = false, subagent: Bool = false) -> TranscriptStep {
        TranscriptStep(id: id, tool: tool, detail: detail, input: "", failed: failed, finished: true, subagent: subagent)
    }

    // MARK: Turns and steps

    func testStepsOfOneTurnShareOneGroupEvenAcrossReplyText() {
        let transcript = Transcript()
        transcript.append(.prompt(text: "Fix it", date: start))
        let first = transcript.addStep(step("a", "Read", "a.swift"), at: start)
        XCTAssertTrue(first.isNew)
        _ = transcript.appendReplyText("Looking at the test now.")
        _ = transcript.endReply()
        let second = transcript.addStep(step("b", "Bash", "make test"), at: start)
        XCTAssertFalse(second.isNew)
        XCTAssertEqual(second.index, first.index)
        guard case .steps(let group) = transcript.entries[first.index] else { return XCTFail("no group") }
        XCTAssertEqual(group.steps.map(\.id), ["a", "b"])
    }

    func testANewPromptStartsANewGroup() {
        let transcript = Transcript()
        transcript.append(.prompt(text: "One", date: start))
        let first = transcript.addStep(step("a", "Read"), at: start).index
        _ = transcript.endTurn(footer: TurnFooter(ended: start), failed: false)
        transcript.append(.prompt(text: "Two", date: start))
        let second = transcript.addStep(step("b", "Read"), at: start)
        XCTAssertTrue(second.isNew)
        XCTAssertNotEqual(first, second.index)
    }

    func testAnAnswerClosesTheStepsLineSoLaterStepsStartBelowIt() {
        let transcript = Transcript()
        transcript.append(.prompt(text: "Plan it", date: start))
        let before = transcript.addStep(TranscriptStep(id: "a", tool: "Read", detail: "a", input: ""), at: start).index
        XCTAssertEqual(transcript.closeSteps(), before)
        guard case .steps(let closed) = transcript.entries[before] else { return XCTFail("no group") }
        XCTAssertEqual(closed.state, .succeeded)
        XCTAssertTrue(closed.steps[0].finished)
        transcript.append(.note(kind: .answered, text: "You approved the plan."))
        let after = transcript.addStep(step("b", "Edit", "a"), at: start)
        XCTAssertTrue(after.isNew)
        XCTAssertGreaterThan(after.index, before)
        XCTAssertNil(Transcript().closeSteps())
    }

    func testEndingATurnMarksTheGroupAndAddsTheFooterLast() {
        let transcript = Transcript()
        transcript.append(.prompt(text: "Go", date: start))
        let group = transcript.addStep(TranscriptStep(id: "a", tool: "Bash", detail: "ls", input: "ls"), at: start).index
        XCTAssertEqual(transcript.finishStep(id: "a", failed: true, output: "Exit code 1", at: start.addingTimeInterval(3)), group)
        XCTAssertTrue(transcript.hasStep("a"))
        let ended = transcript.endTurn(footer: TurnFooter(ended: start.addingTimeInterval(4), durationMs: 4000), failed: false)
        XCTAssertEqual(ended.group, group)
        XCTAssertEqual(ended.footer, transcript.entries.count - 1)
        guard case .steps(let steps) = transcript.entries[group] else { return XCTFail("no group") }
        XCTAssertEqual(steps.state, .succeeded)
        XCTAssertEqual(steps.steps[0].output, "Exit code 1")
        XCTAssertTrue(steps.steps[0].failed)
        XCTAssertFalse(transcript.hasStep("a"), "the turn is over")
    }

    func testAFailedTurnWithoutAFooterStillMarksItsGroup() {
        let transcript = Transcript()
        transcript.append(.prompt(text: "Go", date: start))
        let group = transcript.addStep(step("a", "Read"), at: start).index
        let ended = transcript.endTurn(footer: nil, failed: true)
        XCTAssertNil(ended.footer)
        guard case .steps(let steps) = transcript.entries[group] else { return XCTFail("no group") }
        XCTAssertEqual(steps.state, .failed)
    }

    func testNotesDoNotCountAsTurns() {
        let transcript = Transcript()
        transcript.append(.note(kind: .houseRules, text: "House rules: home/house-rules.md"))
        transcript.append(.output(text: "npm run dev"))
        XCTAssertFalse(transcript.hasTurns)
        transcript.append(.prompt(text: "Hi", date: start))
        XCTAssertTrue(transcript.hasTurns)
        XCTAssertTrue(Transcript(entries: [.legacy(rtf: Data())]).hasTurns, "an old saved conversation has turns in it")
    }

    func testRetryLineIsReplacedWhileItIsLast() {
        let transcript = Transcript()
        let first = transcript.showRetry("retrying 1 of 3")
        let second = transcript.showRetry("retrying 2 of 3")
        XCTAssertTrue(first.isNew)
        XCTAssertEqual(second.index, first.index)
        XCTAssertFalse(second.isNew)
        transcript.append(.error(text: "gave up"))
        XCTAssertTrue(transcript.showRetry("retrying 1 of 3").isNew)
    }

    func testReplyTextGrowsOneEntry() {
        let transcript = Transcript()
        let a = transcript.appendReplyText("Hel")
        let b = transcript.appendReplyText("lo")
        XCTAssertTrue(a.isNew)
        XCTAssertEqual(a.index, b.index)
        XCTAssertEqual(transcript.entries[a.index], .reply(markdown: "Hello"))
        XCTAssertEqual(transcript.endReply(), a.index)
        XCTAssertTrue(transcript.appendReplyText("Next").isNew)
    }

    // MARK: Saving

    func testTranscriptRoundTripsThroughItsSavedForm() throws {
        let transcript = Transcript()
        transcript.append(.note(kind: .houseRules, text: "House rules: home/house-rules.md"))
        transcript.append(.prompt(text: "Why is it flaky?", date: start))
        _ = transcript.addStep(TranscriptStep(id: "t1", tool: "Read", detail: "a.go", input: "/x/a.go", output: "package a"), at: start)
        _ = transcript.appendReplyText("## Cause\n\n- the clock")
        _ = transcript.endReply()
        _ = transcript.endTurn(footer: TurnFooter(ended: start, durationMs: 4200, costUSD: 0.04), failed: false)
        transcript.append(.legacy(rtf: Data("{\\rtf1 old}".utf8)))
        let data = try XCTUnwrap(transcript.encoded())
        let decoded = try XCTUnwrap(Transcript.decode(data))
        XCTAssertEqual(decoded, transcript.entries)
    }

    func testANewerFormatIsNotMisread() {
        let future = Data(#"{"version": 99, "entries": []}"#.utf8)
        XCTAssertNil(Transcript.decode(future))
        XCTAssertNil(Transcript.decode(Data("not json".utf8)))
    }

    // MARK: Lines

    func testDurations() {
        XCTAssertEqual(TranscriptText.duration(ms: 400), "under 1 s")
        XCTAssertEqual(TranscriptText.duration(ms: 42_300), "42 s")
        XCTAssertEqual(TranscriptText.duration(ms: 180_000), "3 min")
        XCTAssertEqual(TranscriptText.duration(ms: 185_000), "3 min 5 s")
        XCTAssertEqual(TranscriptText.duration(ms: 3_840_000), "1 h 4 min")
    }

    func testFooterAndCost() {
        XCTAssertEqual(TranscriptText.footer(time: "14:32", TurnFooter(ended: start, durationMs: 42_000, costUSD: 0.041)), "14:32 · 42 s · $0.04")
        XCTAssertEqual(TranscriptText.footer(time: "14:32", TurnFooter(ended: start, durationMs: 42_000, costUSD: 0.001)), "14:32 · 42 s · under $0.01")
        XCTAssertEqual(TranscriptText.footer(time: "14:32", TurnFooter(ended: start)), "14:32")
        XCTAssertEqual(TranscriptText.turnCost(total: 0.10, previousTotal: 0.04)!, 0.06, accuracy: 0.0001)
        XCTAssertEqual(TranscriptText.turnCost(total: 0.02, previousTotal: 0.40), 0.02, "a relaunched CLI counts from zero again")
        XCTAssertEqual(TranscriptText.turnCost(total: 0.02, previousTotal: nil), 0.02)
        XCTAssertNil(TranscriptText.turnCost(total: nil, previousTotal: 0.4))
    }

    func testStepsLineWhileRunningNamesTheLatestStep() {
        var group = StepGroup(steps: [step("a", "Read", "a.go"), step("b", "Bash", "go test ./auth")], started: start)
        XCTAssertEqual(TranscriptText.stepsLine(group), "2 steps · Bash · go test ./auth")
        group.steps = [step("a", "Read", "a.go")]
        XCTAssertEqual(TranscriptText.stepsLine(group), "Read · a.go")
    }

    func testStepsLineWhenDoneSumsUp() {
        let group = StepGroup(
            steps: [step("a", "Read", "a.go"), step("b", "Grep", "time.Sleep"), step("c", "Read", "b.go"), step("d", "Bash", "go test ./auth -count=30", failed: true)],
            state: .succeeded, started: start, ended: start.addingTimeInterval(14)
        )
        XCTAssertEqual(TranscriptText.stepsLine(group), "4 steps · read 2 files, searched for time.Sleep, ran go test · 1 failed · 14 s")
        XCTAssertEqual(TranscriptText.mark(group), .succeeded)
    }

    func testStepsLineLeavesOutTimeTooShortToNotice() {
        let group = StepGroup(steps: [step("a", "Read", "a.go")], state: .succeeded, started: start, ended: start.addingTimeInterval(0.2))
        XCTAssertEqual(TranscriptText.stepsLine(group), "Read · a.go")
    }

    func testSubagentStepsAreListedButNotCounted() {
        let group = StepGroup(steps: [step("a", "Task", "Explore"), step("b", "Read", "x.go", subagent: true)], state: .succeeded, started: start)
        XCTAssertEqual(TranscriptText.stepsLine(group), "Task · Explore")
        XCTAssertEqual(group.steps[1].title, "Subagent · Read · x.go")
    }

    func testMarkIsACrossOnlyWhenEverythingFailed() {
        let alone = StepGroup(steps: [step("a", "Bash", "ls /nope", failed: true)], state: .succeeded, started: start)
        XCTAssertEqual(TranscriptText.mark(alone), .failed)
        XCTAssertEqual(TranscriptText.mark(StepGroup(steps: [step("a", "Read")], state: .running, started: start)), .running)
        XCTAssertEqual(TranscriptText.mark(StepGroup(steps: [step("a", "Read")], state: .failed, started: start)), .failed)
    }

    func testSummaryStopsAfterThreeKinds() {
        let steps = [step("a", "Read", "a"), step("b", "Edit", "b"), step("c", "Bash", "make"), step("d", "WebSearch"), step("e", "Read", "c")]
        XCTAssertEqual(TranscriptText.summary(steps), "read 2 files, edited b, ran make, …")
    }

    func testNoteKinds() {
        XCTAssertEqual(NoteKind.classify("House rules: home/house-rules.md"), .houseRules)
        XCTAssertEqual(NoteKind.classify("Declined: Bash · not now"), .declined)
        XCTAssertEqual(NoteKind.classify("You approved the plan. Claude starts building."), .answered)
        XCTAssertEqual(NoteKind.classify("Compacted · 28k → 8k tokens"), .context)
        XCTAssertEqual(NoteKind.classify("Pushed feat/x"), .info)
    }

    // MARK: Step input

    func testStepInputReadsLikeWhatWasAsked() {
        XCTAssertEqual(StepDetail.input("Bash", ["command": .string("go test ./...")]), "go test ./...")
        XCTAssertEqual(StepDetail.input("Read", ["file_path": .string("/r/a.go"), "offset": .int(10), "limit": .int(5)]), "/r/a.go · from line 10, 5 lines")
        XCTAssertEqual(StepDetail.input("Edit", ["file_path": .string("/r/a.go"), "old_string": .string("teh"), "new_string": .string("the")]), "/r/a.go\n- teh\n+ the")
        XCTAssertEqual(StepDetail.input("Grep", ["pattern": .string("TODO"), "path": .string("src")]), "TODO in src")
        XCTAssertEqual(StepDetail.input("WebFetch", ["url": .string("https://example.com/a")]), "{\n  \"url\" : \"https://example.com/a\"\n}")
        XCTAssertEqual(StepDetail.short(["file_path": .string("/r/src/a.go")]), "a.go")
    }

    func testLongInputIsCut() {
        let text = (1...30).map(String.init).joined(separator: "\n")
        let shown = StepDetail.lines(text, prefix: "+ ", limit: 3)
        XCTAssertEqual(shown, "+ 1\n+ 2\n+ 3\n… 27 more lines")
    }

    // MARK: Streaming markdown

    func testOnlyFinishedParagraphsAreSettled() {
        XCTAssertEqual(MarkdownStream.settledLength("Half a sent"), 0)
        let first = "One.\n\n"
        XCTAssertEqual(MarkdownStream.settledLength(first + "Two is still"), (first as NSString).length)
    }

    func testAnOpenFenceIsNeverSplit() {
        let open = "Intro.\n\n```swift\nlet a = 1\n\nlet b = 2\n"
        XCTAssertEqual(MarkdownStream.settledLength(open), ("Intro.\n\n" as NSString).length, "the blank line inside the fence does not settle")
        let closed = open + "```\n"
        XCTAssertEqual(MarkdownStream.settledLength(closed), (closed as NSString).length)
    }

    func testAnUnfinishedFenceIsShownAsCode() {
        XCTAssertTrue(MarkdownStream.opensFence("```ts\nlet a"))
        XCTAssertTrue(MarkdownStream.opensFence("  ~~~"))
        XCTAssertFalse(MarkdownStream.opensFence("Some `code` here"))
    }

    // MARK: Paths in replies

    func testReplyPaths() {
        XCTAssertEqual(ReplyPath.parse("src/api.ts"), ReplyPath.Reference(path: "src/api.ts"))
        XCTAssertEqual(ReplyPath.parse("./src/api.ts:12"), ReplyPath.Reference(path: "src/api.ts", line: 12))
        XCTAssertEqual(ReplyPath.parse("src/api.ts#L7"), ReplyPath.Reference(path: "src/api.ts", line: 7))
        XCTAssertEqual(ReplyPath.parse("README.md"), ReplyPath.Reference(path: "README.md"))
        XCTAssertEqual(ReplyPath.parse("My%20Notes.md"), nil, "a space is not part of a path written in code")
        for notAPath in ["loadOrders(region)", "time.Now()", "https://example.com/a.ts", "npm test", "region", "--force", "a.b = c"] {
            XCTAssertNil(ReplyPath.parse(notAPath), notAPath)
        }
    }
}
