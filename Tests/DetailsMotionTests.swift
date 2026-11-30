import XCTest

/// Detail popovers (`TipDetail`, `TipText`) and intent motion (`Intent`, `IntentMotion`).
final class DetailsMotionTests: XCTestCase {
    // MARK: Popover text

    func testPlainTextStaysAPlainTooltip() {
        let tip = TipDetail(text: "Stop")
        XCTAssertEqual(tip.title, "Stop")
        XCTAssertTrue(tip.isPlain)
    }

    func testFurtherLinesBecomeDetail() {
        let tip = TipDetail(text: "Fix the cart\nabc1234\n\nRounds to the cent")
        XCTAssertEqual(tip.title, "Fix the cart")
        XCTAssertEqual(tip.lines, ["abc1234", "Rounds to the cent"])
        XCTAssertFalse(tip.isPlain)
    }

    func testALongDottedLineSplitsButAShortOneDoesNot() {
        XCTAssertTrue(TipDetail(text: "1 commit to push · 2 to pull").isPlain)
        let long = TipDetail(text: "182,000 of 1,000,000 tokens · $1.24 this session (estimate) · claude-opus-5-5")
        XCTAssertEqual(long.title, "182,000 of 1,000,000 tokens")
        XCTAssertEqual(long.lines, ["$1.24 this session (estimate)", "claude-opus-5-5"])
    }

    func testSyncListsTheSubjectsToPush() {
        let tip = TipText.sync(ahead: 2, behind: 0, hasUpstream: true, branch: "main", toPush: ["Fix rounding", "Add tests"])
        XCTAssertEqual(tip.title, "2 commits to push")
        XCTAssertEqual(tip.lines, ["· Fix rounding", "· Add tests"])
    }

    func testSyncBothWaysAndNeverPushed() {
        let both = TipText.sync(ahead: 1, behind: 3, hasUpstream: true, branch: "main")
        XCTAssertEqual(both.title, "1 commit to push")
        XCTAssertEqual(both.lines, ["3 commits to pull"])
        XCTAssertNotNil(both.note)
        let never = TipText.sync(ahead: 4, behind: 0, hasUpstream: false, branch: "feature")
        XCTAssertEqual(never.title, "Never pushed")
        XCTAssertEqual(never.lines.first, "4 commits beyond the base branch")
        XCTAssertEqual(TipText.sync(ahead: 0, behind: 0, hasUpstream: true, branch: nil).title, "Up to date with the remote")
    }

    func testLongListsEndWithHowManyMore() {
        let subjects = (1...8).map { "Commit \($0)" }
        let lines = TipText.bullets(subjects, total: 8)
        XCTAssertEqual(lines.count, TipText.listLimit + 1)
        XCTAssertEqual(lines.last, "and 3 more")
        XCTAssertEqual(TipText.bullets(["One"], total: 4).last, "and 3 more", "the count may know of more than were listed")
    }

    func testFileStatusLetters() {
        XCTAssertEqual(TipText.fileStatus("M", staged: false).title, "Modified, not staged")
        XCTAssertEqual(TipText.fileStatus("M", staged: true).title, "Modified, staged")
        XCTAssertEqual(TipText.fileStatus("U", staged: false).title, "Untracked", "an untracked file cannot be staged or not")
        XCTAssertEqual(TipText.fileStatus("A").title, "Added")
        XCTAssertEqual(TipText.fileStatus("D").lines, ["Removed since the last commit"])
        XCTAssertEqual(TipText.fileStatus("R", renamedFrom: "old.swift").lines, ["Was old.swift"])
        XCTAssertEqual(TipText.fileStatus("M", added: 2, removed: 0).lines.last, "2 lines added")
    }

    func testLineCounts() {
        XCTAssertEqual(TipText.lineCounts(added: 2, removed: 0).title, "2 lines added")
        XCTAssertEqual(TipText.lineCounts(added: 1, removed: 7).title, "1 line added, 7 lines removed")
        XCTAssertEqual(TipText.lineCounts(added: 0, removed: 0).title, "No lines changed")
        XCTAssertEqual(TipText.lineCounts(added: 3, removed: 1, files: 2).lines, ["Across 2 files"])
    }

    func testTurnCost() {
        let tip = TipText.turnCost(0.0123, durationMs: 21_000, inputTokens: 12_400, outputTokens: 820, cacheRead: 9_000, model: "claude-haiku-5-5", steps: 3)
        XCTAssertEqual(tip.title, "$0.01 for this turn")
        XCTAssertEqual(tip.lines, ["Took 21 s", "12,400 tokens in, 9,000 from cache", "820 tokens out", "3 model calls", "claude-haiku-5-5"])
        XCTAssertEqual(tip.note, "Claude Code's estimate")
        XCTAssertEqual(TipText.turnCost(0.004, durationMs: nil, inputTokens: nil, outputTokens: nil, cacheRead: nil, model: nil, steps: nil).title, "Under $0.01 for this turn")
        XCTAssertNil(TipText.turnCost(nil, durationMs: 500, inputTokens: nil, outputTokens: nil, cacheRead: nil, model: nil, steps: 1).note)
    }

    func testDurations() {
        XCTAssertEqual(TipText.duration(4_200), "4.2 s")
        XCTAssertEqual(TipText.duration(72_000), "1 min 12 s")
        XCTAssertEqual(TipText.duration(120_000), "2 min")
        XCTAssertEqual(TipText.duration(3_780_000), "1 h 3 min")
    }

    func testChecksAndReviews() {
        XCTAssertEqual(TipText.checks(passed: 3, failed: 0, pending: 0).title, "All 3 checks passed")
        let failing = TipText.checks(passed: 2, failed: 1, pending: 1, failing: ["lint"])
        XCTAssertEqual(failing.title, "1 of 4 checks failed")
        XCTAssertEqual(failing.lines, ["2 passed", "1 failed", "1 running", "✗ lint"])
        XCTAssertEqual(TipText.review("CHANGES_REQUESTED", by: "ana").lines, ["ana asked for changes before merging"])
        XCTAssertEqual(TipText.review("APPROVED").title, "Approved")
    }

    func testBranchSync() {
        XCTAssertEqual(TipText.branchSync(branch: "x", ahead: 0, behind: 0, upstream: nil).title, "Not pushed")
        XCTAssertEqual(TipText.branchSync(branch: "x", ahead: 2, behind: 1, upstream: "origin/x").title, "Diverged from origin/x")
        XCTAssertEqual(TipText.branchSync(branch: "x", ahead: 0, behind: 1, upstream: "origin/x").lines, ["1 commit on origin/x not here"])
    }

    func testPositionAndPermissionMode() {
        XCTAssertEqual(TipText.position(line: 12, column: 4, endLine: 12, length: 5, totalLines: 300).lines, ["5 characters selected", "300 lines in the file"])
        XCTAssertEqual(TipText.position(line: 3, column: 1, endLine: 9, length: 0, totalLines: nil).title, "Lines 3 to 9")
        XCTAssertEqual(TipText.permissionMode("Plan").lines, ["Claude plans first and asks before changing anything"])
    }

    func testAddingLeavesNoRepeats() {
        let tip = TipDetail("Title", lines: ["a"]).adding(["a", "b"], note: "n")
        XCTAssertEqual(tip.lines, ["a", "b"])
        XCTAssertEqual(tip.note, "n")
        XCTAssertEqual(tip.text, "Title\na\nb\nn")
    }

    func testReaderSummary() {
        XCTAssertEqual(TipText.summary("+3 −1").title, "3 lines added, 1 line removed")
        XCTAssertEqual(TipText.summary("412 lines").title, "412 lines")
    }

    func testGitOutputs() {
        XCTAssertEqual(TipText.numstat("3\t1\ta.swift\n-\t-\tlogo.png\n2\t0\tb.swift\n")?.added, 5)
        XCTAssertEqual(TipText.numstat("3\t1\ta.swift\n")?.removed, 1)
        XCTAssertNil(TipText.numstat(""))
        let counts = TipText.statusCounts("M  staged.swift\n M unstaged.swift\n?? new.swift\nA  added.swift\n")
        XCTAssertEqual(counts.staged, 2)
        XCTAssertEqual(counts.untracked, 1)
        XCTAssertEqual(TipText.subjects("Fix\n\n Add tests \n"), ["Fix", "Add tests"])
    }

    // MARK: Intent motion

    func testEveryIntentHasAMotionAndNavigationNeverMoves() {
        for intent in Intent.allCases { XCTAssertNotEqual(intent.motion, .shake, "\(intent) shakes only when it fails") }
        for name in Intent.navigation { XCTAssertNil(Intent.of(action: name), "\(name) is navigation") }
        XCTAssertTrue(Set(Intent.actions.keys).isDisjoint(with: Intent.navigation))
    }

    func testIntentsNamedInTheBrief() {
        XCTAssertEqual(Intent.of(action: "pushBranch:"), .push)
        XCTAssertEqual(Intent.of(action: "commitChanges:"), .commit)
        XCTAssertEqual(Intent.of(action: "runConfiguration:"), .run)
        XCTAssertEqual(Intent.of(action: "sendOrStop:"), .send)
        XCTAssertEqual(Intent.of(action: "undoLastTurn:"), .rollback)
        XCTAssertNil(Intent.of(action: "toggleRunTool:"))
        XCTAssertNil(Intent.of(action: "showSettings:"))
        XCTAssertEqual(Intent.push.motion, .lift)
        XCTAssertEqual(Intent.run.motion, .nudge)
        XCTAssertEqual(Intent.merge.motion, .join)
        XCTAssertEqual(Intent.send.motion, .fly)
        XCTAssertEqual(Intent.pull.motion, .drop)
    }

    func testEveryMotionStartsAndEndsAtRest() {
        for motion in IntentMotion.allCases {
            XCTAssertEqual(motion.pose(at: 0), .rest, "\(motion) starts at rest")
            let end = motion.pose(at: 1)
            XCTAssertEqual(end.scale, 1, accuracy: 1e-9, "\(motion)")
            XCTAssertEqual(end.scaleX, 1, accuracy: 1e-9, "\(motion)")
            XCTAssertEqual(end.dx, 0, accuracy: 1e-9, "\(motion)")
            XCTAssertEqual(end.dy, 0, accuracy: 1e-9, "\(motion)")
        }
    }

    func testMotionsGoTheWayTheySay() {
        let sizes = IntentMotion.Sizes()
        XCTAssertEqual(IntentMotion.lift.pose(at: 0.4).dy, -sizes.travel, accuracy: 1e-9, "the push arrow lifts")
        XCTAssertGreaterThan(IntentMotion.drop.pose(at: 0.4).dy, 0)
        XCTAssertGreaterThan(IntentMotion.nudge.pose(at: 0.4).dx, 0, "▶ nudges forward")
        XCTAssertLessThan(IntentMotion.rewind.pose(at: 0.4).dx, 0)
        XCTAssertLessThan(IntentMotion.join.pose(at: 0.4).scaleX, 1)
        XCTAssertLessThan(IntentMotion.fly.pose(at: 0.4).dy, -sizes.travel, "send flies further than a lift")
        XCTAssertLessThan(IntentMotion.pop.pose(at: 0.25).scale, 1, "pressed in")
        XCTAssertEqual(IntentMotion.pop.pose(at: 0.6).scale, sizes.pop, accuracy: 1e-9, "then past full size")
        let shake = (0...20).map { IntentMotion.shake.pose(at: Double($0) / 20).dx }
        XCTAssertTrue(shake.contains { $0 > 0 } && shake.contains { $0 < 0 }, "a shake goes both ways")
        XCTAssertLessThanOrEqual(shake.map(abs).max() ?? 0, sizes.shake)
    }

    func testSamplesCoverTheMotion() {
        let samples = IntentMotion.lift.samples(10)
        XCTAssertEqual(samples.count, 11)
        XCTAssertEqual(samples.first, .rest)
    }

    // MARK: Run tool window icon

    func testTheRunToolWindowIsAConsoleNotARunButton() {
        XCTAssertEqual(IconArt.symbols[ToolWindow.run.symbol], .console)
        XCTAssertNotEqual(IconArt.symbols[ToolWindow.run.symbol], .run, "▶ is the toolbar's run button")
    }
}
