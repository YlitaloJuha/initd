import XCTest

/// One state per conversation: transitions, precedence, the reason lines, notices and the Next That Needs You order.
final class NeedsYouTests: XCTestCase {
    private let t0 = Date(timeIntervalSinceReferenceDate: 800_000_000)
    private func at(_ seconds: TimeInterval) -> Date { t0.addingTimeInterval(seconds) }

    private func request(_ tool: String, _ input: [String: JSONValue], id: String = "r1") -> PermissionRequest {
        PermissionRequest(requestID: id, toolName: tool, input: input, suggestions: [])
    }

    private func bash(_ command: String, id: String = "r1") -> PendingAnswer {
        PendingAnswer(request("Bash", ["command": .string(command)], id: id))
    }

    private func question(_ header: String, _ text: String) -> PendingAnswer {
        let q: JSONValue = .object(["question": .string(text), "header": .string(header), "multiSelect": .bool(false),
                                    "options": .array([.object(["label": .string("Postgres"), "description": .string("")]),
                                                       .object(["label": .string("SQLite"), "description": .string("")])])])
        return PendingAnswer(request("AskUserQuestion", ["questions": .array([q])], id: "q1"))
    }

    private func plan() -> PendingAnswer {
        PendingAnswer(request("ExitPlanMode", ["plan": .string("# Plan\n- one")], id: "p1"))
    }

    private func result(_ text: String = "Added the test.", error: Bool = false, interrupted: Bool = false, command: String? = nil, ms: Int = 1) -> TurnResult {
        var r = TurnResult(subtype: error ? "error_during_execution" : "success", isError: error, text: text, durationMs: ms)
        if interrupted { r.terminalReason = "aborted_by_user" }
        r.localCommand = command
        return r
    }

    private func facts(_ id: String = "demo@", repo: String = "demo", running: Bool = false, pending: PendingAnswer? = nil,
                       stop: Bool = false, result: TurnResult? = nil, step: String? = nil, front: Bool = false) -> NeedsYou.Facts {
        NeedsYou.Facts(id: id, repoID: repo, title: repo, isRunning: running, pending: pending, stopRequested: stop,
                       result: result, step: step, inFront: front)
    }

    // MARK: Reason lines

    func testPermissionLinesSayWhatTheToolWouldDo() {
        XCTAssertEqual(NeedsYou.waitingLine(bash("npm run build")), "Wants to run npm run build")
        XCTAssertEqual(NeedsYou.waitingLine(PendingAnswer(request("Edit", ["file_path": .string("/Users/dev/demo/src/cart.ts")]))), "Wants to edit cart.ts")
        XCTAssertEqual(NeedsYou.waitingLine(PendingAnswer(request("WebFetch", ["url": .string("https://docs.example.com/a/b")]))), "Wants to fetch docs.example.com")
        XCTAssertEqual(NeedsYou.waitingLine(PendingAnswer(request("mcp__x__y", [:]))), "Wants to use mcp__x__y")
        XCTAssertEqual(NeedsYou.waitingLine(question("Database", "Which database should the cache use?")), "Asks: Database")
        XCTAssertEqual(NeedsYou.waitingLine(question("", "Which database should the cache use?")), "Asks: Which database should the cache use?")
        XCTAssertEqual(NeedsYou.waitingLine(plan()), "Plan ready")
    }

    func testLongCommandsAreClippedToOneLine() {
        let line = NeedsYou.waitingLine(bash(String(repeating: "a", count: 100) + "\nsecond line"))
        XCTAssertEqual(line.count, "Wants to run ".count + 60)
        XCTAssertTrue(line.hasSuffix("…"))
        XCTAssertFalse(line.contains("second"))
    }

    // MARK: Transitions

    func testPermissionThenAnsweredThenFinishedUnseenIsReady() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts(running: true)], now: at(0))
        XCTAssertEqual(tracker.state(of: "demo@"), .working(nil))

        let notices = tracker.update([facts(running: true, pending: bash("make test"))], now: at(1))
        XCTAssertEqual(tracker.state(of: "demo@"), .waiting(.permission, "Wants to run make test"))
        XCTAssertEqual(notices.count, 1)
        XCTAssertTrue(notices[0].isPermission)
        XCTAssertEqual(notices[0].level, .timeSensitive)
        XCTAssertEqual(tracker.needsYouCount, 1)

        tracker.update([facts(running: true, step: "Bash · make test")], now: at(2))
        XCTAssertEqual(tracker.state(of: "demo@"), .working("Bash · make test"))

        let done = tracker.update([facts(result: result("All green."))], now: at(3))
        XCTAssertEqual(tracker.state(of: "demo@"), .ready("All green."))
        XCTAssertEqual(done.map(\.level), [.passive])
        XCTAssertEqual(tracker.needsYouCount, 0)
    }

    func testWithdrawnPermissionGoesBackToWorkingWithoutANotice() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts(running: true, pending: bash("rm -rf build"))], now: at(0))
        let notices = tracker.update([facts(running: true)], now: at(1))
        XCTAssertEqual(tracker.state(of: "demo@"), .working(nil))
        XCTAssertTrue(notices.isEmpty)
    }

    func testQuestionAndPlanAreWaitingStates() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts("a@", repo: "a", running: true, pending: question("Database", "Which?")),
                        facts("b@", repo: "b", running: true, pending: plan())], now: at(0))
        XCTAssertEqual(tracker.state(of: "a@"), .waiting(.question, "Asks: Database"))
        XCTAssertEqual(tracker.state(of: "b@"), .waiting(.plan, "Plan ready"))
        XCTAssertEqual(tracker.needsYouCount, 2)
    }

    func testFinishingInFrontIsNeverUnread() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts(running: true, front: true)], now: at(0))
        tracker.update([facts(result: result(), front: true)], now: at(1))
        XCTAssertEqual(tracker.state(of: "demo@"), .idle)
    }

    func testReadyClearsWhenTheConversationComesToTheFront() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts(running: true)], now: at(0))
        tracker.update([facts(result: result())], now: at(1))
        XCTAssertEqual(tracker.state(of: "demo@"), .ready("Added the test."))
        tracker.update([facts(result: result(), front: true)], now: at(2))
        XCTAssertEqual(tracker.state(of: "demo@"), .idle)
    }

    func testMarkSeenClearsAnUnreadOutcome() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts(running: true)], now: at(0))
        tracker.update([facts(result: result(error: true))], now: at(1))
        tracker.markSeen("demo@", now: at(2))
        XCTAssertEqual(tracker.state(of: "demo@"), .idle)
        // Seen stays seen on the next update.
        tracker.update([facts(result: result(error: true))], now: at(3))
        XCTAssertEqual(tracker.state(of: "demo@"), .idle)
    }

    func testErrorResultFails() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts(running: true)], now: at(0))
        let notices = tracker.update([facts(result: result("API Error: rate limited", error: true))], now: at(1))
        XCTAssertEqual(tracker.state(of: "demo@"), .failed("API Error: rate limited"))
        XCTAssertEqual(tracker.state(of: "demo@").line, "Stopped: API Error: rate limited")
        XCTAssertEqual(notices.map(\.level), [.active])
    }

    func testProcessExitWithoutAResultFails() {
        var tracker = NeedsYou.Tracker()
        let earlier = result("Earlier turn.", ms: 5)
        tracker.update([facts(result: earlier)], now: at(0))
        tracker.update([facts(running: true, result: earlier)], now: at(1))
        tracker.update([facts(result: earlier)], now: at(2))
        guard case .failed = tracker.state(of: "demo@") else { return XCTFail("expected failed, got \(tracker.state(of: "demo@"))") }
    }

    func testStoppingIsQuiet() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts(running: true)], now: at(0))
        tracker.update([facts(running: true, stop: true)], now: at(1))
        // The stop flag is cleared by the time the turn has ended; the tracker remembers it was asked.
        let notices = tracker.update([facts(result: result("", error: true))], now: at(2))
        XCTAssertEqual(tracker.state(of: "demo@"), .stopped)
        XCTAssertFalse(tracker.state(of: "demo@").wantsAttention)
        XCTAssertTrue(notices.isEmpty)
    }

    func testInterruptedResultIsStopped() {
        XCTAssertEqual(NeedsYou.outcome(resultAtStart: nil, result: result(interrupted: true), stopAsked: false), .stopped)
    }

    func testSlashCommandsLeaveNoOutcome() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts(running: true)], now: at(0))
        let notices = tracker.update([facts(result: result("Set model to haiku", command: "model"))], now: at(1))
        XCTAssertEqual(tracker.state(of: "demo@"), .idle)
        XCTAssertTrue(notices.isEmpty)
    }

    func testNoticesAreNotRepeated() {
        var tracker = NeedsYou.Tracker()
        let waiting = facts(running: true, pending: bash("make"))
        XCTAssertEqual(tracker.update([waiting], now: at(0)).count, 1)
        XCTAssertEqual(tracker.update([waiting], now: at(1)).count, 0)
        XCTAssertEqual(tracker.update([waiting], now: at(2)).count, 0)
    }

    func testANewRequestIsANewNotice() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts(running: true, pending: bash("make", id: "r1"))], now: at(0))
        tracker.update([facts(running: true)], now: at(1))
        XCTAssertEqual(tracker.update([facts(running: true, pending: bash("make test", id: "r2"))], now: at(2)).count, 1)
    }

    func testForgottenConversationsDisappear() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts(running: true, pending: bash("make"))], now: at(0))
        tracker.update([], now: at(1))
        XCTAssertEqual(tracker.state(of: "demo@"), .idle)
        XCTAssertEqual(tracker.needsYouCount, 0)
    }

    func testWaitSinceIsWhenTheWaitBegan() {
        var tracker = NeedsYou.Tracker()
        tracker.update([facts(running: true, pending: bash("make"))], now: at(5))
        tracker.update([facts(running: true, pending: bash("make"))], now: at(9))
        XCTAssertEqual(tracker.entries["demo@"]?.since, at(5))
    }

    // MARK: Aggregates

    private func entry(_ id: String, _ repo: String, _ state: NeedsYou.State, _ since: TimeInterval) -> NeedsYou.Entry {
        NeedsYou.Entry(id: id, repoID: repo, title: repo, state: state, since: at(since))
    }

    func testRepoShowsItsMostUrgentConversation() {
        let entries = [
            entry("demo@", "demo", .ready("x"), 0),
            entry("demo@feature", "demo", .waiting(.question, "Asks: x"), 5),
            entry("demo@other", "demo", .working(nil), 1),
            entry("home@", "home", .failed("x"), 0),
            entry("home@b", "home", .working(nil), 0),
        ]
        let byRepo = NeedsYou.byRepo(entries)
        XCTAssertEqual(byRepo["demo"]?.id, "demo@feature")
        XCTAssertEqual(byRepo["home"]?.id, "home@")
    }

    func testPrecedenceOrder() {
        let states: [NeedsYou.State] = [.idle, .stopped, .ready(""), .working(nil), .failed(""), .waiting(.plan, "")]
        XCTAssertEqual(states.sorted { $0.rank < $1.rank }, [.waiting(.plan, ""), .failed(""), .working(nil), .ready(""), .stopped, .idle])
    }

    func testNextVisitsWaitingOldestFirstThenFailedThenReady() {
        let entries = [
            entry("ready@", "r", .ready("x"), 0),
            entry("late@", "l", .waiting(.permission, "x"), 9),
            entry("early@", "e", .waiting(.question, "x"), 2),
            entry("failed@", "f", .failed("x"), 1),
            entry("busy@", "b", .working(nil), 0),
            entry("idle@", "i", .idle, 0),
        ]
        XCTAssertEqual(NeedsYou.attentionOrder(entries).map(\.id), ["early@", "late@", "failed@", "ready@"])
        XCTAssertEqual(NeedsYou.next(after: nil, in: entries), "early@")
        XCTAssertEqual(NeedsYou.next(after: "busy@", in: entries), "early@")
        XCTAssertEqual(NeedsYou.next(after: "early@", in: entries), "late@")
        XCTAssertEqual(NeedsYou.next(after: "ready@", in: entries), "early@") // wraps round
        XCTAssertNil(NeedsYou.next(after: "x", in: [entry("busy@", "b", .working(nil), 0)]))
        XCTAssertNil(NeedsYou.next(after: "only@", in: [entry("only@", "o", .waiting(.plan, ""), 0)]))
    }
}
