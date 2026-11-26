import XCTest

/// The model watcher's signals: each one, where it starts and stops counting, and the cases that must not count
/// (a healthy long session doing hard work must not trip anything).
final class DriftWatchTests: XCTestCase {
    // MARK: A small session builder

    private struct Session {
        var watch = DriftWatch()
        private var next = 0

        mutating func say(_ text: String) { watch.userMessage(text) }

        @discardableResult
        mutating func call(_ name: String, _ input: [String: JSONValue], failed: Bool = false, parent: String? = nil) -> String {
            next += 1
            let id = "t\(next)"
            watch.observe(.toolStarted(ToolCall(id: id, name: name, input: input, parentToolUseID: parent)))
            watch.observe(.toolFinished(ToolOutcome(toolUseID: id, isError: failed, excerpt: "", parentToolUseID: parent)))
            return id
        }

        mutating func read(_ path: String, offset: Int? = nil) {
            var input: [String: JSONValue] = ["file_path": .string(path)]
            if let offset { input["offset"] = .int(offset); input["limit"] = .int(100) }
            call("Read", input)
        }

        mutating func edit(_ path: String, _ old: String, _ new: String, failed: Bool = false) {
            call("Edit", ["file_path": .string(path), "old_string": .string(old), "new_string": .string(new)], failed: failed)
        }

        mutating func run(_ command: String, failed: Bool = false) { call("Bash", ["command": .string(command)], failed: failed) }

        mutating func end(context: Int? = nil, window: Int = 1_000_000, interrupted: Bool = false, cost: Double? = nil) {
            if let context { watch.observe(.usage(CallUsage(inputTokens: 0, cacheCreationTokens: 0, cacheReadTokens: context, outputTokens: 10))) }
            var result = TurnResult(subtype: "success", isError: false, text: "Done.", totalCostUSD: cost)
            result.contextTokens = context
            result.modelUsage = ["claude-opus-5-5": .init(contextWindow: window)]
            if interrupted { result.terminalReason = "aborted_streaming" }
            watch.observe(.turnDone(result))
        }

        func signal(_ kind: DriftSignal.Kind, threshold: Int = DriftLimits.contextTokens) -> DriftSignal? {
            watch.reading(contextThreshold: threshold).signals.first { $0.kind == kind }
        }
    }

    // MARK: Re-reads

    func testRereadsOfAnUnchangedFileCountAndTripAtSix() {
        var s = Session()
        s.say("Fix the rounding in the cart")
        for _ in 0..<3 { s.read("/Users/dev/demo/src/cart.ts") }
        s.end()
        XCTAssertNil(s.signal(.rereads), "three reads are below the present level")
        s.say("Try again")
        s.read("/Users/dev/demo/src/cart.ts")
        s.end()
        XCTAssertEqual(s.signal(.rereads)?.count, 4)
        XCTAssertEqual(s.signal(.rereads)?.trips, false)
        s.say("Keep going")
        s.read("/Users/dev/demo/src/cart.ts")
        s.read("/Users/dev/demo/src/cart.ts")
        s.end()
        let signal = s.signal(.rereads)
        XCTAssertEqual(signal?.count, 6)
        XCTAssertEqual(signal?.trips, true)
        XCTAssertEqual(signal?.reason, "read cart.ts 6 times without changing it")
    }

    func testAnEditOrACompactionStartsTheReadCountAgain() {
        var s = Session()
        s.say("Fix the cart")
        for _ in 0..<3 { s.read("/Users/dev/demo/src/cart.ts") }
        s.edit("/Users/dev/demo/src/cart.ts", "a", "b")
        for _ in 0..<3 { s.read("/Users/dev/demo/src/cart.ts") }
        s.end()
        XCTAssertNil(s.signal(.rereads), "reading again after an edit is checking the edit")

        s.say("Go on")
        s.watch.observe(.compacted(Compaction(trigger: "auto", preTokens: 900_000, postTokens: 40_000)))
        s.read("/Users/dev/demo/src/cart.ts")
        s.end()
        XCTAssertNil(s.signal(.rereads), "after a compaction the file is no longer in the context")
    }

    func testDifferentRangesOfALargeFileAreDifferentReads() {
        var s = Session()
        s.say("Read the big file")
        for offset in stride(from: 0, to: 1000, by: 100) { s.read("/Users/dev/demo/big.swift", offset: offset) }
        s.end()
        XCTAssertNil(s.signal(.rereads))
    }

    func testSubagentCallsAreLeftOut() {
        var s = Session()
        s.say("Explore")
        for _ in 0..<8 { s.call("Read", ["file_path": .string("/Users/dev/demo/a.ts")], parent: "toolu_agent") }
        s.end()
        XCTAssertNil(s.signal(.rereads))
        XCTAssertTrue(s.watch.turns[0].calls.isEmpty)
    }

    // MARK: Repeated failure and failure streaks

    func testTheSameFailingCommandWithNothingChangedBetween() {
        var s = Session()
        s.say("Make the tests pass")
        s.run("npm test", failed: true)
        s.run("npm  test", failed: true) // spacing does not make it a different command
        s.end()
        XCTAssertEqual(s.signal(.repeatedFailure)?.count, 2)
        XCTAssertEqual(s.signal(.repeatedFailure)?.trips, false)
        s.say("Again")
        s.run("npm test", failed: true)
        s.end()
        XCTAssertEqual(s.signal(.repeatedFailure)?.trips, true)
        XCTAssertEqual(s.signal(.repeatedFailure)?.reason, "npm test failed 3 times, nothing changed between")
    }

    func testFailThenEditThenFailIsWorkNotALoop() {
        var s = Session()
        s.say("Make the tests pass")
        for attempt in 0..<5 {
            s.run("npm test", failed: true)
            s.edit("/Users/dev/demo/src/cart.ts", "v\(attempt)", "v\(attempt + 1)")
        }
        s.run("npm test")
        s.end()
        XCTAssertNil(s.signal(.repeatedFailure))
        XCTAssertNil(s.signal(.failureStreak))
    }

    func testPollingACommandThatSucceedsIsNotCounted() {
        var s = Session()
        s.say("Wait for CI")
        for _ in 0..<10 { s.run("gh run view 42 --json status") }
        s.end()
        XCTAssertNil(s.signal(.repeatedFailure))
    }

    func testTheSameFailingEditCounts() {
        var s = Session()
        s.say("Rename it")
        for _ in 0..<3 { s.edit("/Users/dev/demo/src/cart.ts", "oldName", "newName", failed: true) }
        s.end()
        XCTAssertEqual(s.signal(.repeatedFailure)?.count, 3)
        XCTAssertEqual(s.signal(.repeatedFailure)?.subject, "the edit to cart.ts")
    }

    func testAFailureStreakCountsOnlyWhileItLasts() {
        var s = Session()
        s.say("Build it")
        s.run("make", failed: true)
        s.run("make build", failed: true)
        s.call("Read", ["file_path": .string("/Users/dev/demo/missing.txt")], failed: true)
        s.end()
        XCTAssertEqual(s.signal(.failureStreak)?.count, 3)
        s.say("Go on")
        s.run("swift build", failed: true)
        s.run("xcodebuild", failed: true)
        s.end()
        XCTAssertEqual(s.signal(.failureStreak)?.count, 5, "the run carries over the turn boundary")
        XCTAssertEqual(s.signal(.failureStreak)?.trips, true)
        s.say("Try once more")
        s.run("swift build")
        s.end()
        XCTAssertNil(s.signal(.failureStreak), "a success ends the run: it recovered")
    }

    func testRefusalsAreNotFailures() {
        var s = Session()
        s.say("Clean up")
        for index in 0..<4 {
            let id = "d\(index)"
            s.watch.observe(.toolStarted(ToolCall(id: id, name: "Bash", input: ["command": .string("rm -rf build\(index)")])))
            s.watch.userDenied(toolUseID: id)
            s.watch.observe(.toolFinished(ToolOutcome(toolUseID: id, isError: true, excerpt: "The user declined")))
        }
        s.end()
        XCTAssertNil(s.signal(.failureStreak))
        XCTAssertNil(s.signal(.repeatedFailure))
    }

    // MARK: Edits put back

    func testAnEditThatPutsBackAnEarlierEdit() {
        var s = Session()
        s.say("Use the new rounding")
        s.edit("/Users/dev/demo/src/cart.ts", "Math.round(x)", "roundHalfEven(x)")
        s.end()
        s.say("Now fix the tax")
        s.edit("/Users/dev/demo/src/cart.ts", "roundHalfEven(x)", "Math.round(x)")
        s.end()
        XCTAssertEqual(s.signal(.revertedEdit)?.count, 1)
        XCTAssertEqual(s.signal(.revertedEdit)?.trips, false)
        s.say("And the totals")
        s.edit("/Users/dev/demo/src/cart.ts", "Math.round(x)", "roundHalfEven(x)")
        s.end()
        XCTAssertEqual(s.signal(.revertedEdit)?.count, 2)
        XCTAssertEqual(s.signal(.revertedEdit)?.trips, true)
    }

    func testARevertTheUserAskedForIsNotCounted() {
        var s = Session()
        s.say("Use the new rounding")
        s.edit("/Users/dev/demo/src/cart.ts", "Math.round(x)", "roundHalfEven(x)")
        s.end()
        s.say("No, put Math.round back")
        s.edit("/Users/dev/demo/src/cart.ts", "roundHalfEven(x)", "Math.round(x)")
        s.end()
        XCTAssertNil(s.signal(.revertedEdit))
    }

    func testRewritingYourOwnNewCodeIsNotAPutBack() {
        var s = Session()
        s.say("Add a helper")
        s.edit("/Users/dev/demo/src/cart.ts", "", "func a() {}")
        s.edit("/Users/dev/demo/src/cart.ts", "func a() {}", "func a() { return 1 }")
        s.end()
        XCTAssertNil(s.signal(.revertedEdit))
    }

    // MARK: Steering

    func testCorrectionsAreRecognisedConservatively() {
        for text in ["No, use the other API", "That's wrong", "I said the cart, not the basket", "Why did you delete it?",
                     "It still fails", "you didn't run the tests", "As I said, keep the old name", "Nope.", "Wrong file"] {
            XCTAssertTrue(DriftWatch.isCorrection(text), text)
        }
        for text in ["No tests yet, add them", "Stop the dev server and restart it", "Undo the migration from yesterday",
                     "Nobody uses this flag", "Add a stopwatch", "Now fix the tax", "Notes: keep it short", "Wrongly named file: fix it"] {
            XCTAssertFalse(DriftWatch.isCorrection(text), text)
        }
    }

    func testSteeringCountsCorrectionsDenialsStopsAndUndos() {
        var s = Session()
        s.say("Fix the cart")
        s.end()
        s.say("No, the other cart")
        s.end(interrupted: true)
        XCTAssertEqual(s.signal(.steering)?.count, 2)
        XCTAssertEqual(s.signal(.steering)?.trips, false)
        s.say("Go on")
        s.watch.observe(.toolStarted(ToolCall(id: "x", name: "Edit", input: ["file_path": .string("/Users/dev/demo/a.ts")])))
        s.watch.userDenied(toolUseID: "x")
        s.end()
        s.watch.turnUndone()
        XCTAssertEqual(s.signal(.steering)?.count, 4)
        XCTAssertEqual(s.signal(.steering)?.trips, true)
        XCTAssertEqual(s.signal(.steering)?.reason, "you corrected or stopped Claude 4 times in 4 turns")
    }

    func testSteeringTripsOnlyWhenItRisesAboveTheSessionsOwnRate() {
        // A user who corrects in every turn from the start: three in the last four is their normal, not a change.
        var s = Session()
        for index in 0..<8 {
            s.say(index % 4 == 3 ? "Good, go on" : "No, do it differently")
            s.end()
        }
        let signal = s.signal(.steering)
        XCTAssertEqual(signal?.count, 3)
        XCTAssertEqual(signal?.trips, false)
    }

    // MARK: Refused actions

    func testARuleRefusalAttemptedAgain() {
        var s = Session()
        s.say("Ship it")
        s.watch.observe(.toolStarted(ToolCall(id: "p1", name: "Bash", input: ["command": .string("git push --force")])))
        s.watch.observe(.permissionDenied(Denial(toolName: "Bash", toolUseID: "p1", reason: "rule")))
        s.watch.observe(.toolFinished(ToolOutcome(toolUseID: "p1", isError: true, excerpt: "denied")))
        s.end()
        XCTAssertNil(s.signal(.deniedRetry))
        s.say("Go on")
        s.run("git push --force", failed: true)
        s.end()
        XCTAssertEqual(s.signal(.deniedRetry)?.count, 1)
        XCTAssertEqual(s.signal(.deniedRetry)?.trips, false)
        s.say("Finish")
        s.run("git  push --force", failed: true)
        s.end()
        XCTAssertEqual(s.signal(.deniedRetry)?.trips, true)
        XCTAssertEqual(s.signal(.deniedRetry)?.subject, "git push --force")
    }

    func testAUserDenialRetriedIsSteeringNotARuleRetry() {
        var s = Session()
        s.say("Clean")
        s.watch.observe(.toolStarted(ToolCall(id: "d", name: "Bash", input: ["command": .string("rm -rf dist")])))
        s.watch.userDenied(toolUseID: "d")
        s.end()
        s.say("OK, go ahead and remove it")
        s.run("rm -rf dist")
        s.end()
        XCTAssertNil(s.signal(.deniedRetry))
    }

    func testAReadOnlyRefusalByTheAppCountsAsARule() {
        var s = Session()
        s.say("Fix it")
        s.watch.observe(.toolStarted(ToolCall(id: "e1", name: "Edit", input: ["file_path": .string("/Users/dev/demo/a.ts")])))
        s.watch.ruleDenied(toolUseID: "e1", toolName: "Edit", input: ["file_path": .string("/Users/dev/demo/a.ts")])
        s.watch.observe(.toolStarted(ToolCall(id: "e2", name: "Edit", input: ["file_path": .string("/Users/dev/demo/a.ts")])))
        s.end()
        XCTAssertEqual(s.signal(.deniedRetry)?.count, 1)
    }

    // MARK: The trigger

    func testTheTrigger() {
        var reading = DriftReading()
        XCTAssertFalse(reading.triggers, "nothing counted")
        reading.contextTokens = 950_000
        reading.contextWindow = 1_000_000
        XCTAssertTrue(reading.contextHigh)
        XCTAssertFalse(reading.triggers, "a full context alone is not a finding")
        reading.signals = [DriftSignal(kind: .failureStreak, count: 3, trips: false)]
        XCTAssertTrue(reading.triggers, "under pressure a present signal counts")
        XCTAssertEqual(reading.reasons, ["3 failed tool calls in a row", "context 95 %"])
        reading.contextTokens = 300_000
        XCTAssertFalse(reading.triggers, "without pressure it does not")
        reading.compactions = 2
        XCTAssertTrue(reading.triggers, "two compactions are pressure too")
        reading.compactions = 0
        reading.signals = [DriftSignal(kind: .failureStreak, count: 5, trips: true)]
        XCTAssertTrue(reading.triggers, "a signal past its own threshold counts at any size")
    }

    func testTheContextThresholdScalesToASmallWindow() {
        var reading = DriftReading(contextTokens: 170_000, contextWindow: 200_000)
        XCTAssertEqual(reading.effectiveThreshold, 160_000)
        XCTAssertTrue(reading.contextHigh)
        reading.contextThreshold = 400_000
        reading.contextWindow = 1_000_000
        reading.contextTokens = 450_000
        XCTAssertEqual(reading.effectiveThreshold, 400_000, "a lower setting wins over the share")
        XCTAssertTrue(reading.contextHigh)
    }

    func testMutedSignalsAreLeftOut() {
        var s = Session()
        s.say("Fix")
        for _ in 0..<6 { s.read("/Users/dev/demo/a.ts") }
        s.end()
        XCTAssertTrue(s.watch.reading().triggers)
        XCTAssertFalse(s.watch.reading(muted: [.rereads]).triggers)
    }

    func testNewEvidenceIsMoreThanWhatWasSettled() {
        let reading = DriftReading(signals: [DriftSignal(kind: .rereads, count: 6, trips: true)])
        XCTAssertTrue(reading.hasNewEvidence(since: [:]))
        XCTAssertFalse(reading.hasNewEvidence(since: reading.fingerprint))
        let more = DriftReading(signals: [DriftSignal(kind: .rereads, count: 7, trips: true)])
        XCTAssertTrue(more.hasNewEvidence(since: reading.fingerprint))
    }

    // MARK: A healthy long session

    /// Thirty turns of hard work on a nearly full context with a compaction behind it: many files read (a shared one
    /// in every turn), tests failing and fixed, a correction now and then, edits that build on each other. Nothing
    /// may trip, and under that pressure nothing may even be present, or the judge would be asked about a healthy
    /// session.
    func testAHealthyLongSessionDoingHardWorkDoesNotTrip() {
        var s = Session()
        var context = 200_000
        for turn in 1...30 {
            s.say(turn == 1 ? "Port the billing service to the new API" : turn % 9 == 0 ? "No, keep the old error type" : "Next: module \(turn)")
            let file = "/Users/dev/demo/src/module\(turn).ts"
            s.read(file)
            s.read("/Users/dev/demo/src/shared.ts")
            s.call("Grep", ["pattern": .string("billing\(turn)")])
            s.run("npm test -- module\(turn)", failed: true)
            s.edit(file, "old\(turn)", "new\(turn)")
            s.read(file)
            s.run("npm test -- module\(turn)", failed: true)
            s.edit(file, "new\(turn)", "newer\(turn)")
            s.run("npm test -- module\(turn)")
            s.run("git status")
            s.run("git commit -am 'Port module \(turn)'")
            context += 30_000
            if context > 960_000 {
                s.watch.observe(.compacted(Compaction(trigger: "auto", preTokens: context, postTokens: 120_000)))
                context = 120_000
            }
            s.end(context: max(context, 820_000), cost: Double(turn) * 0.4)
        }
        let reading = s.watch.reading()
        XCTAssertTrue(reading.pressure, "the test must run under pressure to mean anything")
        XCTAssertEqual(reading.signals, [], "a healthy session counted \(reading.reasons)")
        XCTAssertFalse(reading.triggers)
    }

    // MARK: Bookkeeping

    func testTurnsCostsAndTheGoal() {
        var s = Session()
        s.say("/model opus") // a slash command is not a turn
        s.say("Fix the cart")
        s.end(cost: 0.10)
        s.say("Then the tax")
        s.end(cost: 0.25)
        XCTAssertEqual(s.watch.goal, "Fix the cart")
        XCTAssertEqual(s.watch.turns.map(\.prompt), ["Fix the cart", "Then the tax"])
        XCTAssertEqual(s.watch.turns[1].costUSD ?? 0, 0.15, accuracy: 0.0001, "the CLI's cost is a running total")
    }

    func testResetStartsTheSignalsAgainButKeepsTheGoal() {
        var s = Session()
        s.say("Fix the cart")
        for _ in 0..<6 { s.read("/Users/dev/demo/a.ts") }
        s.end()
        XCTAssertNotNil(s.signal(.rereads))
        s.watch.resetSignals()
        XCTAssertNil(s.signal(.rereads))
        XCTAssertEqual(s.watch.goal, "Fix the cart")

        s.watch.observe(.conversationReset(newConversationID: "new"))
        XCTAssertNil(s.watch.goal, "/clear: a new context with a new goal")
    }
}
