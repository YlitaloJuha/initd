import XCTest

final class ObservedSessionsTests: XCTestCase {
    private static let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("scripts/fixtures/observed")
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    private func fixture(_ n: Int) throws -> Data {
        try Data(contentsOf: Self.fixtures.appendingPathComponent("7c1e2a40-0000-4000-8000-00000000000\(n).jsonl"))
    }

    func testFixturesHoldNoHomePathButTheMadeUpOne() throws {
        let names = try FileManager.default.contentsOfDirectory(atPath: Self.fixtures.path).filter { $0.hasSuffix(".jsonl") }
        XCTAssertEqual(names.count, 3)
        let homePath = try NSRegularExpression(pattern: "/Users/(?!dev\\b)")
        for name in names {
            let text = try String(contentsOf: Self.fixtures.appendingPathComponent(name), encoding: .utf8)
            XCTAssertNil(homePath.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)), name)
        }
    }

    // MARK: Folder names

    func testProjectFolderNamesMatchClaudeCodes() {
        XCTAssertEqual(ClaudeSessionFile.projectFolderName(for: "/Users/dev/Work Projects/initd"), "-Users-dev-Work-Projects-initd")
        XCTAssertEqual(ClaudeSessionFile.projectFolderName(for: "/Users/dev/initd/.claude/worktrees/cart-fix"),
                       "-Users-dev-initd--claude-worktrees-cart-fix")
    }

    func testARepoOwnsItsFolderAndItsWorktreesButNotALookAlike() {
        let names = ["-Users-dev-Work-Projects-initd", "-Users-dev-Work-Projects-initd--claude-worktrees-cart-fix",
                     "-Users-dev-Work-Projects-initd-old", "-Users-dev-Work-Projects-initdx--claude-worktrees-a", "-Users-dev"]
        XCTAssertEqual(ObservedSessions.projectFolders(for: "/Users/dev/Work Projects/initd", among: names),
                       ["-Users-dev-Work-Projects-initd", "-Users-dev-Work-Projects-initd--claude-worktrees-cart-fix"])
    }

    func testWorktreeAndBelonging() {
        XCTAssertEqual(ObservedSessions.worktree(of: "/w/demo/.claude/worktrees/cart-fix/src", in: "/w/demo"), "cart-fix")
        XCTAssertNil(ObservedSessions.worktree(of: "/w/demo/src", in: "/w/demo"))
        XCTAssertTrue(ObservedSessions.belongs("/w/demo/src", to: "/w/demo"))
        XCTAssertFalse(ObservedSessions.belongs("/w/demo-old", to: "/w/demo"))
    }

    // MARK: Processes

    func testSessionIDComesFromAnyResumeSpelling() {
        func process(_ arguments: [String]) -> ClaudeProcess {
            ClaudeProcess(pid: 1, parent: 0, cwd: "/w", executable: "/bin/claude", arguments: arguments)
        }
        XCTAssertEqual(process(["--verbose", "--resume=abc"]).sessionID, "abc")
        XCTAssertEqual(process(["--resume", "abc", "--verbose"]).sessionID, "abc")
        XCTAssertEqual(process(["-r", "abc"]).sessionID, "abc")
        XCTAssertEqual(process(["--session-id", "abc"]).sessionID, "abc")
        XCTAssertNil(process(["--resume", "--verbose"]).sessionID)
        XCTAssertNil(process(["--verbose"]).sessionID)
    }

    func testOriginFromEntrypointElseFromTheExecutable() {
        XCTAssertEqual(ObservedSession.Origin.of(entrypoint: "claude-desktop", executable: nil), .app)
        XCTAssertEqual(ObservedSession.Origin.of(entrypoint: "cli", executable: nil), .terminal)
        XCTAssertEqual(ObservedSession.Origin.of(entrypoint: "sdk-cli", executable: nil), .elsewhere)
        XCTAssertEqual(ObservedSession.Origin.of(entrypoint: nil, executable: "/Users/dev/Library/Application Support/Claude/claude-code/2.1/claude"), .app)
        XCTAssertEqual(ObservedSession.Origin.of(entrypoint: nil, executable: "/opt/homebrew/bin/claude"), .terminal)
    }

    private func file(_ folder: String, _ id: String, minutesAgo: Double) -> TranscriptFile {
        TranscriptFile(path: "/h/.claude/projects/\(folder)/\(id).jsonl", size: 10, modified: now.addingTimeInterval(-minutesAgo * 60))
    }

    func testProcessesClaimTheirTranscriptsAndRecentOnesCountWithoutOne() {
        let folder = ClaudeSessionFile.projectFolderName(for: "/w/demo")
        let tree = ClaudeSessionFile.projectFolderName(for: "/w/demo/.claude/worktrees/pdf")
        let transcripts = [
            folder: [file(folder, "resumed", minutesAgo: 90), file(folder, "newest", minutesAgo: 2), file(folder, "old", minutesAgo: 600),
                     file(folder, "mine", minutesAgo: 1)],
            tree: [file(tree, "recent", minutesAgo: 1)],
        ]
        let processes = [
            ClaudeProcess(pid: 10, parent: 1, cwd: "/w/demo", executable: "/bin/claude", arguments: ["--resume=resumed"]),
            ClaudeProcess(pid: 11, parent: 1, cwd: "/w/demo", executable: "/bin/claude", arguments: [], started: now.addingTimeInterval(-3600)),
        ]
        let open = ObservedSessions.open(processes: processes, transcripts: transcripts, ignored: ["mine"], now: now)
        XCTAssertEqual(Set(open.map(\.file.id)), ["resumed", "newest", "recent"])
        XCTAssertEqual(open.first { $0.file.id == "resumed" }?.process?.pid, 10)
        XCTAssertEqual(open.first { $0.file.id == "newest" }?.process?.pid, 11)
        XCTAssertNil(open.first { $0.file.id == "recent" }?.process)
    }

    func testAProcessWithoutAnIDNeverClaimsATranscriptOlderThanItself() {
        let folder = ClaudeSessionFile.projectFolderName(for: "/w/demo")
        let transcripts = [folder: [file(folder, "old", minutesAgo: 600)]]
        let process = ClaudeProcess(pid: 11, parent: 1, cwd: "/w/demo", executable: "/bin/claude", arguments: [], started: now.addingTimeInterval(-60))
        XCTAssertTrue(ObservedSessions.open(processes: [process], transcripts: transcripts, ignored: [], now: now).isEmpty)
    }

    func testInitdsOwnSessionsAreLeftOutEvenWithAProcess() {
        let folder = ClaudeSessionFile.projectFolderName(for: "/w/demo")
        let transcripts = [folder: [file(folder, "mine", minutesAgo: 0.1)]]
        let process = ClaudeProcess(pid: 10, parent: 1, cwd: "/w/demo", executable: "/bin/claude", arguments: ["--resume", "mine"])
        XCTAssertTrue(ObservedSessions.open(processes: [process], transcripts: transcripts, ignored: ["mine"], now: now).isEmpty)
    }

    // MARK: Summary

    func testSummaryTakesTheGivenTitleBranchAndLastActivity() throws {
        let summary = TranscriptSummary.read(head: try fixture(1), tail: nil)
        XCTAssertEqual(summary.displayTitle, "Cart total off by a cent")
        XCTAssertEqual(summary.firstPrompt, "The cart total is off by a cent on some orders. Find out why and fix it.")
        XCTAssertEqual(summary.branch, "main")
        XCTAssertEqual(summary.entrypoint, "claude-desktop")
        XCTAssertEqual(summary.prompts, 1)
        XCTAssertFalse(summary.turnEnded, "the last line is a tool call still running")
        XCTAssertEqual(summary.lastActivity, TranscriptLines.date(.string("2026-11-30T09:00:15.000Z")))
    }

    func testSummarySkipsCommandEchoesAndKnowsWhenATurnEnded() throws {
        let summary = TranscriptSummary.read(head: try fixture(2), tail: nil)
        XCTAssertEqual(summary.displayTitle, "Add a PDF receipt download to the order page.")
        XCTAssertEqual(summary.cwd, "/Users/dev/demo/.claude/worktrees/receipt-pdf")
        XCTAssertTrue(summary.turnEnded)
    }

    func testTheTailWinsForTheLatestStateAndItsPartialFirstLineIsDropped() throws {
        let data = try fixture(1)
        let cut = data.count / 2
        let summary = TranscriptSummary.read(head: data.prefix(cut), tail: data.suffix(from: cut))
        XCTAssertEqual(summary.displayTitle, "Cart total off by a cent")
        XCTAssertEqual(summary.lastActivity, TranscriptLines.date(.string("2026-11-30T09:00:15.000Z")))
        XCTAssertEqual(summary.firstPrompt, "The cart total is off by a cent on some orders. Find out why and fix it.")
    }

    func testAGivenTitleLaterReplacesTheFirstPrompt() {
        var summary = TranscriptSummary()
        summary.take(["type": .string("user"), "message": .object(["content": .string("Hello there")])])
        XCTAssertEqual(summary.displayTitle, "Hello there")
        summary.take(["type": .string("custom-title"), "customTitle": .string("Greeting")])
        XCTAssertEqual(summary.displayTitle, "Greeting")
    }

    // MARK: Transcript

    func testTranscriptBecomesPromptsRepliesAndSteps() throws {
        var transcript = ObservedTranscript()
        transcript.feed(try fixture(1))
        let kinds = transcript.entries.map(\.kind)
        XCTAssertEqual(kinds, [.prompt, .reply, .steps, .reply, .steps])
        guard case .steps(let first) = transcript.entries[2], case .steps(let last) = transcript.entries[4] else { return XCTFail() }
        XCTAssertEqual(first.steps.map(\.title), ["Read · cart.ts", "Grep · toFixed"])
        XCTAssertEqual(first.state, .succeeded)
        XCTAssertTrue(first.steps.allSatisfy(\.finished))
        XCTAssertEqual(last.state, .running, "the edit has no result yet")
    }

    func testFailedStepsAndSubagentLinesAndCommandEchoes() throws {
        var transcript = ObservedTranscript()
        transcript.feed(try fixture(2))
        XCTAssertEqual(transcript.entries.map(\.kind), [.prompt, .steps, .reply])
        guard case .steps(let group) = transcript.entries[1] else { return XCTFail() }
        XCTAssertEqual(group.state, .failed)
        XCTAssertEqual(group.steps.first?.output, "1 failing: receipt.pdf has no total")
        XCTAssertFalse(transcript.entries.contains { $0.plainText.contains("subagent") })
    }

    func testPiecesThatSplitALineAddUpToTheWhole() throws {
        let data = try fixture(1)
        var whole = ObservedTranscript()
        whole.feed(data)
        var pieces = ObservedTranscript()
        var index = 0
        while index < data.count {
            let end = min(index + 97, data.count)
            pieces.feed(data.subdata(in: index..<end))
            index = end
        }
        XCTAssertEqual(pieces.entries, whole.entries)
    }

    func testAReadFromTheMiddleDropsItsPartialFirstLine() throws {
        let data = try fixture(3)
        var transcript = ObservedTranscript()
        transcript.feed(data.suffix(from: 10), fromMiddle: true)
        XCTAssertEqual(transcript.entries.map(\.kind), [.reply])
    }

    // MARK: Rows

    private func observed(_ id: String, origin: ObservedSession.Origin, minutesAgo: Double, worktree: String? = nil,
                          branch: String? = "main", working: Bool = false) -> ObservedSession {
        ObservedSession(id: id, repo: "/w/demo", folder: "/w/demo", transcript: "/t/\(id).jsonl", origin: origin, title: "Session \(id)",
                        branch: branch, worktree: worktree, lastActivity: now.addingTimeInterval(-minutesAgo * 60), started: nil,
                        working: working, running: true, prompts: 2)
    }

    func testGroupsAreAppThenTerminalNewestFirst() {
        let groups = ObservedSessions.groups([observed("a", origin: .terminal, minutesAgo: 1), observed("b", origin: .app, minutesAgo: 9),
                                              observed("c", origin: .app, minutesAgo: 2)])
        XCTAssertEqual(groups.map(\.origin), [.app, .terminal])
        XCTAssertEqual(groups[0].sessions.map(\.id), ["c", "b"])
    }

    func testPlaceNamesTheWorktreeOnlyWhenTheBranchDoesNot() {
        XCTAssertEqual(ObservedSessions.place(observed("a", origin: .app, minutesAgo: 1, worktree: "pdf", branch: "claude/pdf")), "claude/pdf")
        XCTAssertEqual(ObservedSessions.place(observed("a", origin: .app, minutesAgo: 1, worktree: "pdf", branch: "fix/x")), "fix/x in worktree pdf")
        XCTAssertEqual(ObservedSessions.place(observed("a", origin: .app, minutesAgo: 1, worktree: "pdf", branch: nil)), "worktree pdf")
        XCTAssertEqual(ObservedSessions.place(observed("a", origin: .app, minutesAgo: 1)), "main")
    }

    func testRowsComeFromTheSummaryAndTheFileTimes() throws {
        let summary = TranscriptSummary.read(head: try fixture(1), tail: nil)
        let file = TranscriptFile(path: "/t/x.jsonl", size: 1, modified: now.addingTimeInterval(-5))
        let process = ClaudeProcess(pid: 1, parent: 1, cwd: "/Users/dev/demo", executable: "/x/claude", arguments: [])
        let session = ObservedSessions.session(file: file, process: process, summary: summary, repo: "/Users/dev/demo", now: now)
        XCTAssertEqual(session.origin, .app)
        XCTAssertTrue(session.working)
        XCTAssertTrue(session.running)
        XCTAssertEqual(session.id, "7c1e2a40-0000-4000-8000-000000000001")
        XCTAssertEqual(ObservedSessions.label(session, now: now), "Observed session: Cart total off by a cent, Working, main, now")
    }

    func testPopoverSaysItIsOnlyWatched() {
        let tip = TipText.observedSession(observed("a", origin: .app, minutesAgo: 30, worktree: "pdf", branch: "claude/pdf"), now: now)
        XCTAssertEqual(tip.title, "Session a")
        XCTAssertEqual(tip.lines, ["Open in the Claude app", "In worktree pdf, on claude/pdf", "2 messages sent", "Last active 30m ago"])
        XCTAssertTrue(tip.note?.contains("never writes") == true)
    }

    // MARK: The tree

    func testProjectsWithOnlyObservedSessionsAreListed() {
        let projects = SessionTree.projects([], repos: [(id: "/w/demo", name: "demo"), (id: "/w/api", name: "api")], selected: nil, current: nil,
                                            observed: [observed("a", origin: .app, minutesAgo: 1)])
        XCTAssertEqual(projects.map(\.name), ["demo"])
        XCTAssertEqual(projects.first?.observed.map(\.id), ["a"])
    }

    func testSearchFiltersObservedSessionsToo() {
        let projects = SessionTree.projects([], repos: [(id: "/w/demo", name: "demo")], selected: nil, current: nil, filter: "zzz",
                                            observed: [observed("a", origin: .app, minutesAgo: 1)])
        XCTAssertTrue(projects.isEmpty)
    }
}
