import XCTest

/// ⌘K's `#text`: git grep, streamed, smart about case, blind to ignored and skipped files, stoppable.
final class GitGrepTests: XCTestCase {
    private var root: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("initd-grep-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try git(["init", "-q", "-b", "main"])
        try write(".gitignore", "ignored.txt\n")
        try write("src/cart.ts", "export function lineTotal(price: number) {\n  return price;\n}\n")
        try write("src/components/Cart.tsx", "import { lineTotal } from \"../cart\";\nconst t = LINETOTAL;\n")
        try write("node_modules/x/index.js", "lineTotal()\n")
        try write("ignored.txt", "lineTotal\n")
        try git(["add", "src", ".gitignore"])
        try git(["add", "-f", "node_modules"])
        try write("notes.md", "Untracked note about lineTotal.\n")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    private func write(_ path: String, _ text: String) throws {
        let url = root.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func git(_ arguments: [String]) throws {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["git"] + arguments
        process.currentDirectoryURL = root
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
        process.waitUntilExit()
    }

    private func collect(_ text: String, limit: Int = GitGrep.limit) async -> (hits: [GrepHit], events: [GitGrep.Event]) {
        var hits: [GrepHit] = []
        var events: [GitGrep.Event] = []
        for await event in GitGrep.search(text, in: root, skipping: ["node_modules"], limit: limit) {
            events.append(event)
            if case .hits(let found) = event { hits += found }
        }
        return (hits.sorted { ($0.path, $0.line) < ($1.path, $1.line) }, events)
    }

    func testFindsTrackedAndUntrackedTextButNotIgnoredOrSkippedFiles() async {
        let found = await collect("linetotal")
        XCTAssertEqual(found.hits.map { "\($0.path):\($0.line)" }, ["notes.md:1", "src/cart.ts:1", "src/components/Cart.tsx:1", "src/components/Cart.tsx:2"])
        XCTAssertEqual(found.hits[1].text, "export function lineTotal(price: number) {")
    }

    func testACapitalLetterMakesTheSearchExact() async {
        let found = await collect("lineTotal")
        XCTAssertFalse(found.hits.contains { $0.text.contains("LINETOTAL") })
        XCTAssertEqual(found.hits.count, 3)
    }

    func testTheLimitStopsTheSearch() async {
        let found = await collect("linetotal", limit: 2)
        XCTAssertEqual(found.hits.count, 2)
        XCTAssertEqual(found.events.last, .limitReached)
    }

    func testNoMatchesIsNotAFailure() async {
        let found = await collect("nothing-like-this")
        XCTAssertEqual(found.events, [])
    }

    func testCancellingStopsGit() async {
        let task = Task { await collect("linetotal") }
        task.cancel()
        _ = await task.value // finishes instead of hanging
    }

    func testArgumentsAndRecords() {
        let lower = GitGrep.arguments(for: "total", skipping: ["build"])
        XCTAssertTrue(lower.contains("-i"))
        XCTAssertTrue(lower.contains("-F"))
        XCTAssertTrue(lower.contains(":(exclude,glob)**/build/**"))
        XCTAssertFalse(GitGrep.arguments(for: "Total", skipping: []).contains("-i"))
        XCTAssertEqual(GitGrep.parse(Array("src/a b.ts\u{0}12\u{0}let x = 1".utf8)), GrepHit(path: "src/a b.ts", line: 12, text: "let x = 1"))
        XCTAssertNil(GitGrep.parse(Array("garbage".utf8)))
    }

    func testExcerptsTrimAndKeepTheMatchInView() {
        let short = GitGrep.excerpt("    return lineTotal(x)", matching: "linetotal")
        XCTAssertEqual(short.text, "return lineTotal(x)")
        XCTAssertEqual(short.positions, Array(7..<16))
        let long = String(repeating: "a", count: 200) + " needle " + String(repeating: "b", count: 200)
        let cut = GitGrep.excerpt(long, matching: "needle", width: 120)
        XCTAssertTrue(cut.text.hasPrefix("…"))
        XCTAssertTrue(cut.text.hasSuffix("…"))
        XCTAssertLessThanOrEqual(cut.text.count, 121)
        XCTAssertFalse(cut.positions.isEmpty)
    }
}
