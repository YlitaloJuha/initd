import XCTest

/// What a session has cost, summed from the CLI's running totals, and the working line's words.
final class SessionCostTests: XCTestCase {
    // MARK: Per turn, per process

    func testEachTurnIsItsShareOfTheProcesssRunningTotal() {
        var process = ProcessCost()
        XCTAssertEqual(process.turn(reported: 0.03), 0.03)
        XCTAssertEqual(process.turn(reported: 0.05)!, 0.02, accuracy: 1e-9)
        XCTAssertNil(process.turn(reported: nil), "no cost reported, no share")
        XCTAssertEqual(process.turn(reported: 0.06)!, 0.01, accuracy: 1e-9, "a turn without a total does not reset the count")
    }

    func testARelaunchedProcessCountsFromZero() {
        var process = ProcessCost()
        _ = process.turn(reported: 0.40)
        process.processEnded()
        // The new process's first total is all this turn's, even when it is larger than the old one's.
        XCTAssertEqual(process.turn(reported: 0.50), 0.50)
    }

    func testTheSessionSumsTheShares() {
        var sum: Double?
        sum = SessionCost.adding(0.03, to: sum)
        sum = SessionCost.adding(nil, to: sum)
        sum = SessionCost.adding(0, to: sum)
        sum = SessionCost.adding(0.04, to: sum)
        XCTAssertEqual(sum!, 0.07, accuracy: 1e-9)
        XCTAssertNil(SessionCost.adding(nil, to: nil))
    }

    func testOlderSessionsAddUpTheirFooters() {
        let date = Date(timeIntervalSince1970: 1_800_000_000)
        let entries: [TranscriptEntry] = [
            .prompt(text: "One", date: date), .turnEnd(TurnFooter(ended: date, costUSD: 0.02)),
            .prompt(text: "Two", date: date), .turnEnd(TurnFooter(ended: date)),
            .prompt(text: "Three", date: date), .turnEnd(TurnFooter(ended: date, costUSD: 0.05)),
        ]
        XCTAssertEqual(SessionCost.fromFooters(entries), 0.07, accuracy: 1e-9)
        XCTAssertEqual(SessionCost.fromFooters([.prompt(text: "Old", date: date)]), 0)
    }

    func testTheLabel() {
        XCTAssertNil(SessionCost.label(nil))
        XCTAssertNil(SessionCost.label(0), "nothing to show for nothing spent")
        XCTAssertEqual(SessionCost.label(0.004), "<$0.01")
        XCTAssertEqual(SessionCost.label(0.07), "$0.07")
        XCTAssertEqual(SessionCost.label(12.4), "$12.40")
        XCTAssertEqual(SessionCost.label(140.2), "$140")
    }

    // MARK: Kept with the session

    func testARecordSavedBeforeCostsReadsWithNoCostAndSavesWithout() throws {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let old = """
        {"id":"a1","repo":"/Users/dev/demo","workingCopy":"/Users/dev/demo","title":"Fix it","created":"2026-11-01T10:00:00Z",
         "lastUsed":"2026-11-01T10:00:00Z","agent":"claude","archived":false,"turns":2}
        """
        let record = try decoder.decode(SessionRecord.self, from: Data(old.utf8))
        XCTAssertNil(record.costUSD)
        XCTAssertFalse(String(decoding: try SessionStore.encoder.encode(record), as: UTF8.self).contains("costUSD"))
    }

    func testTheStoreWorksOutMissingCostsFromSavedTranscripts() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("initd-cost-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = SessionStore(folder: folder)
        let date = Date(timeIntervalSince1970: 1_800_000_000)
        var old = SessionRecord(repo: "/Users/dev/demo", title: "Old")
        old.turns = 1
        var known = SessionRecord(repo: "/Users/dev/demo", title: "Known", costUSD: 0.5)
        known.turns = 1
        let entries: [TranscriptEntry] = [.prompt(text: "Old", date: date), .turnEnd(TurnFooter(ended: date, costUSD: 0.12))]
        store.save(old, transcript: Transcript.encode(entries))
        store.save(known, transcript: Transcript.encode(entries))
        XCTAssertEqual(store.costsFromFooters(of: store.list()), [old.id: 0.12], "only records with no cost are read")
    }

    // MARK: The working line

    func testTheWorkingLine() {
        XCTAssertEqual(WorkingLine.text(elapsed: 24.7, doing: "Running make test"), "Working for 24 s · Running make test")
        XCTAssertEqual(WorkingLine.text(elapsed: 0.3, doing: nil), "Working for 0 s")
        XCTAssertEqual(WorkingLine.text(elapsed: 125, doing: WorkingLine.thinking), "Working for 2 min 5 s · Thinking")
    }

    func testWhileAnAnswerWaitsTheLineSaysOnlyThat() {
        let waiting = WorkingLine.shown(elapsed: 3, doing: WorkingLine.waiting, action: .thinking, waiting: true)
        XCTAssertEqual(waiting.text, "Waiting for you", "no clock and no “Working for” while the turn waits")
        XCTAssertEqual(waiting.action, .waiting, "Glim in its waiting pose")
        let working = WorkingLine.shown(elapsed: 3, doing: "Running make test", action: .running, waiting: false)
        XCTAssertEqual(working.text, "Working for 3 s · Running make test")
        XCTAssertEqual(working.action, .running)
    }

    func testTheStatusBarSaysWaitingOnlyWhileTheConversationIsOutOfView() {
        XCTAssertFalse(WorkingLine.statusSaysWaiting(conversationInView: true), "the working line says it there")
        XCTAssertTrue(WorkingLine.statusSaysWaiting(conversationInView: false))
    }

    func testWhatAToolCallIsDoing() {
        let root = "/Users/dev/demo"
        func doing(_ name: String, _ input: [String: JSONValue]) -> String {
            WorkingLine.doing(ToolCall(id: "t", name: name, input: input), root: root)
        }
        XCTAssertEqual(doing("Bash", ["command": .string("make test")]), "Running make test")
        XCTAssertEqual(doing("Read", ["file_path": .string("/Users/dev/demo/src/cart.ts")]), "Reading src/cart.ts")
        XCTAssertEqual(doing("Edit", ["file_path": .string("/Users/dev/demo/src/cart.ts")]), "Editing src/cart.ts")
        XCTAssertEqual(doing("Write", ["file_path": .string("/tmp/out.txt")]), "Writing /tmp/out.txt")
        XCTAssertEqual(doing("Grep", ["pattern": .string("TODO")]), "Searching for TODO")
        XCTAssertEqual(doing("WebFetch", ["url": .string("https://example.com/docs")]), "Fetching example.com/docs")
        XCTAssertEqual(doing("Task", ["description": .string("Explore the auth code")]), "Running a subagent: Explore the auth code")
        XCTAssertEqual(doing("mcp__linear__create_issue", [:]), "Using create_issue (linear)")
        XCTAssertEqual(doing("Bash", ["command": .string("npm run test -- --runInBand --reporter=verbose --testPathPattern=src")]),
                       "Running npm run test -- --runInBand --reporter=verbose…")
    }
}
