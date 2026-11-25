import XCTest

/// The file list ⌘K searches: git's own list (so .gitignore holds), minus the skipped folders; a walk outside git.
final class FileIndexTests: XCTestCase {
    private var root: URL!
    private let skipping: Set<String> = [".git", "node_modules", "build", ".DS_Store"]

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("initd-index-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    private func write(_ path: String, _ text: String = "x\n") throws {
        let url = root.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    @discardableResult
    private func git(_ arguments: [String]) throws -> String {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["git"] + arguments
        process.currentDirectoryURL = root
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice
        try process.run()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else { throw NSError(domain: "git", code: Int(process.terminationStatus)) }
        return String(decoding: data, as: UTF8.self)
    }

    private func makeRepo() throws {
        try git(["init", "-q", "-b", "main"])
        try git(["config", "user.email", "t@example.com"])
        try git(["config", "user.name", "T"])
        try write(".gitignore", "secret.env\nlogs/\n")
        try write("src/cart.ts")
        try write("src/components/Cart.tsx")
        try write("node_modules/left-pad/index.js") // tracked, but in a skipped folder
        try git(["add", "-A"])
        try git(["commit", "-q", "-m", "start"])
        try write("notes.md") // untracked
        try write("secret.env") // ignored
        try write("logs/today.log") // ignored folder
        try write("naïve café.md") // a name git would quote without core.quotepath=off
    }

    func testAGitRepoListsTrackedAndUntrackedFilesButNotIgnoredOrSkippedOnes() throws {
        try makeRepo()
        let list = FileList.load(root: root, skipping: skipping)
        XCTAssertEqual(Set(list.paths), [".gitignore", "src/cart.ts", "src/components/Cart.tsx", "notes.md", "naïve café.md"])
        XCTAssertFalse(list.truncated)
    }

    func testWithoutSkippingTrackedFilesInSkippedFoldersAppear() throws {
        try makeRepo()
        XCTAssertTrue(FileList.load(root: root, skipping: []).paths.contains("node_modules/left-pad/index.js"))
    }

    func testAFolderOutsideGitIsWalkedWithoutTheSkippedFolders() throws {
        try write("a/b.txt")
        try write("build/out.o")
        try write("deep/node_modules/x.js")
        try write("c.md")
        XCTAssertEqual(FileList.load(root: root, skipping: skipping).paths, ["a/b.txt", "c.md"])
    }

    func testTheListIsCapped() throws {
        for i in 0..<5 { try write("f\(i).txt") }
        let list = FileList.load(root: root, skipping: skipping, cap: 3)
        XCTAssertEqual(list.count, 3)
        XCTAssertTrue(list.truncated)
    }

    func testSkippedNamesAreWholePathComponents() {
        XCTAssertTrue(FileList.isSkipped("node_modules/x.js", skipping))
        XCTAssertTrue(FileList.isSkipped("a/build/x", skipping))
        XCTAssertTrue(FileList.isSkipped("a/.DS_Store", skipping))
        XCTAssertFalse(FileList.isSkipped("src/builder.ts", skipping))
        XCTAssertFalse(FileList.isSkipped("build.sh", skipping))
    }

    func testTheStoreBuildsOnceAndReusesTheList() async throws {
        try makeRepo()
        let store = FileIndexStore()
        let none = await store.cached(for: root, skipping: skipping)
        XCTAssertNil(none)
        // The first answer may come before untracked files are listed; the full list follows.
        let quick = await store.list(for: root, skipping: skipping)
        XCTAssertTrue(Set(quick.paths).isSubset(of: [".gitignore", "src/cart.ts", "src/components/Cart.tsx", "notes.md", "naïve café.md"]))
        let full = await store.rebuild(root, skipping).value
        XCTAssertTrue(full.paths.contains("notes.md"))
        let first = await store.list(for: root, skipping: skipping)
        let second = await store.list(for: root, skipping: skipping)
        XCTAssertTrue(first === second)
        XCTAssertTrue(first.paths.contains("notes.md"))
    }

    func testASentenceIsNotSearchedForAsAFileName() {
        let list = FileList(root: root, paths: ["src/cart.ts"])
        XCTAssertEqual(list.search("src cart", limit: 5).count, 1)
        XCTAssertTrue(list.search("why are the cart totals in src rounded per line", limit: 5).isEmpty)
    }

    func testRecentlyOpenedFilesRiseInsideTheirTier() {
        let list = FileList(root: root, paths: ["src/cart.ts", "src/components/Cart.tsx"])
        XCTAssertEqual(list.search("cart", limit: 5).map(\.path).first, "src/cart.ts")
        XCTAssertEqual(list.search("cart", limit: 5, boosts: ["src/components/Cart.tsx": 40]).map(\.path).first, "src/components/Cart.tsx")
    }

    /// A monorepo-sized list: searching must stay well inside a keystroke. Prints the timings; the bound is loose
    /// because tests run unoptimised.
    func testSearchingAHundredThousandPathsIsQuick() {
        var paths: [String] = []
        let folders = ["src", "lib", "packages/web/src", "packages/api/src/handlers", "tests/unit", "docs/guides"]
        let words = ["cart", "order", "invoice", "customer", "payment", "shipping", "report", "session", "token", "widget"]
        for i in 0..<100_000 {
            let folder = folders[i % folders.count] + "/" + words[(i / 7) % words.count]
            paths.append("\(folder)/\(words[i % words.count])\(words[(i / 3) % words.count].capitalized)\(i).ts")
        }
        let list = FileList(root: root, paths: paths)
        for query in ["c", "cart", "cartOrder12", "pwsrc", "zzz"] {
            let start = Date()
            let hits = list.search(query, limit: 20)
            let elapsed = Date().timeIntervalSince(start)
            print("FileList.search(\(query)) over 100,000 paths: \(Int(elapsed * 1000)) ms, \(hits.count) hits")
            XCTAssertLessThan(elapsed, 3.0, query)
        }
    }
}
