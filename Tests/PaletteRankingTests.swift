import XCTest

/// One list for everything ⌘K finds: grouped, best first, recently used boosted, the same order every time.
final class PaletteRankingTests: XCTestCase {
    private let candidates = [
        PaletteCandidate(id: "screen:catch-up", section: .screens, title: "Catch-up"),
        PaletteCandidate(id: "screen:prs", section: .screens, title: "Pull requests"),
        PaletteCandidate(id: "repo:demo", section: .repos, title: "demo"),
        PaletteCandidate(id: "repo:home", section: .repos, title: "home"),
        PaletteCandidate(id: "branch:fix/cart-rounding", section: .branches, title: "fix/cart-rounding"),
        PaletteCandidate(id: "branch:main", section: .branches, title: "main"),
        PaletteCandidate(id: "command:Commit", section: .commands, title: "Commit"),
        PaletteCandidate(id: "command:Toggle Sidebar", section: .commands, title: "Toggle Sidebar"),
        PaletteCandidate(id: "command:Toggle Browser", section: .commands, title: "Toggle Browser"),
        PaletteCandidate(id: "file:src/cart.ts", section: .files, title: "cart.ts", path: "src/cart.ts"),
        PaletteCandidate(id: "file:src/components/Cart.tsx", section: .files, title: "Cart.tsx", path: "src/components/Cart.tsx"),
        PaletteCandidate(id: "file:docs/commit.md", section: .files, title: "commit.md", path: "docs/commit.md"),
    ]

    private func ids(_ groups: [PaletteGroup<PaletteHit>]) -> [[String]] {
        groups.map { $0.rows.map { candidates[$0.index].id } }
    }

    private func sections(_ groups: [PaletteGroup<PaletteHit>]) -> [String] {
        groups.map(\.section.id)
    }

    // MARK: Ranking

    func testTheBestMatchIsFirstAndItsSectionLeads() {
        let groups = PaletteRanking.rank(candidates, query: "cart", recent: [])
        XCTAssertEqual(sections(groups), ["files", "branches"])
        XCTAssertEqual(ids(groups), [["file:src/cart.ts", "file:src/components/Cart.tsx"], ["branch:fix/cart-rounding"]])
    }

    func testACommandThatMatchesExactlyLeads() {
        let groups = PaletteRanking.rank(candidates, query: "commit", recent: [])
        // Both are exact; the shorter title wins the tie.
        XCTAssertEqual(ids(groups).first, ["command:Commit"])
        XCTAssertEqual(sections(groups), ["commands", "files"])
    }

    func testEqualSectionsFallBackToTheirOrder() {
        // "home" is exact for the repo only; "demo" likewise. Tied sections keep the documented order.
        let tied = [
            PaletteCandidate(id: "b", section: .commands, title: "Home"),
            PaletteCandidate(id: "a", section: .screens, title: "Home"),
        ]
        let groups = PaletteRanking.rank(tied, query: "home", recent: [])
        XCTAssertEqual(groups.map(\.section), [.screens, .commands])
    }

    func testRecentlyUsedRowsRiseInsideTheirTierOnly() {
        // Used recently, Cart.tsx passes cart.ts: both are exact.
        let boosted = PaletteRanking.rank(candidates, query: "cart", recent: ["file:src/components/Cart.tsx"])
        XCTAssertEqual(ids(boosted).first, ["file:src/components/Cart.tsx", "file:src/cart.ts"])
        // A recent scattered match never passes a prefix match.
        let toggles = PaletteRanking.rank(candidates, query: "tog", recent: ["file:docs/commit.md"])
        XCTAssertEqual(ids(toggles).first?.first, "command:Toggle Browser")
        // "pu" starts Push but only a later word of Open Pull Request: using the second recently cannot change that.
        let commands = [
            PaletteCandidate(id: "pr", section: .commands, title: "Open Pull Request"),
            PaletteCandidate(id: "push", section: .commands, title: "Push"),
        ]
        let tiers = PaletteRanking.rank(commands, query: "pu", recent: ["pr"])
        XCTAssertEqual(tiers.first?.rows.map { commands[$0.index].id }, ["push", "pr"])
    }

    func testRecencyBoostFadesWithAge() {
        XCTAssertEqual(PaletteRanking.boost(recency: 0), 40)
        XCTAssertGreaterThan(PaletteRanking.boost(recency: 1), PaletteRanking.boost(recency: 5))
        XCTAssertEqual(PaletteRanking.boost(recency: 25), 0)
        XCTAssertEqual(PaletteRanking.boost(recency: nil), 0)
    }

    func testTheOrderIsTheSameWhateverOrderRowsArriveIn() {
        let first = ids(PaletteRanking.rank(candidates, query: "t", recent: []))
        for _ in 0..<100 {
            let shuffled = candidates.shuffled()
            let groups = PaletteRanking.rank(shuffled, query: "t", recent: [])
            XCTAssertEqual(groups.map { $0.rows.map { shuffled[$0.index].id } }, first)
        }
    }

    func testSectionsAreCapped() {
        let many = (0..<40).map { PaletteCandidate(id: "f\($0)", section: .files, title: "file\($0).txt", path: "file\($0).txt") }
        let groups = PaletteRanking.rank(many, query: "file", recent: [])
        XCTAssertEqual(groups.first?.rows.count, PaletteRanking.limit(for: .files))
    }

    // MARK: Browsing

    func testNothingTypedShowsRecentThenEachSectionOnce() {
        let groups = PaletteRanking.browse(candidates, recent: ["command:Commit", "repo:home", "gone:id"])
        XCTAssertEqual(groups.map(\.section.id), ["recent", "screens", "repos", "files", "branches", "commands"])
        XCTAssertEqual(groups[0].rows.map { candidates[$0].id }, ["command:Commit", "repo:home"])
        XCTAssertEqual(groups[2].rows.map { candidates[$0].id }, ["repo:demo"])
        XCTAssertFalse(groups[5].rows.map { candidates[$0].id }.contains("command:Commit"))
    }

    func testRecentShowsAtMostEight() {
        let recent = candidates.map(\.id)
        XCTAssertEqual(PaletteRanking.browse(candidates, recent: recent).first?.rows.count, PaletteRanking.recentShown)
    }

    func testRecordingMovesToTheFrontOnce() {
        XCTAssertEqual(PaletteRanking.recording("b", in: ["a", "b", "c"]), ["b", "a", "c"])
        XCTAssertEqual(PaletteRanking.recording("x", in: (0..<60).map(String.init)).count, PaletteRanking.recentKept)
    }

    // MARK: Streaming

    func testLateRowsNeverMoveRowsAlreadyShown() {
        let shown = [PaletteGroup(section: .files, rows: ["a", "b"]), PaletteGroup(section: .commands, rows: ["c"])]
        let late = [PaletteGroup(section: .commands, rows: ["d", "c"]), PaletteGroup(section: .pullRequests, rows: ["e"]), PaletteGroup(section: .files, rows: ["a"])]
        let merged = PaletteRanking.appending(late, to: shown) { $0 }
        XCTAssertEqual(merged.map(\.section), [.files, .commands, .pullRequests])
        XCTAssertEqual(merged.map(\.rows), [["a", "b"], ["c", "d"], ["e"]])
        // Everything that was on screen is still at the same index.
        XCTAssertEqual(Array(merged.flatMap(\.rows).prefix(3)), shown.flatMap(\.rows))
    }

    func testALateDetailUpdatesItsSection() {
        let shown = [PaletteGroup(section: .text, rows: ["x"], detail: "searching…")]
        let merged = PaletteRanking.appending([PaletteGroup(section: .text, rows: [String](), detail: "1 match")], to: shown) { $0 }
        XCTAssertEqual(merged.first?.detail, "1 match")
    }

    // MARK: Keys

    func testKeysMapToActions() {
        XCTAssertEqual(PaletteNavigation.key(forSelector: "moveDown:", command: false), .down)
        XCTAssertEqual(PaletteNavigation.key(forSelector: "moveUp:", command: false), .up)
        XCTAssertEqual(PaletteNavigation.key(forSelector: "insertNewline:", command: false), .open)
        XCTAssertEqual(PaletteNavigation.key(forSelector: "insertNewline:", command: true), .ask)
        XCTAssertEqual(PaletteNavigation.key(forSelector: "noop:", command: true), .ask)
        XCTAssertNil(PaletteNavigation.key(forSelector: "noop:", command: false))
        XCTAssertEqual(PaletteNavigation.key(forSelector: "cancelOperation:", command: false), .close)
        XCTAssertEqual(PaletteNavigation.key(forSelector: "scrollPageDown:", command: false), .pageDown)
        XCTAssertNil(PaletteNavigation.key(forSelector: "insertText:", command: false))
        XCTAssertNil(PaletteNavigation.key(forSelector: "deleteBackward:", command: false))
    }

    func testMovingSkipsLabelsAndStopsAtTheEnds() {
        // label, row, row, label, row, note
        let selectable = [false, true, true, false, true, false]
        XCTAssertEqual(PaletteNavigation.move(from: nil, .down, selectable: selectable), 1)
        XCTAssertEqual(PaletteNavigation.move(from: 1, .down, selectable: selectable), 2)
        XCTAssertEqual(PaletteNavigation.move(from: 2, .down, selectable: selectable), 4)
        XCTAssertEqual(PaletteNavigation.move(from: 4, .down, selectable: selectable), 4)
        XCTAssertEqual(PaletteNavigation.move(from: 4, .up, selectable: selectable), 2)
        XCTAssertEqual(PaletteNavigation.move(from: 1, .up, selectable: selectable), 1)
        XCTAssertEqual(PaletteNavigation.move(from: 1, .last, selectable: selectable), 4)
        XCTAssertEqual(PaletteNavigation.move(from: 4, .first, selectable: selectable), 1)
        XCTAssertEqual(PaletteNavigation.move(from: 1, .pageDown, selectable: selectable, page: 8), 4)
        XCTAssertNil(PaletteNavigation.move(from: nil, .down, selectable: [false, false]))
    }

    func testANewQuerySelectsTheBestMatchAndStreamingKeepsTheUsersChoice() {
        let ids: [String?] = [nil, "a", "b", nil, "c"]
        // The user moved to b; more rows arrive: b stays selected.
        XCTAssertEqual(PaletteNavigation.reselect(previous: "b", sameQuery: true, userMoved: true, ids: ids), 2)
        // A new query starts from the best match.
        XCTAssertEqual(PaletteNavigation.reselect(previous: "b", sameQuery: false, userMoved: true, ids: ids), 1)
        XCTAssertEqual(PaletteNavigation.reselect(previous: "gone", sameQuery: true, userMoved: true, ids: ids), 1)
        XCTAssertNil(PaletteNavigation.reselect(previous: nil, sameQuery: false, userMoved: false, ids: [nil]))
        // Untouched, the selection follows the best match: files arriving above "Ask Claude" take it.
        XCTAssertEqual(PaletteNavigation.reselect(previous: "ask", sameQuery: true, userMoved: false, ids: [nil, "file", "ask"]), 1)
    }
}
