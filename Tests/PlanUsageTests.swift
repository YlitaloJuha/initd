import XCTest

final class PlanUsageTests: XCTestCase {
    private func limit(_ five: Double?, _ week: Double?, resets: Int? = 2_000_000_000) -> RateLimit {
        RateLimit(fiveHour: five.map { .init(utilization: $0, resetsAt: resets) }, sevenDay: week.map { .init(utilization: $0, resetsAt: resets) })
    }

    func testTheNewestReportFromAnySessionWins() {
        var usage = PlanUsage()
        usage.record(limit(0.45, 0.2), at: Date(timeIntervalSince1970: 100))
        usage.record(limit(0.30, 0.1), at: Date(timeIntervalSince1970: 50))
        XCTAssertEqual(usage.fiveHour?.utilization, 0.45, "an older report doesn't replace a newer one")
        usage.record(limit(0.5, nil), at: Date(timeIntervalSince1970: 200))
        XCTAssertEqual(usage.fiveHour?.utilization, 0.5)
        XCTAssertEqual(usage.sevenDay?.utilization, 0.2, "a report without the week keeps the week known")
    }

    func testAWindowPastItsResetIsNoLongerKnown() {
        var usage = PlanUsage()
        usage.record(limit(0.45, 0.2, resets: 1_000), at: Date(timeIntervalSince1970: 500))
        XCTAssertFalse(usage.current(at: Date(timeIntervalSince1970: 900)).isEmpty)
        XCTAssertTrue(usage.current(at: Date(timeIntervalSince1970: 1_000)).isEmpty)
    }

    func testWords() {
        XCTAssertEqual(PlanUsage().text, "Usage")
        var usage = PlanUsage()
        usage.record(limit(0.452, 0.2), at: Date(timeIntervalSince1970: 1))
        XCTAssertEqual(usage.text, "5 h 45 % · week 20 %")
    }

    func testSurvivesSaving() {
        var usage = PlanUsage()
        usage.record(limit(0.45, 0.2), at: Date(timeIntervalSince1970: 1))
        XCTAssertEqual(PlanUsage.decode(usage.encoded()), usage)
        XCTAssertEqual(PlanUsage.decode(nil), PlanUsage())
    }
}
