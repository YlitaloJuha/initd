import XCTest

/// Sessions as tabs above the conversation: which sessions are tabs, in what order, which tab comes forward when one
/// closes, and what a tab says (its mark, tooltip and name).
final class SessionTabsTests: XCTestCase {
    private let start = Date(timeIntervalSince1970: 1_800_000_000)
    private let utc: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        return calendar
    }()

    /// A session started `started` minutes after `start` and last used `used` minutes after it.
    private func record(_ id: String, repo: String = "/r/demo", started: Double, used: Double? = nil, parent: String? = nil,
                        archived: Bool = false, readOnly: String? = nil) -> SessionRecord {
        SessionRecord(id: id, repo: repo, parentID: parent, title: id, created: start.addingTimeInterval(started * 60),
                      lastUsed: start.addingTimeInterval((used ?? started) * 60), readOnlyRef: readOnly, archived: archived, turns: 1)
    }

    private func ids(_ records: [SessionRecord], current: String? = nil) -> [String] {
        SessionTabs.open(records, repo: "/r/demo", current: current).map(\.id)
    }

    // MARK: Which sessions, in what order

    func testTabsAreInTheOrderTheyStartedWithSplitOffsBesideTheirParent() {
        let records = [
            record("second", started: 5, used: 50),
            record("first", started: 1, used: 2),
            record("child-of-first", started: 9, parent: "first"),
            record("earlier-child", started: 3, parent: "first"),
            record("grandchild", started: 10, parent: "child-of-first"),
            record("put-aside", started: 0, archived: true),
            record("elsewhere", repo: "/r/other", started: 0),
        ]
        XCTAssertEqual(ids(records), ["first", "earlier-child", "child-of-first", "grandchild", "second"])
    }

    func testSendingAMessageNeverMovesATab() {
        var records = [record("a", started: 1), record("b", started: 2), record("c", started: 3)]
        let before = ids(records)
        records[0].noteSent("One more thing", at: start.addingTimeInterval(3600))
        XCTAssertEqual(ids(records), before)
        XCTAssertEqual(before, ["a", "b", "c"])
    }

    func testANewSessionOpensAtTheEnd() {
        let records = [record("a", started: 1), record("b", started: 2), SessionRecord(id: "new", repo: "/r/demo", created: start.addingTimeInterval(3600))]
        XCTAssertEqual(ids(records, current: "new"), ["a", "b", "new"])
    }

    func testADraftIsATabOnlyWhileInFront() {
        let draft = SessionRecord(id: "draft", repo: "/r/demo", created: start.addingTimeInterval(3600))
        let records = [record("used", started: 1), draft]
        XCTAssertEqual(ids(records), ["used"])
        XCTAssertEqual(ids(records, current: "draft"), ["used", "draft"])
    }

    func testASessionOnItsOwnBranchIsATabFromTheStart() {
        let branch = SessionRecord(id: "branch", repo: "/r/demo", workingCopy: "/r/demo/.claude/worktrees/fix", branch: "fix", created: start)
        XCTAssertTrue(branch.title.isEmpty)
        XCTAssertEqual(ids([branch]), ["branch"], "its worktree is kept from the start, so its tab is too")
    }

    func testPutAsideSessionsAreNotTabsButInTheMenuMostRecentFirst() {
        let records = [
            record("open", started: 1),
            record("old-aside", started: 2, used: 3, archived: true),
            record("new-aside", started: 0, used: 30, archived: true),
            record("their-aside", repo: "/r/other", started: 0, archived: true),
        ]
        XCTAssertEqual(ids(records), ["open"])
        XCTAssertEqual(SessionTabs.putAside(records, repo: "/r/demo").map(\.id), ["new-aside", "old-aside"])
    }

    func testASplitOffWhoseParentIsPutAsideTakesItsOwnPlace() {
        let records = [
            record("parent", started: 1, archived: true),
            record("other", started: 2),
            record("child", started: 3, parent: "parent"),
            record("orphan", started: 0, parent: "gone"),
        ]
        XCTAssertEqual(ids(records), ["orphan", "other", "child"])
    }

    // MARK: Closing a tab

    func testClosingATabBringsTheOneToItsRightElseItsLeft() {
        let tabs = ["a", "b", "c"]
        XCTAssertEqual(SessionTabs.neighbour(of: "a", in: tabs), "b")
        XCTAssertEqual(SessionTabs.neighbour(of: "b", in: tabs), "c")
        XCTAssertEqual(SessionTabs.neighbour(of: "c", in: tabs), "b", "the last tab hands over to the one on its left")
        XCTAssertNil(SessionTabs.neighbour(of: "a", in: ["a"]), "the only tab: the repo opens a new session")
        XCTAssertNil(SessionTabs.neighbour(of: "x", in: tabs))
    }

    // MARK: What a tab says

    func testATabsMarkFollowsItsState() {
        XCTAssertEqual(SessionTabs.mark(.idle), .quiet)
        XCTAssertEqual(SessionTabs.mark(.stopped), .quiet, "a turn you stopped yourself is quiet")
        XCTAssertEqual(SessionTabs.mark(.working("Running make test")), .working)
        XCTAssertEqual(SessionTabs.mark(.waiting(.permission, "Wants to run npm test")), .needsYou)
        XCTAssertEqual(SessionTabs.mark(.failed("rate limited")), .failed)
        XCTAssertEqual(SessionTabs.mark(.ready("Done")), .ready)
    }

    func testTabsCarryTheirStatesAndKinds() {
        let own = SessionRecord(id: "own", repo: "/r/demo", workingCopy: "/r/demo/.claude/worktrees/fix", branch: "fix", title: "Fix it",
                                created: start, turns: 1)
        let records = [record("plain", started: 1), record("theirs", started: 2, readOnly: "aiko/retry"), own]
        let tabs = SessionTabs.tabs(records, repo: "/r/demo", current: nil,
                                    states: ["plain": .waiting(.question, "Asks: Which database?"), "own": .working(nil)], now: start, calendar: utc)
        XCTAssertEqual(tabs.map(\.id), ["own", "plain", "theirs"])
        XCTAssertEqual(tabs.map(\.mark), [.working, .needsYou, .quiet])
        XCTAssertEqual(tabs.map(\.kind), [.ownBranch, .plain, .readOnly])
        XCTAssertEqual(tabs[1].label, "Session: plain, Asks: Which database?")
        XCTAssertEqual(tabs[2].label, "Session: theirs")
    }

    func testTheTooltipSaysWhereASessionWorksAndWhatItDoes() {
        var own = SessionRecord(id: "own", repo: "/r/demo", workingCopy: "/r/demo/.claude/worktrees/fix-cart", branch: "fix-cart",
                                title: "Fix the cart rounding", created: start, turns: 3, costUSD: 0.42)
        own.lastUsed = start
        XCTAssertEqual(SessionTabs.tooltip(own, state: .waiting(.permission, "Wants to run npm test"), now: start, calendar: utc),
                       "Fix the cart rounding\nOn its own branch fix-cart, in a worktree\nWants to run npm test\ntoday · 3 messages · $0.42")

        var theirs = record("Why is the login test flaky?", started: 0, readOnly: "aiko/login-retry")
        theirs.author = "aiko"
        XCTAssertEqual(SessionTabs.tooltip(theirs, state: .idle, now: start, calendar: utc),
                       "Why is the login test flaky?\nRead-only: aiko's branch aiko/login-retry\ntoday · 1 message")

        let child = record("Add a test", started: 0, parent: "cart")
        XCTAssertEqual(SessionTabs.tooltip(child, state: .idle, parent: "Fix the cart rounding", now: start, calendar: utc),
                       "Add a test\nSplit off from “Fix the cart rounding”\ntoday · 1 message")

        let draft = SessionRecord(repo: "/r/demo", created: start)
        XCTAssertEqual(SessionTabs.tooltip(draft, state: .idle, now: start, calendar: utc), "New session")

        let fresh = SessionRecord(repo: "/r/demo", workingCopy: "/r/demo/.claude/worktrees/tabs", branch: "tabs", created: start)
        XCTAssertEqual(SessionTabs.tooltip(fresh, state: .idle, now: start, calendar: utc), "tabs\nOn its own branch tabs, in a worktree",
                       "nothing sent yet: no line for messages")
    }

    func testASplitOffTabNamesItsParentInTheTooltip() {
        let records = [record("parent", started: 1), record("child", started: 2, parent: "parent")]
        let tabs = SessionTabs.tabs(records, repo: "/r/demo", current: nil, states: [:], now: start, calendar: utc)
        XCTAssertTrue(tabs[1].tooltip.contains("Split off from “parent”"))
        XCTAssertFalse(tabs[0].tooltip.contains("Split off"))
    }

    // MARK: Which tabs fit

    func testTabsThatFitKeepTheirNaturalWidths() {
        let fit = SessionTabs.fit(natural: [150, 180.6, 90], room: 600, minimum: 120, selected: 1)
        XCTAssertEqual(fit.shown, [0, 1, 2])
        XCTAssertEqual(fit.widths, [150, 180, 90], "whole points")
    }

    func testTabsShrinkTogetherWidestFirstBeforeAnyMovesToTheMenu() {
        let fit = SessionTabs.fit(natural: [200, 200, 100], room: 400, minimum: 120, selected: 0)
        XCTAssertEqual(fit.shown, [0, 1, 2])
        XCTAssertEqual(fit.widths, [150, 150, 100], "the wide ones are cut to one width; the narrow one keeps its own")
        XCTAssertLessThanOrEqual(fit.widths.reduce(0, +), 400)
    }

    func testTabsThatDoNotFitAtTheirMinimumMoveToTheMenuFromTheEnd() {
        let fit = SessionTabs.fit(natural: Array(repeating: 200, count: 6), room: 500, minimum: 120, selected: 1)
        XCTAssertEqual(fit.shown, [0, 1, 2, 3], "four fit at 120; the last two go into the menu")
        XCTAssertEqual(fit.widths, [125, 125, 125, 125], "never a tab clipped part way")
    }

    func testTheSelectedTabAlwaysShowsInTheLastPlace() {
        let fit = SessionTabs.fit(natural: Array(repeating: 200, count: 6), room: 500, minimum: 120, selected: 5)
        XCTAssertEqual(fit.shown, [0, 1, 2, 5], "in the place of the last tab that would have shown")
        let narrow = SessionTabs.fit(natural: [200, 200, 200], room: 60, minimum: 120, selected: 2)
        XCTAssertEqual(narrow.shown, [2], "with no room for one, the selected one still shows")
    }

    func testNoTabsFitNothing() {
        XCTAssertEqual(SessionTabs.fit(natural: [], room: 300, minimum: 120, selected: nil), SessionTabs.Fit(shown: [], widths: []))
    }
}
