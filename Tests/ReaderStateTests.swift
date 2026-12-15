import XCTest

/// The reader's tabs, preview rules, history and saved state.
final class ReaderStateTests: XCTestCase {
    func testFolderTabsKeepSiblingFilesAndDisambiguateDuplicateNames() throws {
        var state = ReaderState()
        for file in ["/work/api/src/user.ts", "/work/notes.md", "/work/web/src/user.ts"] {
            state.open(.file, path: file, keep: true)
        }
        let restored = try JSONDecoder().decode(ReaderState.self, from: JSONEncoder().encode(state))
        XCTAssertEqual(restored.tabs.count, 3)
        XCTAssertEqual(restored.tabs.map { restored.disambiguation(for: $0) }, ["api/src", nil, "web/src"])
        XCTAssertEqual(restored.active?.path, "/work/web/src/user.ts")
        XCTAssertEqual(state.goBack()?.path, "/work/notes.md")
        XCTAssertEqual(state.goBack()?.path, "/work/api/src/user.ts")
    }

    private func names(_ state: ReaderState) -> [String] {
        state.tabs.map { ($0.isPreview ? "~" : "") + $0.name }
    }

    func testOtherAppsTranscriptsAreDroppedOnRelaunchAndBackNeverReturnsOne() {
        var state = ReaderState()
        state.open(.file, path: "/r/a.ts", keep: true)
        state.open(.transcript, path: "/h/.claude/projects/-r/1.jsonl", keep: true)
        state.open(.file, path: "/r/b.ts", keep: true)
        state.removeTranscripts()
        XCTAssertEqual(names(state), ["a.ts", "b.ts"])
        XCTAssertEqual(state.active?.name, "b.ts")
        while state.canGoBack { state.goBack() }
        XCTAssertFalse(state.tabs.contains { $0.kind == .transcript })
        XCTAssertNil(state.reopenClosed())
    }

    func testAPreviewReplacesThePreviousPreviewButNeverAKeptTab() {
        var state = ReaderState()
        state.open(.file, path: "/r/a.ts", keep: true)
        state.open(.file, path: "/r/b.ts", keep: false)
        XCTAssertEqual(names(state), ["a.ts", "~b.ts"])
        state.open(.file, path: "/r/c.ts", keep: false)
        XCTAssertEqual(names(state), ["a.ts", "~c.ts"])
        XCTAssertEqual(state.active?.name, "c.ts")
        state.activate(0)
        state.open(.file, path: "/r/d.ts", keep: false)
        XCTAssertEqual(names(state), ["a.ts", "~d.ts"], "the preview tab is replaced in its own place")
    }

    func testKeepingAPreviewStopsItBeingReplaced() {
        var state = ReaderState()
        state.open(.file, path: "/r/a.ts", keep: false)
        state.keep(0)
        state.open(.file, path: "/r/b.ts", keep: false)
        XCTAssertEqual(names(state), ["a.ts", "~b.ts"])
        state.open(.file, path: "/r/b.ts", keep: true)
        XCTAssertEqual(names(state), ["a.ts", "b.ts"], "opening with keep keeps an open preview")
    }

    func testNewTabsOpenRightOfTheActiveOne() {
        var state = ReaderState()
        for name in ["a", "b", "c"] { state.open(.file, path: "/r/\(name)", keep: true) }
        state.activate(0)
        state.open(.file, path: "/r/d", keep: true)
        XCTAssertEqual(names(state), ["a", "d", "b", "c"])
        XCTAssertEqual(state.activeIndex, 1)
    }

    func testOpeningAnOpenFileActivatesItsTab() {
        var state = ReaderState()
        state.open(.file, path: "/r/a.ts", keep: true)
        state.open(.file, path: "/r/b.ts", keep: true)
        state.open(.file, path: "/r/a.ts", keep: false)
        XCTAssertEqual(names(state), ["a.ts", "b.ts"])
        XCTAssertEqual(state.activeIndex, 0)
        state.open(.diff, path: "/r/a.ts", keep: false)
        XCTAssertEqual(state.tabs.count, 3, "a diff is its own tab beside the file")
    }

    func testMovingATabKeepsTheActiveTabActive() {
        var state = ReaderState()
        for name in ["a", "b", "c", "d"] { state.open(.file, path: "/r/\(name)", keep: true) }
        state.activate(1)
        state.move(from: 1, to: 3)
        XCTAssertEqual(names(state), ["a", "c", "d", "b"])
        XCTAssertEqual(state.active?.name, "b")
        state.move(from: 0, to: 2) // another tab moves across the active one's left
        XCTAssertEqual(names(state), ["c", "d", "a", "b"])
        XCTAssertEqual(state.active?.name, "b")
        state.move(from: 3, to: 0)
        XCTAssertEqual(names(state), ["b", "c", "d", "a"])
        XCTAssertEqual(state.activeIndex, 0)
        state.move(from: 1, to: 2) // two others swap; the active one stays put
        XCTAssertEqual(names(state), ["b", "d", "c", "a"])
        XCTAssertEqual(state.activeIndex, 0)
    }

    func testMovingOutOfRangeOrInPlaceChangesNothing() {
        var state = ReaderState()
        state.open(.file, path: "/r/a", keep: true)
        state.open(.file, path: "/r/b", keep: false)
        let before = state
        state.move(from: 2, to: 0)
        state.move(from: 0, to: 2)
        state.move(from: -1, to: 0)
        state.move(from: 1, to: 1)
        XCTAssertEqual(state, before, "a tab left in place stays a preview")
    }

    func testAMovedPreviewIsKeptAndTheNextPreviewOpensBesideIt() {
        var state = ReaderState()
        for name in ["a", "b"] { state.open(.file, path: "/r/\(name)", keep: true) }
        state.open(.file, path: "/r/p", keep: false)
        state.move(from: 2, to: 0)
        XCTAssertEqual(names(state), ["p", "a", "b"])
        state.open(.file, path: "/r/q", keep: false)
        XCTAssertEqual(names(state), ["p", "~q", "a", "b"], "the moved tab is not replaced")
    }

    func testMovingAnotherTabLeavesThePreviewAPreview() {
        var state = ReaderState()
        for name in ["a", "b"] { state.open(.file, path: "/r/\(name)", keep: true) }
        state.open(.file, path: "/r/p", keep: false)
        state.move(from: 0, to: 1)
        XCTAssertEqual(names(state), ["b", "a", "~p"])
        state.open(.file, path: "/r/q", keep: false)
        XCTAssertEqual(names(state), ["b", "a", "~q"])
    }

    func testMovingIsNotAStepInTheHistory() {
        var state = ReaderState()
        for name in ["a", "b", "c"] { state.open(.file, path: "/r/\(name)", keep: true) }
        let back = state.back
        state.move(from: 2, to: 0)
        state.moveActive(by: 1)
        XCTAssertEqual(state.back, back)
        XCTAssertFalse(state.canGoForward)
    }

    func testMovingTheActiveTabStopsAtTheEnds() {
        var state = ReaderState()
        for name in ["a", "b", "c"] { state.open(.file, path: "/r/\(name)", keep: true) }
        state.moveActive(by: 1)
        XCTAssertEqual(names(state), ["a", "b", "c"], "the last tab cannot go further right, and does not wrap")
        state.moveActive(by: -1)
        XCTAssertEqual(names(state), ["a", "c", "b"])
        state.moveActive(by: -1)
        state.moveActive(by: -1)
        XCTAssertEqual(names(state), ["c", "a", "b"])
        XCTAssertEqual(state.activeIndex, 0)
        var empty = ReaderState()
        empty.moveActive(by: 1)
        XCTAssertTrue(empty.isEmpty)
    }

    func testAMovedOrderIsSaved() throws {
        var state = ReaderState()
        for name in ["a", "b", "c"] { state.open(.file, path: "/r/\(name)", keep: true) }
        state.move(from: 2, to: 0)
        let restored = try JSONDecoder().decode(ReaderState.self, from: JSONEncoder().encode(state))
        XCTAssertEqual(names(restored), ["c", "a", "b"])
        XCTAssertEqual(restored.active?.name, "c")
    }

    func testDropGapsBecomeDestinations() {
        // Tabs a b c; gaps 0 |a| 1 |b| 2 |c| 3.
        XCTAssertEqual(ReaderState.destination(moving: 0, toGap: 3, count: 3), 2, "after the last tab")
        XCTAssertEqual(ReaderState.destination(moving: 0, toGap: 2, count: 3), 1, "between b and c")
        XCTAssertEqual(ReaderState.destination(moving: 2, toGap: 0, count: 3), 0)
        XCTAssertEqual(ReaderState.destination(moving: 2, toGap: 1, count: 3), 1)
        XCTAssertNil(ReaderState.destination(moving: 1, toGap: 1, count: 3), "its own left edge")
        XCTAssertNil(ReaderState.destination(moving: 1, toGap: 2, count: 3), "its own right edge")
        XCTAssertNil(ReaderState.destination(moving: 0, toGap: 4, count: 3))
        XCTAssertNil(ReaderState.destination(moving: 3, toGap: 0, count: 3))
    }

    func testClosingTheActiveTabSelectsTheRightNeighbourElseTheLeft() {
        var state = ReaderState()
        for name in ["a", "b", "c"] { state.open(.file, path: "/r/\(name)", keep: true) }
        state.activate(1)
        state.close(1)
        XCTAssertEqual(state.active?.name, "c")
        state.close(1)
        XCTAssertEqual(state.active?.name, "a")
        state.close(0)
        XCTAssertNil(state.active)
        XCTAssertTrue(state.isEmpty)
    }

    func testClosingAnotherTabKeepsTheActiveOne() {
        var state = ReaderState()
        for name in ["a", "b", "c"] { state.open(.file, path: "/r/\(name)", keep: true) }
        state.close(0)
        XCTAssertEqual(state.active?.name, "c")
        state.closeOthers(than: 0)
        XCTAssertEqual(names(state), ["b"])
        XCTAssertEqual(state.active?.name, "b")
    }

    func testCloseToTheRight() {
        var state = ReaderState()
        for name in ["a", "b", "c", "d"] { state.open(.file, path: "/r/\(name)", keep: true) }
        state.closeToTheRight(of: 1)
        XCTAssertEqual(names(state), ["a", "b"])
        XCTAssertEqual(state.active?.name, "b")
    }

    func testBackAndForward() {
        var state = ReaderState()
        state.open(.file, path: "/r/a", keep: true)
        state.setTopLine(40)
        state.open(.file, path: "/r/b", keep: true)
        state.open(.file, path: "/r/c", keep: true)
        XCTAssertTrue(state.canGoBack)
        XCTAssertEqual(state.goBack()?.path, "/r/b")
        XCTAssertEqual(state.goBack(), ReaderLocation(kind: .file, path: "/r/a", line: 40))
        XCTAssertEqual(state.active?.topLine, 40)
        XCTAssertFalse(state.canGoBack)
        XCTAssertEqual(state.goForward()?.path, "/r/b")
        XCTAssertEqual(state.goForward()?.path, "/r/c")
        XCTAssertFalse(state.canGoForward)
    }

    func testANewStepClearsForward() {
        var state = ReaderState()
        state.open(.file, path: "/r/a", keep: true)
        state.open(.file, path: "/r/b", keep: true)
        state.goBack()
        state.open(.file, path: "/r/c", keep: true)
        XCTAssertFalse(state.canGoForward)
    }

    func testBackReopensAClosedTab() {
        var state = ReaderState()
        state.open(.file, path: "/r/a", keep: true)
        state.open(.file, path: "/r/b", keep: true)
        state.close(0)
        XCTAssertEqual(state.goBack()?.path, "/r/a")
        XCTAssertEqual(names(state), ["b", "a"])
        XCTAssertEqual(state.active?.name, "a")
    }

    func testOnlyLongJumpsInAFileAreHistory() {
        var state = ReaderState()
        state.open(.file, path: "/r/a", keep: true)
        state.jump(to: 20)
        XCTAssertFalse(state.canGoBack)
        state.jump(to: 200)
        XCTAssertEqual(state.goBack(), ReaderLocation(kind: .file, path: "/r/a", line: 20))
    }

    func testHistoryIsCappedAtFifty() {
        var state = ReaderState()
        for index in 0..<80 { state.open(.file, path: "/r/\(index)", keep: false) }
        var steps = 0
        while state.goBack() != nil { steps += 1 }
        XCTAssertEqual(steps, ReaderState.historyLimit)
    }

    func testReopenClosedTabsLatestFirst() {
        var state = ReaderState()
        for name in ["a", "b", "c"] { state.open(.file, path: "/r/\(name)", keep: true) }
        state.setTopLine(12)
        state.close(2)
        state.close(0)
        XCTAssertEqual(state.reopenClosed()?.name, "a")
        XCTAssertEqual(state.reopenClosed()?.name, "c")
        XCTAssertEqual(state.active?.topLine, 12, "back where it was scrolled to")
        XCTAssertNil(state.reopenClosed())
        XCTAssertFalse(state.canReopen)
    }

    func testCycleWrapsRound() {
        var state = ReaderState()
        for name in ["a", "b", "c"] { state.open(.file, path: "/r/\(name)", keep: true) }
        state.cycle(by: 1)
        XCTAssertEqual(state.active?.name, "a")
        state.cycle(by: -1)
        XCTAssertEqual(state.active?.name, "c")
    }

    func testMissingFilesAreDroppedButDiffsStay() {
        var state = ReaderState()
        state.open(.file, path: "/r/gone", keep: true)
        state.open(.diff, path: "/r/gone", keep: true)
        state.open(.file, path: "/r/here", keep: true)
        state.removeMissing { $0 == "/r/here" }
        XCTAssertEqual(state.tabs.map(\.id), ["diff:/r/gone", "file:/r/here"])
    }

    func testCodableRoundTrip() throws {
        var state = ReaderState()
        state.open(.file, path: "/r/a", keep: true)
        state.setTopLine(7)
        state.open(.diff, path: "/r/b", keep: false)
        state.close(0)
        state.open(.file, path: "/r/c", keep: false)
        state.open(.compare, path: "/r/c", keep: true, compare: DiffSubject(.pullRequest(number: 12, base: "b1", head: "h1", branches: ""), file: "c"))
        let data = try JSONEncoder().encode(state)
        XCTAssertEqual(try JSONDecoder().decode(ReaderState.self, from: data), state)
    }

    func testTabsSavedBeforeCompareTabsStillRead() throws {
        let saved = #"{"tabs":[{"kind":"file","path":"/r/a","isPreview":false,"topLine":3}],"activeIndex":0,"back":[],"forward":[],"closed":[]}"#
        let state = try JSONDecoder().decode(ReaderState.self, from: Data(saved.utf8))
        XCTAssertEqual(state.active?.path, "/r/a")
        XCTAssertNil(state.active?.compare)
    }

    // MARK: A pull request's files

    private let twelve = DiffSubject(.pullRequest(number: 12, base: "b1", head: "h1", branches: "main ← chore/ci-cache"), file: "cart.ts")
    private let eleven = DiffSubject(.pullRequest(number: 11, base: "b2", head: "h2", branches: "main ← feat/vat"), file: "cart.ts")

    func testACompareTabIsItsOwnTabBesideTheFileAndItsDiff() {
        var state = ReaderState()
        state.open(.file, path: "/r/cart.ts", keep: true)
        state.open(.diff, path: "/r/cart.ts", keep: true)
        state.open(.compare, path: "/r/cart.ts", keep: false, compare: twelve)
        XCTAssertEqual(state.tabs.map(\.id), ["file:/r/cart.ts", "diff:/r/cart.ts", "compare:/r/cart.ts"])
        XCTAssertEqual(state.active?.compare, twelve)
        XCTAssertNil(state.tabs[0].compare)
    }

    func testTheSameFileFromAnotherPullRequestRepointsItsTab() {
        var state = ReaderState()
        state.open(.compare, path: "/r/cart.ts", keep: true, compare: twelve)
        state.open(.file, path: "/r/other.ts", keep: true)
        state.open(.compare, path: "/r/cart.ts", keep: false, compare: eleven)
        XCTAssertEqual(state.tabs.count, 2, "one compare tab per file")
        XCTAssertEqual(state.active?.compare, eleven)
        state.open(.compare, path: "/r/cart.ts", keep: false)
        XCTAssertEqual(state.active?.compare, eleven, "opening without a compare leaves it as it is")
    }

    func testAClosedCompareTabComesBackPointingWhereItDid() {
        var state = ReaderState()
        state.open(.compare, path: "/r/cart.ts", keep: true, compare: twelve)
        state.open(.file, path: "/r/other.ts", keep: true)
        state.close(0)
        XCTAssertEqual(state.reopenClosed()?.compare, twelve)

        state.close(state.activeIndex ?? 0)
        XCTAssertEqual(state.active?.path, "/r/other.ts")
        XCTAssertEqual(state.goBack()?.kind, .compare)
        XCTAssertEqual(state.active?.compare, twelve, "back to a closed compare tab")
    }

    // MARK: Layout

    func testLayoutShowsBothWhenTheyFitElseTheFocusedOne() {
        func visible(_ width: Double, tabs: Bool = true, readerOnly: Bool = false, focus: ReaderLayout.Focus = .reader) -> ReaderLayout.Visible {
            ReaderLayout.visible(width: width, minimum: 360, divider: 1, hasTabs: tabs, readerOnly: readerOnly, focus: focus)
        }
        XCTAssertEqual(visible(1000, tabs: false), .init(reader: false, conversation: true))
        XCTAssertEqual(visible(1000), .init(reader: true, conversation: true))
        XCTAssertEqual(visible(721), .init(reader: true, conversation: true))
        XCTAssertEqual(visible(720), .init(reader: true, conversation: false))
        XCTAssertEqual(visible(720, focus: .conversation), .init(reader: false, conversation: true))
        XCTAssertEqual(visible(1000, readerOnly: true), .init(reader: true, conversation: false))
    }

    func testReaderWidthKeepsBothMinimums() {
        XCTAssertEqual(ReaderLayout.readerWidth(total: 1000, share: 0.55, minimum: 360, divider: 1), 550)
        XCTAssertEqual(ReaderLayout.readerWidth(total: 800, share: 0.55, minimum: 360, divider: 1), 439)
        XCTAssertEqual(ReaderLayout.readerWidth(total: 800, share: 0.1, minimum: 360, divider: 1), 360)
    }
}

/// Which repo holds a file, and the breadcrumb.
final class ReaderPathsTests: XCTestCase {
    func testOwnerIsTheLongestWholeComponentPrefix() {
        let roots = ["/ws/demo", "/ws/demo-2", "/ws"]
        XCTAssertEqual(ReaderPaths.owner(of: "/ws/demo-2/src/a.ts", among: roots), "/ws/demo-2")
        XCTAssertEqual(ReaderPaths.owner(of: "/ws/demo/src/a.ts", among: roots), "/ws/demo")
        XCTAssertEqual(ReaderPaths.owner(of: "/ws/other/a.ts", among: roots), "/ws")
        XCTAssertNil(ReaderPaths.owner(of: "/elsewhere/a.ts", among: roots))
    }

    func testNormalPathsCompareEqual() {
        XCTAssertEqual(ReaderPaths.normal("/var/folders/T//fixture/demo/./src/../a.ts"), "/var/folders/T/fixture/demo/a.ts")
        XCTAssertEqual(ReaderPaths.normal("/ws/demo/"), "/ws/demo")
    }

    func testRelative() {
        XCTAssertEqual(ReaderPaths.relative("/ws/demo/src/a.ts", to: "/ws/demo"), "src/a.ts")
        XCTAssertEqual(ReaderPaths.relative("/ws/demo/src/a.ts", to: "/ws/demo/"), "src/a.ts")
        XCTAssertNil(ReaderPaths.relative("/ws/demo-2/a.ts", to: "/ws/demo"))
    }

    func testCrumbs() {
        XCTAssertEqual(ReaderPaths.crumbs(for: "/ws/demo/src/cart.ts", root: "/ws/demo"), [
            Crumb(title: "demo", path: "/ws/demo", isFile: false),
            Crumb(title: "src", path: "/ws/demo/src", isFile: false),
            Crumb(title: "cart.ts", path: "/ws/demo/src/cart.ts", isFile: true),
        ])
        XCTAssertEqual(ReaderPaths.crumbs(for: "/tmp/notes/a.md", root: "/ws/demo").map(\.title), ["notes", "a.md"])
        XCTAssertEqual(ReaderPaths.display("/ws/demo/src/cart.ts", root: "/ws/demo"), "demo/src/cart.ts")
    }
}

/// Headings in markdown, for the breadcrumb, anchors and source lines.
final class MarkdownOutlineTests: XCTestCase {
    private let source = """
    ---
    title: Guide
    ---

    # Working on the **shop**

    ```sh
    # not a heading
    ```

    ## Seed data ##

    Text.

    ### The `seed` script

    ## [Run it](run.md)
    """

    func testHeadingsSkipFrontMatterAndCode() {
        XCTAssertEqual(MarkdownOutline.headings(in: source), [
            MarkdownHeading(level: 1, title: "Working on the shop", line: 5),
            MarkdownHeading(level: 2, title: "Seed data", line: 11),
            MarkdownHeading(level: 3, title: "The seed script", line: 15),
            MarkdownHeading(level: 2, title: "Run it", line: 17),
        ])
        XCTAssertTrue(MarkdownOutline.headings(in: "#hashtag\n    # indented code").isEmpty)
    }

    func testSlugsAndAnchors() {
        XCTAssertEqual(MarkdownOutline.slug("Seed data"), "seed-data")
        XCTAssertEqual(MarkdownOutline.slug("What's new? (2026)"), "whats-new-2026")
        let headings = MarkdownOutline.headings(in: source)
        XCTAssertEqual(MarkdownOutline.index(ofAnchor: "seed-data", in: headings), 1)
        XCTAssertEqual(MarkdownOutline.index(ofAnchor: "#run-it", in: headings), 3)
        XCTAssertEqual(MarkdownOutline.index(ofAnchor: "The seed script", in: headings), 2)
        XCTAssertNil(MarkdownOutline.index(ofAnchor: "nowhere", in: headings))
    }

    func testASourceLineBelongsToTheHeadingAboveIt() {
        let headings = MarkdownOutline.headings(in: source)
        XCTAssertEqual(MarkdownOutline.index(containingLine: 13, in: headings), 1)
        XCTAssertNil(MarkdownOutline.index(containingLine: 2, in: headings))
    }

    func testLocateAndPath() {
        let headings = [
            MarkdownHeading(level: 1, title: "Guide", line: 1),
            MarkdownHeading(level: 2, title: "Setup", line: 3),
            MarkdownHeading(level: 3, title: "Ports", line: 5),
            MarkdownHeading(level: 2, title: "Usage", line: 7),
        ]
        let rendered = "Guide\nIntro mentions Setup\nSetup\nPorts\nbody\nUsage\nend"
        let offsets = MarkdownOutline.locate(headings, in: rendered)
        XCTAssertEqual(offsets, [0, 27, 33, 44], "the first 'Setup' is inside a sentence, so the heading is the second")
        XCTAssertEqual(MarkdownOutline.path(at: 40, headings: headings, offsets: offsets).map(\.title), ["Guide", "Setup", "Ports"])
        XCTAssertEqual(MarkdownOutline.path(at: 46, headings: headings, offsets: offsets).map(\.title), ["Guide", "Usage"])
        XCTAssertEqual(MarkdownOutline.locate([MarkdownHeading(level: 1, title: "Missing", line: 1)], in: rendered), [nil])
    }
}

/// The status bar's words.
final class StatusTextTests: XCTestCase {
    func testSync() {
        XCTAssertNil(StatusText.sync(ahead: 0, behind: 0))
        XCTAssertEqual(StatusText.sync(ahead: 1, behind: 0), "↑1")
        XCTAssertEqual(StatusText.sync(ahead: 1, behind: 2), "↑1 ↓2")
        XCTAssertEqual(StatusText.syncHelp(ahead: 1, behind: 2, hasUpstream: true), "1 commit to push · 2 to pull")
        XCTAssertEqual(StatusText.syncHelp(ahead: 3, behind: 0, hasUpstream: false), "Never pushed · 3 commits beyond the base branch")
    }

    func testPosition() {
        let text = "one\ntwo two\nthree\n" as NSString
        XCTAssertEqual(StatusText.position(TextSelection(in: text, location: 0, length: 0)), "Ln 1, Col 1")
        XCTAssertEqual(StatusText.position(TextSelection(in: text, location: 8, length: 0)), "Ln 2, Col 5")
        XCTAssertEqual(StatusText.position(TextSelection(in: text, location: 4, length: 3)), "Ln 2, Col 1 (3 selected)")
        XCTAssertEqual(StatusText.position(TextSelection(in: text, location: 4, length: 10)), "Ln 2–3")
        XCTAssertEqual(StatusText.position(TextSelection(in: text, location: 4, length: 8)), "Ln 2, Col 1 (8 selected)", "a selection ending after a newline stays on its line")
        XCTAssertEqual(StatusText.positionLabel(TextSelection(line: 12, column: 4)), "Line 12, column 4")
    }

    func testSizesAndCounts() {
        XCTAssertEqual(StatusText.bytes(412), "412 B")
        XCTAssertEqual(StatusText.bytes(240_400), "240 KB")
        XCTAssertEqual(StatusText.bytes(1_500_000), "1.5 MB")
        XCTAssertEqual(StatusText.bytes(30_000_000), "30 MB")
        XCTAssertEqual(StatusText.lines(1), "1 line")
        XCTAssertEqual(StatusText.image(width: 1280, height: 800, bytes: 240_000), "1280 × 800 · 240 KB")
        XCTAssertEqual(StatusText.changes(0), nil)
        XCTAssertEqual(StatusText.changes(3), "3 changed")
        XCTAssertEqual(StatusText.context(0.623), "62 %")
        XCTAssertEqual(StatusText.elapsed(72), "1:12")
        XCTAssertEqual(StatusText.elapsed(3723), "1:02:03")
    }

    func testFileKindsAndLanguages() {
        XCTAssertEqual(DocumentKind.of("diagram.PNG"), .image)
        XCTAssertEqual(DocumentKind.of("README.md"), .markdown)
        XCTAssertEqual(DocumentKind.of("cart.ts"), .text)
        XCTAssertEqual(DocumentKind.language(of: "src/cart.ts"), "TypeScript")
        XCTAssertEqual(DocumentKind.language(of: "Makefile"), "Makefile")
        XCTAssertEqual(DocumentKind.language(of: "seed_db.py"), "Python")
        XCTAssertNil(DocumentKind.language(of: "LICENSE"))
    }
}
