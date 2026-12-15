import XCTest

/// The file tree's rules: listing, order, the skip list and the cap, reloading on file-system events, keys and
/// type-to-select.
final class FileTreeTests: XCTestCase {
    private var folder: URL!

    func testGitStatusDistinguishesRenamesConflictsAndLiteralPaths() {
        let listing = TreeGitStatus(" M src/new name.ts\0R  café/a\nb\0old.ts\0?? untracked.txt\0UU merge.txt\0")
        XCTAssertEqual(listing.files, ["src/new name.ts": "M", "café/a\nb": "R", "untracked.txt": "U", "merge.txt": "!"])
        XCTAssertEqual(listing.folders, ["src", "café"])
        XCTAssertTrue(TreeGitStatus("").files.isEmpty)
    }

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("initd-tree-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: folder)
    }

    private func make(_ paths: [String]) throws {
        for path in paths {
            let url = folder.appendingPathComponent(path)
            if path.hasSuffix("/") {
                try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            } else {
                try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                FileManager.default.createFile(atPath: url.path, contents: Data())
            }
        }
    }

    // MARK: Listing

    func testFoldersComeFirstThenNamesInNaturalCaseInsensitiveOrder() throws {
        try make(["b.txt", "A.txt", "file10.py", "file2.py", "zeta/", "Alpha/", "_init.py", ".gitignore"])
        let names = FileListing.list(folder, showAll: false).entries.map(\.name)
        XCTAssertEqual(names, ["Alpha", "zeta", "_init.py", ".gitignore", "A.txt", "b.txt", "file2.py", "file10.py"])
    }

    func testSkippedFoldersAreLeftOutUnlessEverythingIsShown() throws {
        try make([".git/", "node_modules/", "__pycache__/", "src/", "build/", ".DS_Store", "README.md"])
        XCTAssertEqual(FileListing.list(folder, showAll: false).entries.map(\.name), ["src", "README.md"])
        let all = FileListing.list(folder, showAll: true).entries
        XCTAssertEqual(all.map(\.name), ["__pycache__", ".git", "build", "node_modules", "src", ".DS_Store", "README.md"])
        XCTAssertEqual(all.filter(\.isSkipped).map(\.name), ["__pycache__", ".git", "build", "node_modules", ".DS_Store"])
    }

    func testBigFoldersListTheFirstEntriesAndSayHowManyThereAre() throws {
        try make((1...30).map { "f\($0).txt" } + ["dir/"])
        let listing = FileListing.list(folder, showAll: false, cap: 10)
        XCTAssertEqual(listing.entries.count, 10)
        XCTAssertEqual(listing.total, 31)
        XCTAssertTrue(listing.isCapped)
        XCTAssertEqual(listing.entries.first?.name, "dir", "the cap applies after sorting, so folders stay")
        XCTAssertEqual(listing.entries.last?.name, "f9.txt")
        XCTAssertEqual(FileListing.cap, 5_000)
        XCTAssertEqual(FileListing.capNote(shown: 5_000, total: 12_345), "5,000 of 12,345 shown")
    }

    func testAFolderThatCannotBeReadSaysSo() {
        let listing = FileListing.list(folder.appendingPathComponent("missing"), showAll: false)
        XCTAssertTrue(listing.unreadable)
        XCTAssertTrue(listing.entries.isEmpty)
    }

    func testALinkToAFolderOpensLikeAFolder() throws {
        try make(["real/inside.txt"])
        try FileManager.default.createSymbolicLink(at: folder.appendingPathComponent("link"), withDestinationURL: folder.appendingPathComponent("real"))
        let link = FileListing.list(folder, showAll: false).entries.first { $0.name == "link" }
        XCTAssertEqual(link?.isDirectory, true)
        XCTAssertEqual(link?.isSymlink, true)
    }

    func testListingFiveThousandEntriesIsQuick() throws {
        for index in 0..<5_000 { FileManager.default.createFile(atPath: folder.appendingPathComponent("file\(index).ts").path, contents: nil) }
        let start = Date()
        let listing = FileListing.list(folder, showAll: false)
        let seconds = Date().timeIntervalSince(start)
        XCTAssertEqual(listing.entries.count, 5_000)
        XCTAssertEqual(listing.entries[2].name, "file2.ts")
        XCTAssertLessThan(seconds, 0.5, "listing and sorting 5,000 entries took \(seconds) s")
    }

    // MARK: Diffing a folder listed again

    private func precedes(_ a: String, _ b: String) -> Bool { FileListing.precedes(a, isDirectory: false, b, isDirectory: false) }

    func testDiffFindsRemovedAndInsertedRows() {
        let (removed, inserted) = TreeDiff.changes(from: ["a", "c", "d"], to: ["a", "b", "d", "e"], precedes: precedes)
        XCTAssertEqual(Array(removed), [1])
        XCTAssertEqual(Array(inserted), [1, 3])
    }

    func testDiffOfIdenticalListsIsEmpty() {
        let (removed, inserted) = TreeDiff.changes(from: ["a", "b"], to: ["a", "b"], precedes: precedes)
        XCTAssertTrue(removed.isEmpty && inserted.isEmpty)
    }

    func testDiffAppliedToTheOldListGivesTheNewOne() {
        let old = ["a", "b", "f", "g", "x"], new = ["c", "f", "h", "x", "y", "z"]
        let (removed, inserted) = TreeDiff.changes(from: old, to: new, precedes: precedes)
        var list = old
        for index in removed.reversed() { list.remove(at: index) }
        for index in inserted { list.insert(new[index], at: index) }
        XCTAssertEqual(list, new)
    }

    // MARK: File-system events

    func testEventsReloadOnlyFoldersTheTreeHasListed() {
        let loaded: Set<String> = ["/r", "/r/src", "/r/src/a"]
        let events: [(path: String, rescan: Bool)] = [("/private/r/src/", false), ("/private/r/docs/", false), ("/private/r/.git/objects/", false)]
        XCTAssertEqual(TreeReload.folders(for: events, eventRoot: "/private/r", root: "/r", loaded: loaded), ["/r/src"])
    }

    func testARescanReloadsEveryListedFolderBelowThePath() {
        let loaded: Set<String> = ["/r", "/r/src", "/r/src/a", "/r/srcx", "/r/docs"]
        let events: [(path: String, rescan: Bool)] = [("/r/src", true)]
        XCTAssertEqual(TreeReload.folders(for: events, eventRoot: "/r", root: "/r", loaded: loaded), ["/r/src", "/r/src/a"])
    }

    func testEventsOutsideTheRepoAreIgnored() {
        XCTAssertNil(TreeReload.treePath("/elsewhere/x", eventRoot: "/private/r", root: "/r"))
        XCTAssertNil(TreeReload.treePath("/rr/x", eventRoot: "/r", root: "/r"))
        XCTAssertEqual(TreeReload.treePath("/private/r/", eventRoot: "/private/r", root: "/r"), "/r")
    }

    func testOnlyWorkingTreeEventsAskGitForTheStatus() {
        XCTAssertTrue(TreeReload.touchesWorkTree("/r/src/", eventRoot: "/r", root: "/r"))
        XCTAssertTrue(TreeReload.touchesWorkTree("/r", eventRoot: "/r", root: "/r"))
        XCTAssertFalse(TreeReload.touchesWorkTree("/r/.git/", eventRoot: "/r", root: "/r"))
        XCTAssertFalse(TreeReload.touchesWorkTree("/r/web/node_modules/x/", eventRoot: "/r", root: "/r"))
    }

    func testAncestorsOfAFile() {
        XCTAssertEqual(TreeReload.ancestors(of: "src/components/Cart.tsx"), ["src", "src/components"])
        XCTAssertEqual(TreeReload.ancestors(of: "README.md"), [])
    }

    // MARK: Keys

    /// A tree drawn as text: two spaces per level, "+" for an open folder, "-" for a closed one.
    ///   + src          0
    ///     + a          1
    ///         x.ts     2
    ///     - b          3
    ///       y.ts       4
    ///   README.md      5
    private let rows: [TreeRow] = [
        TreeRow(level: 0, isFolder: true, isExpanded: true),
        TreeRow(level: 1, isFolder: true, isExpanded: true),
        TreeRow(level: 2, isFolder: false, isExpanded: false),
        TreeRow(level: 1, isFolder: true, isExpanded: false),
        TreeRow(level: 1, isFolder: false, isExpanded: false),
        TreeRow(level: 0, isFolder: false, isExpanded: false),
    ]
    private let parents: [Int?] = [nil, 0, 1, 0, 0, nil]

    private func move(_ key: TreeKey, from selected: Int?, pageSize: Int = 3, rows custom: [TreeRow]? = nil) -> TreeMove {
        let table = custom ?? rows
        return TreeNavigation.move(key, selected: selected, count: table.count, pageSize: pageSize, row: { table[$0] }, parent: { self.parents[$0] })
    }

    func testUpAndDownMoveOneRowAndStopAtTheEnds() {
        XCTAssertEqual(move(.down, from: 2), .select(3))
        XCTAssertEqual(move(.up, from: 2), .select(1))
        XCTAssertEqual(move(.up, from: 0), .none)
        XCTAssertEqual(move(.down, from: 5), .none)
    }

    func testWithNothingSelectedMovementStartsAtAnEnd() {
        XCTAssertEqual(move(.down, from: nil), .select(0))
        XCTAssertEqual(move(.up, from: nil), .select(5))
        XCTAssertEqual(move(.right, from: nil), .none)
        XCTAssertEqual(move(.open, from: nil), .none)
    }

    func testRightExpandsAClosedFolderThenMovesIntoIt() {
        XCTAssertEqual(move(.right, from: 3), .expand(3))
        XCTAssertEqual(move(.right, from: 1), .select(2))
        XCTAssertEqual(move(.right, from: 2), .none, "a file has nothing to open")
        let empty = [TreeRow(level: 0, isFolder: true, isExpanded: true), TreeRow(level: 0, isFolder: false, isExpanded: false)]
        XCTAssertEqual(move(.right, from: 0, rows: empty), .none, "an open empty folder has no first child")
    }

    func testLeftClosesAnOpenFolderOrGoesToTheParent() {
        XCTAssertEqual(move(.left, from: 1), .collapse(1))
        XCTAssertEqual(move(.left, from: 2), .select(1))
        XCTAssertEqual(move(.left, from: 3), .select(0), "a closed folder goes to its parent")
        XCTAssertEqual(move(.left, from: 5), .none, "the top level has no parent")
    }

    func testHomeEndAndPages() {
        XCTAssertEqual(move(.home, from: 4), .select(0))
        XCTAssertEqual(move(.end, from: 1), .select(5))
        XCTAssertEqual(move(.pageDown, from: 1), .select(4))
        XCTAssertEqual(move(.pageDown, from: 4), .select(5))
        XCTAssertEqual(move(.pageUp, from: 4), .select(1))
        XCTAssertEqual(move(.pageUp, from: 1), .select(0))
        XCTAssertEqual(move(.home, from: 0), .none)
    }

    func testSpaceAndReturnOpenOrToggle() {
        XCTAssertEqual(move(.space, from: 3), .toggle(3))
        XCTAssertEqual(move(.space, from: 2), .quickLook(2))
        XCTAssertEqual(move(.open, from: 0), .toggle(0))
        XCTAssertEqual(move(.open, from: 5), .open(5))
    }

    func testCollapseAllNeedsNoSelection() {
        XCTAssertEqual(move(.collapseAll, from: nil), .collapseAll)
        XCTAssertEqual(TreeNavigation.move(.down, selected: nil, count: 0, pageSize: 3, row: { _ in self.rows[0] }, parent: { _ in nil }), .none)
    }

    func testTheActiveGuideBelongsToTheOpenFolderOrTheParent() {
        func active(_ selected: Int?) -> Int? {
            TreeNavigation.activeFolder(selected: selected, count: rows.count, row: { self.rows[$0] }, parent: { self.parents[$0] })
        }
        XCTAssertEqual(active(1), 1, "an open folder with children")
        XCTAssertEqual(active(2), 1, "a file: its folder")
        XCTAssertEqual(active(3), 0, "a closed folder: its parent")
        XCTAssertNil(active(5))
        XCTAssertNil(active(nil))
    }

    func testEveryKeyHasALaunchActionName() {
        XCTAssertEqual(TreeKey(rawValue: "pagedown"), .pageDown)
        XCTAssertEqual(TreeKey(rawValue: "collapseall"), .collapseAll)
        XCTAssertEqual(Set(TreeKey.allCases.map(\.rawValue)).count, TreeKey.allCases.count)
    }

    // MARK: Type-to-select

    private let names = ["config", "data", "docs", "scripts", "src", "Makefile", "README.md", "seed.py"]

    private func type(_ select: inout TypeSelect, _ text: String, at time: TimeInterval, from current: Int?) -> Int? {
        select.type(text, at: time, count: names.count, current: current, name: { self.names[$0] })
    }

    func testTypingAPrefixSelectsTheFirstMatchAfterTheSelection() {
        var select = TypeSelect()
        XCTAssertEqual(type(&select, "s", at: 0, from: nil), 3)
        XCTAssertEqual(type(&select, "r", at: 0.2, from: 3), 4, "\"sr\" moves on to src")
        XCTAssertEqual(type(&select, "c", at: 0.4, from: 4), 4, "\"src\" stays on src")
    }

    func testTheSameLetterAgainCyclesThroughMatches() {
        var select = TypeSelect()
        XCTAssertEqual(type(&select, "d", at: 0, from: nil), 1)
        XCTAssertEqual(type(&select, "d", at: 0.2, from: 1), 2)
        XCTAssertEqual(type(&select, "d", at: 0.4, from: 2), 1, "wraps round")
    }

    func testAPauseStartsANewSearchAndCaseDoesNotMatter() {
        var select = TypeSelect()
        XCTAssertEqual(type(&select, "s", at: 0, from: nil), 3)
        XCTAssertTrue(select.isTyping(at: 0.5))
        XCTAssertFalse(select.isTyping(at: 2))
        XCTAssertEqual(type(&select, "m", at: 2, from: 3), 5)
        XCTAssertEqual(type(&select, "R", at: 4, from: 5), 6)
    }

    func testNoMatchKeepsTheSelection() {
        var select = TypeSelect()
        XCTAssertNil(type(&select, "q", at: 0, from: 2))
    }
}
