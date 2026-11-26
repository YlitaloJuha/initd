import XCTest

/// The model watcher's remedy ladder: when the judge is asked, what follows its answer, the compact (asked first by
/// default), watching after it, and the suggestions. Every step is a pure state change.
final class DriftLadderTests: XCTestCase {
    private let tripping = DriftReading(signals: [DriftSignal(kind: .rereads, count: 6, subject: "cart.ts", trips: true)], contextTokens: 820_000, contextWindow: 1_000_000)
    private let quiet = DriftReading(contextTokens: 300_000, contextWindow: 1_000_000)
    private let agreeing = DriftVerdict(degrading: true, kind: .looping, evidence: ["Read: cart.ts ×6"], compactHelps: true,
                                        keep: ["Goal: fix rounding"], summary: "It keeps re-reading cart.ts.", costUSD: 0.04)
    private let disagreeing = DriftVerdict(degrading: false, kind: .none, evidence: [], compactHelps: false, keep: [], summary: "Progressing.", costUSD: 0.03)

    private func judging() -> DriftLadder {
        var ladder = DriftLadder()
        XCTAssertEqual(ladder.turnEnded(tripping, enabled: true, autoCompact: false), [.runJudge(tripping)])
        return ladder
    }

    func testOffNothingIsShownAndNothingIsAsked() {
        var ladder = DriftLadder()
        XCTAssertEqual(ladder.turnEnded(tripping, enabled: false, autoCompact: false), [])
        XCTAssertEqual(ladder.stage, .watching)
        XCTAssertFalse(ladder.showsDrifting)
        XCTAssertEqual(ladder.judgeCalls, 0)
    }

    func testTurningOnMidSessionUsesTheHistoryAtTheNextTurn() {
        var ladder = DriftLadder()
        _ = ladder.turnEnded(tripping, enabled: false, autoCompact: false)
        XCTAssertEqual(ladder.turnEnded(tripping, enabled: true, autoCompact: false), [.runJudge(tripping)])
    }

    func testQuietReadingsAskNothing() {
        var ladder = DriftLadder()
        for _ in 0..<10 { XCTAssertEqual(ladder.turnEnded(quiet, enabled: true, autoCompact: false), []) }
        XCTAssertEqual(ladder.stage, .watching)
    }

    func testTheJudgeAgreesAndTheCompactIsOfferedFirst() {
        var ladder = judging()
        XCTAssertTrue(ladder.showsDrifting)
        XCTAssertEqual(ladder.statusText, "Checking for drift")
        XCTAssertEqual(ladder.judged(agreeing, autoCompact: false), [])
        XCTAssertEqual(ladder.stage, .offerCompact(tripping, agreeing))
        XCTAssertEqual(ladder.statusText, "Drifting? · cart.ts read 6×")
        XCTAssertEqual(ladder.judgeCostUSD, 0.04, accuracy: 0.0001)

        // Another turn while the card waits changes nothing; the card stays until answered.
        XCTAssertEqual(ladder.turnEnded(tripping, enabled: true, autoCompact: false), [])
        XCTAssertEqual(ladder.acceptCompact(), [.sendCompact("/compact Keep: Goal: fix rounding. Leave out dead ends and repeated attempts.")])
        XCTAssertEqual(ladder.statusText, "Compacting")
        ladder.compactSent()
        XCTAssertEqual(ladder.compacted(), [.resetSignals])
        XCTAssertEqual(ladder.stage, .observing(agreeing, turnsLeft: DriftLimits.observeTurns))
        XCTAssertFalse(ladder.showsDrifting)
    }

    func testAutomaticCompactSendsWithoutTheCard() {
        var ladder = judging()
        XCTAssertEqual(ladder.judged(agreeing, autoCompact: true), [.sendCompact("/compact Keep: Goal: fix rounding. Leave out dead ends and repeated attempts.")])
        XCTAssertEqual(ladder.stage, .compacting(tripping, agreeing, sent: false))
    }

    func testACompactAcceptedWhileATurnRunsGoesAtTheTurnsEnd() {
        var ladder = judging()
        _ = ladder.judged(agreeing, autoCompact: true)
        // The pane could not send (a turn was running), so it did not call compactSent.
        XCTAssertEqual(ladder.turnEnded(tripping, enabled: true, autoCompact: true).count, 1)
        XCTAssertEqual(ladder.stage, .compacting(tripping, agreeing, sent: true))
    }

    func testTheJudgeDisagreesAndItStaysQuietUntilThereIsMore() {
        var ladder = judging()
        XCTAssertEqual(ladder.judged(disagreeing, autoCompact: false), [])
        XCTAssertEqual(ladder.stage, .watching)
        XCTAssertFalse(ladder.showsDrifting)
        for _ in 0..<5 { XCTAssertEqual(ladder.turnEnded(tripping, enabled: true, autoCompact: false), [], "the same evidence is not asked about twice") }
        let more = DriftReading(signals: [DriftSignal(kind: .rereads, count: 9, subject: "cart.ts", trips: true)], contextTokens: 830_000, contextWindow: 1_000_000)
        XCTAssertEqual(ladder.turnEnded(more, enabled: true, autoCompact: false), [.runJudge(more)])
        XCTAssertEqual(ladder.judgeCalls, 2)
    }

    func testJudgeCallsAreSpacedOut() {
        var ladder = judging()
        _ = ladder.judged(disagreeing, autoCompact: false)
        let more = DriftReading(signals: [DriftSignal(kind: .rereads, count: 9, trips: true)])
        XCTAssertEqual(ladder.turnEnded(more, enabled: true, autoCompact: false), [], "one turn after a check")
        XCTAssertEqual(ladder.turnEnded(more, enabled: true, autoCompact: false), [])
        XCTAssertEqual(ladder.turnEnded(more, enabled: true, autoCompact: false), [.runJudge(more)], "three turns after")
    }

    func testTheJudgeIsCappedPerConversation() {
        var ladder = DriftLadder()
        for count in 1...DriftLimits.judgeCalls {
            for _ in 0..<DriftLimits.turnsBetweenJudgeCalls - 1 { _ = ladder.turnEnded(quiet, enabled: true, autoCompact: false) }
            let reading = DriftReading(signals: [DriftSignal(kind: .failureStreak, count: 5 + count, trips: true)])
            XCTAssertEqual(ladder.turnEnded(reading, enabled: true, autoCompact: false), [.runJudge(reading)])
            _ = ladder.judged(disagreeing, autoCompact: false)
        }
        for _ in 0..<DriftLimits.turnsBetweenJudgeCalls { _ = ladder.turnEnded(quiet, enabled: true, autoCompact: false) }
        let past = DriftReading(signals: [DriftSignal(kind: .failureStreak, count: 50, trips: true)])
        XCTAssertEqual(ladder.turnEnded(past, enabled: true, autoCompact: false), [])
        guard case .signalsOnly(_, let why) = ladder.stage else { return XCTFail("\(ladder.stage)") }
        XCTAssertTrue(why.contains("limit"))
        XCTAssertTrue(ladder.showsDrifting, "past the limit the status bar still shows the signs, without a card")
        XCTAssertEqual(ladder.costLine, "Checks in this conversation: 3 of 3, $0.09")
    }

    func testAFailedCheckShowsTheSignsWithoutACard() {
        var ladder = judging()
        ladder.judgeFailed("timed out")
        XCTAssertEqual(ladder.stage, .signalsOnly(tripping, why: "timed out"))
        XCTAssertEqual(ladder.turnEnded(quiet, enabled: true, autoCompact: false), [])
        XCTAssertEqual(ladder.stage, .watching, "it clears when the signs go")
    }

    func testSignalsComingBackAfterTheCompactLeadToSuggestions() {
        var ladder = judging()
        _ = ladder.judged(agreeing, autoCompact: false)
        _ = ladder.acceptCompact()
        ladder.compactSent()
        _ = ladder.compacted()
        XCTAssertEqual(ladder.turnEnded(quiet, enabled: true, autoCompact: false), [])
        XCTAssertEqual(ladder.stage, .observing(agreeing, turnsLeft: DriftLimits.observeTurns - 1))
        XCTAssertEqual(ladder.turnEnded(tripping, enabled: true, autoCompact: false), [], "no second check: the signs coming back are the evidence")
        XCTAssertEqual(ladder.stage, .suggesting(tripping, agreeing))
        XCTAssertEqual(ladder.judgeCalls, 1)
        ladder.dismiss()
        XCTAssertEqual(ladder.stage, .watching)
    }

    func testAQuietCompactReturnsToWatching() {
        var ladder = judging()
        _ = ladder.judged(agreeing, autoCompact: false)
        _ = ladder.acceptCompact()
        ladder.compactSent()
        _ = ladder.compacted()
        for _ in 0..<DriftLimits.observeTurns { _ = ladder.turnEnded(quiet, enabled: true, autoCompact: false) }
        XCTAssertEqual(ladder.stage, .watching)
        XCTAssertEqual(ladder.compacts, 1)
    }

    func testWhenACompactWouldNotHelpItGoesStraightToSuggestions() {
        var ladder = judging()
        var verdict = agreeing
        verdict.compactHelps = false
        verdict.kind = .lostGoal
        XCTAssertEqual(ladder.judged(verdict, autoCompact: true), [], "nothing runs by itself")
        XCTAssertEqual(ladder.stage, .suggesting(tripping, verdict))
    }

    func testAfterOneCompactTheNextAgreementSuggestsInstead() {
        var ladder = judging()
        _ = ladder.judged(agreeing, autoCompact: false)
        _ = ladder.acceptCompact()
        ladder.compactSent()
        _ = ladder.compacted()
        for _ in 0..<DriftLimits.observeTurns { _ = ladder.turnEnded(quiet, enabled: true, autoCompact: false) }
        let later = DriftReading(signals: [DriftSignal(kind: .repeatedFailure, count: 3, trips: true)])
        XCTAssertEqual(ladder.turnEnded(later, enabled: true, autoCompact: false), [.runJudge(later)])
        _ = ladder.judged(agreeing, autoCompact: false)
        XCTAssertEqual(ladder.stage, .suggesting(later, agreeing))
    }

    func testDismissingTheOfferWaitsForNewEvidence() {
        var ladder = judging()
        _ = ladder.judged(agreeing, autoCompact: false)
        ladder.dismiss()
        XCTAssertEqual(ladder.stage, .watching)
        for _ in 0..<5 { XCTAssertEqual(ladder.turnEnded(tripping, enabled: true, autoCompact: false), []) }
    }

    func testAFailedCompactSuggestsInstead() {
        var ladder = judging()
        _ = ladder.judged(agreeing, autoCompact: false)
        _ = ladder.acceptCompact()
        ladder.compactSent()
        ladder.compactFailed()
        XCTAssertEqual(ladder.stage, .suggesting(tripping, agreeing))
    }

    func testAnAnswerAfterAResetIsIgnored() {
        var ladder = judging()
        ladder.reset()
        XCTAssertEqual(ladder.judged(agreeing, autoCompact: true), [])
        XCTAssertEqual(ladder.stage, .watching)
        XCTAssertEqual(ladder.judgeCalls, 1, "the call made still counts towards the limit")
    }

    func testTurningOffClearsWhatIsShown() {
        var ladder = judging()
        _ = ladder.judged(agreeing, autoCompact: false)
        _ = ladder.turnEnded(tripping, enabled: false, autoCompact: false)
        XCTAssertFalse(ladder.showsDrifting)
    }

    // MARK: The recorded drifting session, end to end

    /// scripts/fixtures/stream/drift.jsonl and scripts/fixtures/judge/looping.json, as the app plays them with the
    /// fake CLI: the loop trips, the judge agrees, the compact is offered and done, and the signals coming back lead
    /// to the suggestions.
    func testTheRecordedDriftingSessionClimbsTheLadder() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        let stream = try String(contentsOf: root.appendingPathComponent("scripts/fixtures/stream/drift.jsonl"), encoding: .utf8)
        let parts = stream.components(separatedBy: #"{"fake":"await"}"#)
        XCTAssertEqual(parts.count, 4, "turn, compact, turn, and the handoff turn if it is chosen")
        var parser = StreamParser()
        func events(_ part: String) -> [StreamEvent] { part.split(separator: "\n").flatMap { parser.parse(String($0)) } }

        var watch = DriftWatch()
        var ladder = DriftLadder()
        watch.userMessage("Fix the rounding bug in the cart total")
        events(parts[0]).forEach { watch.observe($0) }
        let first = watch.reading()
        XCTAssertEqual(first.reasons, [
            "read cart.ts 6 times without changing it",
            "npm test failed 3 times, nothing changed between",
            "context 82 %",
        ])
        guard case .runJudge(let asked)? = ladder.turnEnded(first, enabled: true, autoCompact: false).first else { return XCTFail("no check") }

        let digest = DriftDigest.build(watch, reading: asked)
        let answer = try Data(contentsOf: root.appendingPathComponent("scripts/fixtures/judge/looping.json"))
        let reply = try OneShot.parse(answer).get()
        let verdict = try XCTUnwrap(DriftJudge.verdict(reply.object, digest: digest, costUSD: reply.costUSD))
        XCTAssertTrue(verdict.degrading, "the recorded answer's evidence is found in the digest")
        XCTAssertEqual(verdict.evidence.count, 2)
        XCTAssertEqual(ladder.judged(verdict, autoCompact: false), [])
        guard case .sendCompact(let command)? = ladder.acceptCompact().first else { return XCTFail("no compact") }
        XCTAssertTrue(command.hasPrefix("/compact Keep: Goal: line totals in the cart round half-even; "))
        ladder.compactSent()

        watch.userMessage(command) // a slash command: not a turn
        for event in events(parts[1]) {
            watch.observe(event)
            if case .compacted = event { XCTAssertEqual(ladder.compacted(), [.resetSignals]); watch.resetSignals() }
        }
        XCTAssertFalse(watch.reading().triggers, "counting starts again after the compact")

        watch.userMessage("Try once more, and look at the tax rounding too")
        events(parts[2]).forEach { watch.observe($0) }
        XCTAssertEqual(ladder.turnEnded(watch.reading(), enabled: true, autoCompact: false), [])
        XCTAssertEqual(ladder.stage, .suggesting(watch.reading(), verdict))
        XCTAssertEqual(ladder.judgeCalls, 1)
    }

    // MARK: Suggestions

    func testSuggestionsFollowWhatTheJudgeSaw() {
        XCTAssertEqual(DriftSuggestion.list(kind: .lostGoal, canUndoLastTurn: false, effort: nil), [.startFresh, .splitTask])
        XCTAssertEqual(DriftSuggestion.list(kind: .looping, canUndoLastTurn: false, effort: "medium"), [.splitTask, .startFresh, .raiseEffort("high")])
        XCTAssertEqual(DriftSuggestion.list(kind: .looping, canUndoLastTurn: false, effort: "max"), [.splitTask, .startFresh])
        XCTAssertEqual(DriftSuggestion.list(kind: .contradicting, canUndoLastTurn: true, effort: nil), [.undoLastTurn, .startFresh])
        XCTAssertEqual(DriftSuggestion.list(kind: .contradicting, canUndoLastTurn: false, effort: nil), [.startFresh])
        XCTAssertEqual(DriftSuggestion.list(kind: nil, canUndoLastTurn: true, effort: "high"), [.startFresh, .splitTask, .raiseEffort("xhigh"), .undoLastTurn])
        for suggestion in DriftSuggestion.list(kind: nil, canUndoLastTurn: true, effort: "low") {
            XCTAssertFalse(suggestion.reason.isEmpty, "every suggestion says why")
        }
    }

    func testTheFreshStartCarriesTheHandoff() {
        XCTAssertEqual(DriftSuggestion.freshStart("  Goal: x\n"), "Continue this work from the handoff below, written at the end of an earlier session.\n\nGoal: x")
    }
}
