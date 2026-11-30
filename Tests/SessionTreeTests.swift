import XCTest

final class SessionTreeTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    private func session(_ title: String, repo: String, hoursAgo: Double, archived: Bool = false, parent: String? = nil,
                         id: String? = nil) -> SessionRecord {
        let used = now.addingTimeInterval(-hoursAgo * 3600)
        var record = SessionRecord(id: id ?? UUID().uuidString.lowercased(), repo: repo, parentID: parent, created: used, archived: archived)
        record.noteSent(title, at: used)
        return record
    }

    private let repos = [(id: "/w/api", name: "api"), (id: "/w/demo", name: "demo"), (id: "/w/web", name: "web")]

    // MARK: Grouping and order

    func testSelectedRepoComesFirstThenTheMostRecentlyUsed() {
        let records = [
            session("Old api work", repo: "/w/api", hoursAgo: 48),
            session("Fresh web work", repo: "/w/web", hoursAgo: 1),
            session("Demo work", repo: "/w/demo", hoursAgo: 30),
        ]
        let projects = SessionTree.projects(records, repos: repos, selected: "/w/demo", current: nil)
        XCTAssertEqual(projects.map(\.name), ["demo", "web", "api"])
    }

    func testReposWithoutSessionsAreLeftOut() {
        let records = [session("Only one", repo: "/w/web", hoursAgo: 1)]
        XCTAssertEqual(SessionTree.projects(records, repos: repos, selected: "/w/api", current: nil).map(\.name), ["web"])
    }

    func testSessionsKeepTheirTabOrderAndPutAsideOnesAreapart() {
        let first = session("First", repo: "/w/demo", hoursAgo: 5, id: "a")
        let split = session("Split off", repo: "/w/demo", hoursAgo: 1, parent: "a", id: "b")
        let second = session("Second", repo: "/w/demo", hoursAgo: 3, id: "c")
        let aside = session("Aside", repo: "/w/demo", hoursAgo: 2, archived: true, id: "d")
        let project = SessionTree.projects([second, aside, split, first], repos: repos, selected: "/w/demo", current: nil)[0]
        XCTAssertEqual(project.sessions.map(\.id), SessionTabs.open([first, split, second], repo: "/w/demo").map(\.id))
        XCTAssertEqual(project.sessions.map(\.id), ["a", "b", "c"])
        XCTAssertEqual(project.putAside.map(\.id), ["d"])
    }

    func testOnlyTheSelectedRepoShowsItsDraft() {
        let draft = SessionRecord(id: "draft", repo: "/w/demo", created: now)
        let projects = SessionTree.projects([draft], repos: repos, selected: "/w/demo", current: "draft")
        XCTAssertEqual(projects.first?.sessions.map(\.id), ["draft"])
        XCTAssertTrue(SessionTree.projects([draft], repos: repos, selected: "/w/web", current: "draft").isEmpty)
    }

    func testFilterKeepsMatchingTitlesInAnyCase() {
        let records = [session("Fix the CART", repo: "/w/demo", hoursAgo: 1), session("Tax rules", repo: "/w/web", hoursAgo: 1)]
        let projects = SessionTree.projects(records, repos: repos, selected: "/w/demo", current: nil, filter: " cart ")
        XCTAssertEqual(projects.map(\.name), ["demo"])
        XCTAssertEqual(projects[0].sessions.map(\.displayTitle), ["Fix the CART"])
    }

    // MARK: Words

    func testAge() {
        func ago(_ seconds: Double) -> String { SessionTree.age(now.addingTimeInterval(-seconds), now: now) }
        XCTAssertEqual(ago(20), "now")
        XCTAssertEqual(ago(12 * 60), "12m ago")
        XCTAssertEqual(ago(3 * 3600 + 59 * 60), "3h ago")
        XCTAssertEqual(ago(26 * 3600), "1d ago")
        XCTAssertEqual(ago(13 * 86400), "13d ago")
        XCTAssertEqual(ago(15 * 86400), "2w ago")
        XCTAssertEqual(ago(100 * 86400), "3mo ago")
        XCTAssertEqual(ago(400 * 86400), "1y ago")
        XCTAssertEqual(SessionTree.age(now.addingTimeInterval(60), now: now), "now", "a clock running ahead is not negative")
    }

    func testCostIsTheChatsLabel() {
        var record = session("Costs", repo: "/w/demo", hoursAgo: 1)
        XCTAssertNil(SessionTree.cost(record))
        record.costUSD = 0.14
        XCTAssertEqual(SessionTree.cost(record), "$0.14")
        record.costUSD = 0.001
        XCTAssertEqual(SessionTree.cost(record), "<$0.01")
    }

    func testLinesAndLabel() {
        var record = session("Fix the cart", repo: "/w/demo", hoursAgo: 2)
        XCTAssertNil(SessionTree.lines(record))
        record.changes = SessionChanges(from: "t1", to: "t2", touched: ["a", "b"], files: [
            TurnFile(path: "a", added: 10, removed: 2, byTool: true),
            TurnFile(path: "b.png", added: nil, removed: nil, byTool: false),
        ])
        record.costUSD = 0.14
        XCTAssertEqual(SessionTree.lines(record)?.added, "+10")
        XCTAssertEqual(SessionTree.lines(record)?.removed, "−2")
        XCTAssertEqual(SessionTree.label(record, state: .working(nil), now: now), "Session: Fix the cart, Working, +10 −2, $0.14, 2h ago")
    }

    // MARK: What a session changed

    private func turn(start: String?, end: String?, files: [String]) -> TurnRecord {
        var record = TurnRecord(id: "u", started: now, ended: now)
        record.startTree = start
        record.endTree = end
        record.files = files.map { TurnFile(path: $0, byTool: true) }
        return record
    }

    func testFirstChangingTurnStartsTheRange() {
        XCTAssertNil(SessionChanges.next(after: turn(start: "t0", end: "t1", files: []), previous: nil), "nothing touched yet")
        let next = SessionChanges.next(after: turn(start: "t1", end: "t2", files: ["a.swift"]), previous: nil)
        XCTAssertEqual(next?.from, "t1")
        XCTAssertEqual(next?.to, "t2")
        XCTAssertEqual(next?.paths, ["a.swift"])
    }

    func testLaterTurnsKeepTheStartAndAddPaths() {
        let previous = SessionChanges(from: "t1", to: "t2", touched: ["a.swift"], files: [])
        var later = turn(start: "t2", end: "t3", files: ["b.swift", "a.swift"])
        later.files.append(TurnFile(path: "/elsewhere/c", byTool: true, outsideRepo: true))
        let next = SessionChanges.next(after: later, previous: previous)
        XCTAssertEqual(next?.from, "t1")
        XCTAssertEqual(next?.to, "t3")
        XCTAssertEqual(next?.paths, ["a.swift", "b.swift"])
        XCTAssertNotNil(SessionChanges.next(after: turn(start: "t3", end: "t4", files: []), previous: previous),
                        "a quiet turn still moves the end, in case a file was changed back")
        XCTAssertNil(SessionChanges.next(after: turn(start: "t3", end: nil, files: ["a"]), previous: previous), "no snapshot")
    }

    func testChangesFromGit() {
        let changes = SessionChanges.make(from: "t1", to: "t3", paths: ["a.swift", "b.swift", "gone.swift"],
                                          numstat: "3\t1\ta.swift\n5\t0\tb.swift\n", nameStatus: "M\ta.swift\nA\tb.swift\n")
        XCTAssertEqual(changes.files.map(\.path), ["a.swift", "b.swift"])
        XCTAssertEqual(changes.files.map(\.change), [.modified, .added])
        XCTAssertEqual(changes.touched, ["a.swift", "b.swift", "gone.swift"], "a file changed back stays touched")
        XCTAssertEqual(changes.added, 8)
        XCTAssertEqual(changes.removed, 1)
    }

    func testAFilesDiffComparesTheSessionsTrees() {
        var record = session("Fix the cart", repo: "/w/demo", hoursAgo: 1)
        let file = TurnFile(path: "src/cart.ts", byTool: true)
        XCTAssertNil(SessionTree.diff(file, of: record))
        record.changes = SessionChanges(from: "t1", to: "t3", touched: [file.path], files: [file])
        let subject = SessionTree.diff(file, of: record)
        XCTAssertEqual(subject?.arguments, ["diff", "--no-color", DiffSubject.wholeFile, "-M", "t1", "t3", "--", "src/cart.ts"])
        XCTAssertEqual(subject?.label, "session")
        XCTAssertFalse(subject?.followsDisk ?? true)
    }

    func testOldRecordsLoadWithoutChanges() throws {
        let json = #"{"id":"a","repo":"/w/demo","workingCopy":"/w/demo","title":"Old","created":0,"lastUsed":0,"agent":"claude","archived":false,"turns":1}"#
        let record = try JSONDecoder().decode(SessionRecord.self, from: Data(json.utf8))
        XCTAssertNil(record.changes)
    }

    // MARK: Popovers

    func testSessionPopoverSaysWhatTheRowsMarksMean() {
        var record = session("Move the tax rules", repo: "/w/demo", hoursAgo: 3)
        record.branch = "tax-rules"
        record.base = "main"
        record.costUSD = 0.18
        record.changes = SessionChanges(from: "a", to: "b", touched: [], files: [
            TurnFile(path: "src/tax.ts", change: .added, added: 61, removed: 0, byTool: true),
            TurnFile(path: "src/cart.ts", added: 4, removed: 38, byTool: true),
        ])
        let tip = TipText.session(record, state: .idle, parentTitle: "Fix the cart", now: now)
        XCTAssertEqual(tip.title, "Move the tax rules")
        XCTAssertEqual(tip.lines, ["On its own branch, tax-rules, from main", "Split off from “Fix the cart”",
                                   "65 lines added, 38 lines removed in 2 files", "$0.18 so far, by Claude Code's estimate",
                                   "1 message sent", "Last used 3h ago"])
        XCTAssertEqual(tip.note, "Click to open; the arrow lists its files")
    }

    func testPutAsideSessionPopoverSaysClickingReopensIt() {
        let record = session("Old", repo: "/w/demo", hoursAgo: 48, archived: true)
        XCTAssertEqual(TipText.session(record, state: .idle, reopens: true, now: now).note, "Put aside. Click to open it as a tab again")
    }

    func testProjectPopoverCountsAndAddsUpCosts() {
        var open = session("Open", repo: "/w/demo", hoursAgo: 1)
        open.costUSD = 0.4
        var aside = session("Aside", repo: "/w/demo", hoursAgo: 9, archived: true)
        aside.costUSD = 0.1
        let project = SessionTree.Project(repo: "/w/demo", name: "demo", sessions: [open], putAside: [aside])
        XCTAssertEqual(TipText.sessionProject(project).lines, ["1 open session", "1 session put aside", "$0.50 in all, by Claude Code's estimate"])
    }

    func testFilePopoverSaysHowTheSessionChangedIt() {
        let tip = TipText.sessionFile(TurnFile(path: "src/tax.ts", change: .added, added: 61, removed: 0, byTool: true))
        XCTAssertEqual(tip.lines, ["Added by this session", "61 lines added"])
    }
}
