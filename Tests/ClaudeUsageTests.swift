import XCTest

/// Context, cost and plan usage as the status bar shows them, read from what the CLI really sent (usage-turn.jsonl:
/// a recorded Haiku turn, its rate-limit line, result and `get_context_usage` reply; CLI 2.1.330).
final class ClaudeUsageTests: XCTestCase {
    private static let fixture = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("scripts/fixtures/stream/usage-turn.jsonl")

    private func events() throws -> [StreamEvent] {
        var parser = StreamParser()
        return try String(contentsOf: Self.fixture, encoding: .utf8).split(separator: "\n").flatMap { parser.parse(String($0)) }
    }

    func testRecordedTurnGivesModelContextUsageAndCost() throws {
        let events = try events()
        guard case .initialized(let info)? = events.first else { return XCTFail("no init") }
        let limit = events.compactMap { if case .rateLimit(let limit) = $0 { return limit } else { return nil } }.last
        let result = events.compactMap { if case .turnDone(let result) = $0 { return result } else { return nil } }.last
        let reply = events.compactMap { if case .controlResponse(let reply) = $0 { return reply } else { return nil } }.last
        let usage = ContextUsage(reply?.payload)
        XCTAssertEqual(usage, ContextUsage(totalTokens: 27379, maxTokens: 1_000_000, percentage: 3, model: "claude-haiku-5-5", autoCompactThreshold: 967000))

        var status = ClaudeStatus(model: info.model, contextTokens: result?.contextTokens, contextWindow: result?.contextWindow,
                                  costUSD: result?.totalCostUSD, fiveHour: limit?.fiveHour, sevenDay: limit?.sevenDay)
        XCTAssertEqual(status.modelName, "Haiku 5.5")
        XCTAssertEqual(status.contextTokens, 27379, "input + cache creation + cache read of the last call")
        XCTAssertEqual(status.contextText, "3 %")
        XCTAssertEqual(status.usage, 0.45, "the fuller of five-hour (45 %) and seven-day (9 %)")
        XCTAssertEqual(status.usageText, "Usage 45 %")
        XCTAssertFalse(status.contextNeedsYou)
        XCTAssertFalse(status.usageNeedsYou)
        XCTAssertEqual(status.contextHelp, "27,379 of 1,000,000 tokens · under $0.01 this session (estimate) · claude-haiku-5-5")

        // The CLI's own percentage wins over the arithmetic.
        status.contextPercent = usage?.percentage
        status.contextTokens = usage?.totalTokens
        XCTAssertEqual(status.context, 0.03)
    }

    func testSummaryLinesAreKnownEvents() throws {
        let tasks = try events().compactMap { if case .task(let task) = $0 { return task } else { return nil } }
        XCTAssertEqual(tasks.map(\.kind), ["task_summary", "task_summary", "post_turn_summary"])
        XCTAssertEqual(tasks[0].summary, "Replying to the user")
        XCTAssertNil(tasks[1].summary, "a null detail clears the phrase")
        XCTAssertEqual(tasks[2].status, "done")
        XCTAssertEqual(tasks[2].summary, "Replied OK")
    }

    func testThresholds() {
        let window = { (u: Double) in RateLimit.Window(utilization: u) }
        XCTAssertFalse(ClaudeStatus(contextPercent: 79).contextNeedsYou)
        XCTAssertTrue(ClaudeStatus(contextPercent: 80).contextNeedsYou)
        XCTAssertTrue(ClaudeStatus(contextTokens: 900_000, contextWindow: 1_000_000).contextNeedsYou)
        XCTAssertFalse(ClaudeStatus(fiveHour: window(0.79), sevenDay: window(0.2)).usageNeedsYou)
        XCTAssertTrue(ClaudeStatus(fiveHour: window(0.2), sevenDay: window(0.8)).usageNeedsYou)
        XCTAssertNil(ClaudeStatus().context, "quiet until the CLI says")
        XCTAssertNil(ClaudeStatus().usage)
        XCTAssertFalse(ClaudeStatus().contextNeedsYou)
    }

    func testUsageHelpSaysWhenEachWindowResets() {
        let now = Date(timeIntervalSince1970: 1_000_000)
        let status = ClaudeStatus(fiveHour: RateLimit.Window(utilization: 0.45, resetsAt: 1_000_000 + 2 * 3600 + 600),
                                  sevenDay: RateLimit.Window(utilization: 0.09, resetsAt: 1_000_000 + 4 * 86400))
        XCTAssertEqual(status.usageHelp(now: now), "Five-hour window 45 %, resets in 2 h 10 min · Seven-day window 9 %, resets in 4 days")
        XCTAssertEqual(ClaudeStatus.resets(1_000_000 + 30, now: now), ", resets in 1 min")
        XCTAssertEqual(ClaudeStatus.resets(999_000, now: now), "", "a past reset says nothing")
        XCTAssertEqual(ClaudeStatus().usageHelp(now: now), "Plan usage")
    }

    func testContextUsageNeedsTotals() {
        XCTAssertNil(ContextUsage(.object(["percentage": .int(3)])))
        XCTAssertNil(ContextUsage(nil))
        XCTAssertEqual(ContextUsage(.object(["totalTokens": .int(500), "maxTokens": .int(1000)]))?.percentage, 50, "worked out when missing")
    }
}
