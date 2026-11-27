import XCTest

/// Sessions: how they are ordered in the sidebar, kept on disk, pruned, and brought over from the conversations
/// saved before sessions existed.
final class SessionStoreTests: XCTestCase {
    private let start = Date(timeIntervalSince1970: 1_800_000_000)
    private var root: URL!

    override func setUp() {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("sessions-\(UUID().uuidString)")
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: root)
    }

    private var store: SessionStore { SessionStore(folder: root.appendingPathComponent("sessions")) }

    private func record(_ id: String, repo: String = "/r/demo", minutes: Double, parent: String? = nil, archived: Bool = false,
                        readOnly: String? = nil) -> SessionRecord {
        SessionRecord(id: id, repo: repo, parentID: parent, title: id, created: start, lastUsed: start.addingTimeInterval(minutes * 60),
                      readOnlyRef: readOnly, archived: archived, turns: 1)
    }

    // MARK: Record

    func testNewRecordWorksInTheRepoFolderAndIsADraft() {
        let draft = SessionRecord(repo: "/r/demo", created: start)
        XCTAssertEqual(draft.workingCopy, "/r/demo")
        XCTAssertFalse(draft.hasOwnWorkingCopy)
        XCTAssertTrue(draft.isEmpty)
        XCTAssertEqual(draft.displayTitle, "New session")
        XCTAssertEqual(draft.lastUsed, start)
        XCTAssertEqual(draft.id, draft.id.lowercased())
        XCTAssertTrue(SessionStore.isPlain(draft.id))
    }

    func testTheFirstMessageNamesTheSession() {
        var session = SessionRecord(repo: "/r/demo", created: start)
        session.noteSent("Fix the cart rounding\nand add a test", at: start.addingTimeInterval(60))
        session.noteSent("Now commit", at: start.addingTimeInterval(120))
        XCTAssertEqual(session.title, "Fix the cart rounding")
        XCTAssertEqual(session.turns, 2)
        XCTAssertEqual(session.lastUsed, start.addingTimeInterval(120))
        XCTAssertFalse(session.isEmpty)
    }

    func testAWorktreeSessionHasItsOwnWorkingCopy() {
        let session = SessionRecord(repo: "/r/demo", workingCopy: "/r/demo/.claude/worktrees/fix-cart", branch: "fix-cart", base: "main")
        XCTAssertTrue(session.hasOwnWorkingCopy)
    }

    // MARK: Order

    func testLiveSessionsAreATreeNewestFirst() {
        let records = [
            record("old", minutes: 1),
            record("new", minutes: 5),
            record("child-of-old", minutes: 9, parent: "old"),
            record("grandchild", minutes: 2, parent: "child-of-old"),
            record("put-aside", minutes: 20, archived: true),
            record("elsewhere", repo: "/r/other", minutes: 30),
        ]
        let tree = SessionOrder.live(records, repo: "/r/demo")
        XCTAssertEqual(tree.map(\.record.id), ["new", "old", "child-of-old", "grandchild"])
        XCTAssertEqual(tree.map(\.depth), [0, 0, 1, 2])
    }

    func testADraftShowsOnlyWhileInFrontAndIsNeverWhatARepoOpensOn() {
        let draft = SessionRecord(id: "draft", repo: "/r/demo", created: start.addingTimeInterval(3600))
        let records = [record("used", minutes: 1), draft]
        XCTAssertEqual(SessionOrder.live(records, repo: "/r/demo").map(\.record.id), ["used"])
        XCTAssertEqual(SessionOrder.live(records, repo: "/r/demo", current: "draft").map(\.record.id), ["draft", "used"])
        XCTAssertEqual(SessionOrder.latest(records, repo: "/r/demo")?.id, "used")
    }

    func testAChildWhoseParentIsPutAsideShowsAtTheTop() {
        let records = [record("parent", minutes: 1, archived: true), record("child", minutes: 2, parent: "parent")]
        let tree = SessionOrder.live(records, repo: "/r/demo")
        XCTAssertEqual(tree.map(\.record.id), ["child"])
        XCTAssertEqual(tree.map(\.depth), [0])
    }

    func testLatestSkipsReadOnlyAndPutAsideSessions() {
        let records = [
            record("mine", minutes: 1),
            record("theirs", minutes: 9, readOnly: "aiko/feature"),
            record("aside", minutes: 10, archived: true),
        ]
        XCTAssertEqual(SessionOrder.latest(records, repo: "/r/demo")?.id, "mine")
        XCTAssertNil(SessionOrder.latest(records, repo: "/r/other"))
        XCTAssertEqual(SessionOrder.archived(records, repo: "/r/demo").map(\.id), ["aside"])
    }

    func testAgeIsShortAndCoarse() {
        let session = record("s", minutes: 0)
        let used = session.lastUsed
        XCTAssertEqual(SessionOrder.age(of: session, now: used.addingTimeInterval(30)), "now")
        XCTAssertEqual(SessionOrder.age(of: session, now: used.addingTimeInterval(5 * 60)), "5m")
        XCTAssertEqual(SessionOrder.age(of: session, now: used.addingTimeInterval(2 * 3600 + 59)), "2h")
        XCTAssertEqual(SessionOrder.age(of: session, now: used.addingTimeInterval(3 * 86_400)), "3d")
        XCTAssertEqual(SessionOrder.age(of: session, now: used.addingTimeInterval(29 * 86_400)), "4w")
        XCTAssertEqual(SessionOrder.age(of: session, now: used.addingTimeInterval(-60)), "now") // a clock set back
    }

    func testIdleProcessesBeyondTheLimitEndLeastRecentlyShownFirst() {
        let idle = (0..<6).map { (id: "s\($0)", lastShown: start.addingTimeInterval(Double($0) * 60)) }
        XCTAssertEqual(SessionOrder.idleToEnd(idle, limit: 4), ["s0", "s1"])
        XCTAssertEqual(SessionOrder.idleToEnd(Array(idle.prefix(3)), limit: 4), [])
    }

    // MARK: Store

    func testSaveAndListRoundTrip() throws {
        var session = SessionRecord(repo: "/r/demo", created: start)
        session.noteSent("Fix the cart rounding", at: start)
        session.cliSessionID = "abc-123"
        session.model = "claude-haiku-5-5"
        let transcript = try XCTUnwrap(Transcript.encode([.prompt(text: "Fix the cart rounding", date: start)]))
        XCTAssertTrue(store.save(session, transcript: transcript))
        XCTAssertEqual(store.list(), [session])
        XCTAssertEqual(store.record(session.id), session)
        XCTAssertEqual(store.transcript(session.id), transcript)
        store.remove(session.id)
        XCTAssertEqual(store.list(), [])
    }

    func testIdsThatCouldClimbOutAreRefused() {
        XCTAssertFalse(SessionStore.isPlain("../x"))
        XCTAssertFalse(SessionStore.isPlain(".migrated-v1"))
        XCTAssertFalse(SessionStore.isPlain(""))
        XCTAssertNil(store.record("../../etc"))
        XCTAssertFalse(store.save(SessionRecord(id: "a/b", repo: "/r/demo")))
    }

    func testPruningTouchesOnlyPutAsideSessionsPastTheLimits() {
        let now = start.addingTimeInterval(200 * 24 * 3600)
        var records = [record("in-use-but-old", minutes: 0)]
        records.append(record("aside-too-old", minutes: 0, archived: true))
        for index in 0..<4 { records.append(record("aside-\(index)", minutes: 0, archived: true)) }
        for index in 0..<4 { records[records.count - 4 + index].lastUsed = now.addingTimeInterval(-Double(index) * 60) }
        let doomed = SessionStore.toPrune(records, now: now, limit: 2)
        XCTAssertEqual(doomed, ["aside-2", "aside-3", "aside-too-old"])
    }

    // MARK: Migration

    private func writeOld(_ stem: String, _ suffix: String, _ data: Data) throws {
        let folder = root.appendingPathComponent("conversations")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try data.write(to: folder.appendingPathComponent(stem + "." + suffix))
    }

    func testMigrationBringsOverTheLiveAndThePutAsideConversations() throws {
        let repo = SessionMigration.Repo(name: "demo", path: "/r/demo")
        let stem = ConversationStem.name(repoName: "demo", id: "/r/demo@")
        let entries: [TranscriptEntry] = [.prompt(text: "Round the cart totals", date: start), .reply(markdown: "Done.")]
        try writeOld(stem, "transcript.json", try XCTUnwrap(Transcript.encode(entries)))
        try writeOld(stem, "session", Data("cli-1\n".utf8))
        try writeOld(stem, "prompt", Data("{}".utf8))
        try writeOld(stem, "meta", try JSONEncoder().encode(ConversationMeta(model: "claude-haiku-5-5", effort: "low")))
        let archive = ConversationArchive(folder: root.appendingPathComponent("conversations/archive").appendingPathComponent(stem))
        archive.archive([.prompt(text: "Why is yen rounding off?", date: start)], sessionID: "cli-0", now: start.addingTimeInterval(60))
        // A read-only conversation of someone's branch: its hashed name can't be traced back, so it stays.
        try writeOld(ConversationStem.name(repoName: "demo", id: "/r/demo@aiko/x"), "transcript.json", try XCTUnwrap(Transcript.encode(entries)))
        let logs = root.appendingPathComponent("logs")
        try FileManager.default.createDirectory(at: logs, withIntermediateDirectories: true)
        try Data("{}\n".utf8).write(to: logs.appendingPathComponent(stem + ".jsonl"))

        let moved = SessionMigration.run(conversations: root.appendingPathComponent("conversations"), logs: logs, into: store, repos: [repo])

        let sessions = store.list()
        XCTAssertEqual(sessions.count, 2)
        let live = try XCTUnwrap(sessions.first { !$0.archived })
        XCTAssertEqual(moved, ["/r/demo@": live.id])
        XCTAssertEqual(live.title, "Round the cart totals")
        XCTAssertEqual(live.cliSessionID, "cli-1")
        XCTAssertEqual(live.model, "claude-haiku-5-5")
        XCTAssertEqual(live.effort, "low")
        XCTAssertEqual(live.workingCopy, "/r/demo")
        XCTAssertEqual(store.transcript(live.id).flatMap(Transcript.decode), entries)
        XCTAssertEqual(try Data(contentsOf: store.promptURL(live.id)), Data("{}".utf8))
        let aside = try XCTUnwrap(sessions.first { $0.archived })
        XCTAssertEqual(aside.title, "Why is yen rounding off?")
        XCTAssertEqual(aside.cliSessionID, "cli-0")
        XCTAssertTrue(FileManager.default.fileExists(atPath: logs.appendingPathComponent(ConversationStem.name(repoName: "demo", id: live.id) + ".jsonl").path))
        // Copied, not moved: an older build still finds its own files.
        XCTAssertTrue(FileManager.default.fileExists(atPath: root.appendingPathComponent("conversations/\(stem).transcript.json").path))

        // Once per repo; a repo first seen later is still brought over.
        XCTAssertEqual(SessionMigration.migrated(store), ["/r/demo"])
        XCTAssertEqual(SessionMigration.run(conversations: root.appendingPathComponent("conversations"), logs: logs, into: store, repos: [repo]), [:])
        XCTAssertEqual(store.list().count, 2)
        let other = SessionMigration.Repo(name: "other", path: "/r/other")
        try writeOld(ConversationStem.name(repoName: "other", id: "/r/other@"), "transcript.json", try XCTUnwrap(Transcript.encode(entries)))
        let later = SessionMigration.run(conversations: root.appendingPathComponent("conversations"), logs: nil, into: store, repos: [repo, other])
        XCTAssertEqual(Array(later.keys), ["/r/other@"])
        XCTAssertEqual(store.list().count, 3)
        XCTAssertEqual(SessionMigration.migrated(store), ["/r/demo", "/r/other"])
    }

    func testMigrationOfAnEarlyRichTextConversation() throws {
        let stem = ConversationStem.name(repoName: "demo", id: "/r/demo@")
        try writeOld(stem, "rtf", Data("{\\rtf1 hello}".utf8))
        SessionMigration.run(conversations: root.appendingPathComponent("conversations"), logs: nil, into: store,
                             repos: [SessionMigration.Repo(name: "demo", path: "/r/demo")])
        let session = try XCTUnwrap(store.list().first)
        XCTAssertEqual(session.title, SessionMigration.untitled)
        XCTAssertEqual(store.transcript(session.id).flatMap(Transcript.decode), [.legacy(rtf: Data("{\\rtf1 hello}".utf8))])
    }

    func testMigrationWithNothingSavedOnlyMarksItselfDone() {
        let moved = SessionMigration.run(conversations: root.appendingPathComponent("conversations"), logs: nil, into: store,
                                         repos: [SessionMigration.Repo(name: "demo", path: "/r/demo")])
        XCTAssertEqual(moved, [:])
        XCTAssertEqual(store.list(), [])
        XCTAssertEqual(SessionMigration.migrated(store), ["/r/demo"])
    }
}
