import XCTest

/// Catch-up as triage: the fixed order of what needs you, the headline, the cap, and what goes to Moving, Done and Quiet.
final class TriageTests: XCTestCase {
    private let now = ISO8601DateFormatter().date(from: "2026-11-24T12:00:00Z")!

    private func pr(_ number: Int, author: String, decision: PullRequest.ReviewDecision? = .reviewRequired, checks: PullRequest.Checks = .passed,
                    checkList: [PullRequest.Check] = [], mergeable: PullRequest.Mergeable = .mergeable, requested: [PullRequest.Reviewer] = [],
                    reviews: [PullRequest.Review] = [], hoursAgo: Double = 24) -> PullRequest {
        PullRequest(
            number: number, title: "Title \(number)", url: URL(string: "https://github.com/example/demo/pull/\(number)")!, repo: "example/demo",
            author: author, body: "", isDraft: false, createdAt: now.addingTimeInterval(-hoursAgo * 3600), updatedAt: now.addingTimeInterval(-hoursAgo * 3600),
            baseRef: "main", additions: 10, deletions: 2, changedFiles: 1, files: [.init(path: "src/a.ts", change: .modified)],
            reviewDecision: decision, mergeable: mergeable, checks: checks, checkList: checkList, checkCount: checkList.count,
            requested: requested, reviews: reviews, requestEvents: []
        )
    }

    private func rows(_ requests: [PullRequest]) -> [PRDesk.Row] {
        PRDesk.groups(requests, viewer: "tess", now: now).flatMap(\.rows)
    }

    private func conversation(_ id: String, _ state: NeedsYou.State, minutesAgo: Double) -> Triage.Conversation {
        Triage.Conversation(id: id + "@", title: id, state: state, since: now.addingTimeInterval(-minutesAgo * 60))
    }

    func testKindsComeInTheFixedOrderAndOldestFirstWithinAKind() {
        var input = Triage.Input(viewer: "tess", now: now)
        input.conversations = [
            conversation("late", .waiting(.permission, "Wants to run make"), minutesAgo: 1),
            conversation("early", .waiting(.question, "Asks: Which?"), minutesAgo: 30),
            conversation("broken", .failed("rate limited"), minutesAgo: 5),
        ]
        input.pullRequests = rows([
            pr(1, author: "tess", decision: .approved, checks: .passed),                                       // ready
            pr(2, author: "tess", checks: .failed, checkList: [.init(name: "lint", state: .failed), .init(name: "test", state: .failed)]),
            pr(3, author: "aiko", requested: [.init(name: "tess")]),                                         // review
        ])
        input.repos = [Triage.Repo(id: "demo", name: "demo", branch: "feature", base: "origin/main", newOnBase: 2, subjects: ["Fix cart"], behind: 2)]
        input.alarms = [Triage.Alarm(repoID: "plc", repoName: "plc-line", place: "tools/upload.py:3")]

        let screen = Triage.screen(input)
        XCTAssertEqual(screen.needsYou.map(\.kind), [.claudeWaiting, .claudeWaiting, .claudeFailed, .reviewRequested, .pullRequestBlocked, .secret, .behindBase, .pullRequestReady])
        XCTAssertEqual(screen.needsYou.prefix(2).map(\.id), ["c:early@", "c:late@"])
        XCTAssertEqual(screen.headline, "8 things need you.")
    }

    func testEachRowHasOneActionAndAReason() {
        var input = Triage.Input(viewer: "tess", now: now)
        input.conversations = [conversation("demo", .waiting(.question, "Asks: Database"), minutesAgo: 1)]
        input.pullRequests = rows([pr(2, author: "tess", checks: .failed, checkList: [.init(name: "lint", state: .failed), .init(name: "test", state: .failed), .init(name: "e2e", state: .failed)])])
        let screen = Triage.screen(input)
        XCTAssertEqual(screen.needsYou[0].title, "demo: Claude is waiting for you")
        XCTAssertEqual(screen.needsYou[0].why, "Asks: Database")
        XCTAssertEqual(screen.needsYou[0].action, .answer(conversation: "demo@"))
        XCTAssertEqual(screen.needsYou[0].action?.label, "Answer")
        XCTAssertEqual(screen.needsYou[1].title, "#2 Title 2: checks failed")
        XCTAssertEqual(screen.needsYou[1].why, "lint, test and 1 more")
        XCTAssertEqual(screen.needsYou[1].action?.label, "Open")
    }

    func testHeadlineCountsOnlyWhatNeedsYou() {
        var input = Triage.Input(viewer: "tess", now: now)
        input.conversations = [
            conversation("a", .working("Read · a.ts"), minutesAgo: 1),
            conversation("b", .ready("Done."), minutesAgo: 1),
            conversation("c", .stopped, minutesAgo: 1),
        ]
        input.repos = [Triage.Repo(id: "x", name: "x", branch: "main", base: "origin/main", newOnBase: 3, subjects: ["One", "Two", "Three"])]
        let screen = Triage.screen(input)
        XCTAssertEqual(screen.headline, "All quiet. Nothing needs you.")
        XCTAssertEqual(screen.moving.map(\.title), ["a: Claude is working", "3 new on origin/main in x"])
        XCTAssertEqual(screen.moving[1].why, "One · Two")
        XCTAssertEqual(screen.done.map(\.title), ["b: Claude finished"])
        XCTAssertEqual(Triage.headline(1), "One thing needs you.")
    }

    func testNineAreShownThenMore() {
        var input = Triage.Input(viewer: "tess", now: now)
        input.conversations = (0..<12).map { conversation("r\($0)", .waiting(.plan, "Plan ready"), minutesAgo: Double(60 - $0)) }
        let screen = Triage.screen(input)
        XCTAssertEqual(screen.shown.count, 9)
        XCTAssertEqual(screen.more, 3)
        XCTAssertEqual(screen.headline, "12 things need you.")
    }

    func testQuietReposCollapseAndEmptyOnesAreNamed() {
        var input = Triage.Input(viewer: "tess", now: now)
        input.repos = [
            Triage.Repo(id: "b", name: "beta", branch: "main", base: "origin/main"),
            Triage.Repo(id: "a", name: "Alpha", branch: "main", base: "origin/main"),
            Triage.Repo(id: "n", name: "new", hasCommits: false),
            Triage.Repo(id: "w", name: "work", branch: "main", base: "origin/main"),
        ]
        input.conversations = [conversation("work", .working(nil), minutesAgo: 1)]
        let screen = Triage.screen(input)
        XCTAssertEqual(screen.quiet, ["Alpha", "beta"])
        XCTAssertEqual(screen.quietLine, "2 repos up to date")
        XCTAssertEqual(screen.empty, ["new"])
    }

    func testOnTheBaseBranchIsNeverARebase() {
        var input = Triage.Input(viewer: "tess", now: now)
        input.repos = [Triage.Repo(id: "d", name: "demo", branch: "main", base: "origin/main", behind: 4)]
        XCTAssertTrue(Triage.screen(input).needsYou.isEmpty)
        input.repos = [Triage.Repo(id: "d", name: "demo", branch: "fix/cart", base: "origin/main", newOnBase: 1, subjects: ["Bump"], behind: 4, uncommitted: 2)]
        let item = Triage.screen(input).needsYou[0]
        XCTAssertEqual(item.title, "fix/cart in demo is 4 behind origin/main")
        XCTAssertEqual(item.why, "1 new on origin/main: Bump · 2 uncommitted")
        XCTAssertEqual(item.action, .rebase(repo: "d"))
    }

    func testOthersPullRequestsThatDoNotWaitOnYouAreLeftOut() {
        var input = Triage.Input(viewer: "tess", now: now)
        input.pullRequests = rows([pr(5, author: "aiko"), pr(6, author: "tess", requested: [.init(name: "aiko")])])
        let screen = Triage.screen(input)
        XCTAssertTrue(screen.needsYou.isEmpty)
        XCTAssertEqual(screen.moving.map(\.title), ["#6 Title 6"])
    }

    func testFixtureDeskGivesTheSameOrderEveryTime() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        let page = try PRPage.decode(Data(contentsOf: root.appendingPathComponent("scripts/fixture-prs.json"))).get()
        var input = Triage.Input(viewer: page.viewer, now: page.now ?? now)
        input.pullRequests = PRDesk.groups(page.requests, viewer: page.viewer, now: input.now).flatMap(\.rows)
        let first = Triage.screen(input)
        input.pullRequests.reverse()
        XCTAssertEqual(Triage.screen(input), first)
        XCTAssertFalse(first.needsYou.isEmpty)
    }
}
