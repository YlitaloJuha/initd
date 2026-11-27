import XCTest

/// Conversations put aside by ⌘N: what is kept, how it is listed and named, what is pruned, and how the app tells
/// whether Claude Code still has the session to resume.
final class ConversationArchiveTests: XCTestCase {
    private let start = Date(timeIntervalSince1970: 1_800_000_000)
    private var folder: URL!

    override func setUp() {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("archive-\(UUID().uuidString)")
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: folder)
    }

    private var archive: ConversationArchive { ConversationArchive(folder: folder) }

    private func entries(_ prompts: String...) -> [TranscriptEntry] {
        prompts.enumerated().flatMap { index, text -> [TranscriptEntry] in
            [.prompt(text: text, date: start.addingTimeInterval(Double(index) * 60)), .reply(markdown: "Done.")]
        }
    }

    // MARK: Round trip

    func testArchiveAndListRoundTrip() throws {
        let item = try XCTUnwrap(archive.archive(entries("Fix the cart rounding", "Now the tests"), sessionID: "abc-123",
                                                 prompt: Data("{}".utf8), now: start.addingTimeInterval(600)))
        XCTAssertEqual(item.title, "Fix the cart rounding")
        XCTAssertEqual(item.turns, 2)
        XCTAssertEqual(item.started, start)
        XCTAssertEqual(item.sessionID, "abc-123")
        XCTAssertEqual(archive.list(), [item])
        XCTAssertEqual(archive.entries(of: item.id), entries("Fix the cart rounding", "Now the tests"))
        XCTAssertEqual(archive.prompt(of: item.id), Data("{}".utf8))
    }

    func testNothingIsArchivedFromAnEmptyConversation() {
        XCTAssertNil(archive.archive([], sessionID: "abc"))
        XCTAssertEqual(archive.list(), [])
    }

    func testTheNewestArchivedIsListedFirst() {
        let older = archive.archive(entries("One"), sessionID: nil, now: start)
        let newer = archive.archive(entries("Two"), sessionID: nil, now: start.addingTimeInterval(5))
        XCTAssertEqual(archive.list().map(\.id), [newer?.id, older?.id].compactMap { $0 })
    }

    func testTwoArchivesInTheSameSecondBothStay() {
        archive.archive(entries("One"), sessionID: nil, now: start)
        archive.archive(entries("Two"), sessionID: nil, now: start)
        XCTAssertEqual(archive.list().count, 2)
    }

    func testRemoveTakesOnlyThatConversation() throws {
        let first = try XCTUnwrap(archive.archive(entries("One"), sessionID: nil, now: start))
        let second = try XCTUnwrap(archive.archive(entries("Two"), sessionID: nil, now: start.addingTimeInterval(1)))
        archive.remove(first.id)
        XCTAssertEqual(archive.list(), [second])
        archive.remove("../outside") // never leaves the folder
        XCTAssertEqual(archive.list(), [second])
    }

    func testAFolderWithoutMetaIsNotListed() throws {
        try FileManager.default.createDirectory(at: folder.appendingPathComponent("half-written"), withIntermediateDirectories: true)
        XCTAssertEqual(archive.list(), [])
    }

    func testAnEmptySessionIDIsNotKept() {
        XCTAssertNil(archive.archive(entries("One"), sessionID: "", now: start)?.sessionID)
    }

    // MARK: Pruning

    private func item(_ id: String, daysAgo: Double, now: Date) -> ArchivedConversation {
        ArchivedConversation(id: id, title: id, started: now, archived: now.addingTimeInterval(-daysAgo * 86400), turns: 1)
    }

    func testPruneDropsWhatIsOlderThanTheMaximumAge() {
        let now = start
        let items = [item("fresh", daysAgo: 89, now: now), item("old", daysAgo: 91, now: now)]
        XCTAssertEqual(ConversationArchive.toPrune(items, now: now), ["old"])
    }

    func testPruneKeepsOnlyTheNewestUpToTheLimit() {
        let now = start
        let items = (0..<5).map { item("c\($0)", daysAgo: Double($0), now: now) }
        XCTAssertEqual(Set(ConversationArchive.toPrune(items, now: now, limit: 3)), ["c3", "c4"])
    }

    func testArchivingPastTheLimitDeletesTheOldest() {
        for index in 0..<(ConversationArchive.limit + 2) {
            archive.archive(entries("Message \(index)"), sessionID: nil, now: start.addingTimeInterval(Double(index)))
        }
        let titles = archive.list().map(\.title)
        XCTAssertEqual(titles.count, ConversationArchive.limit)
        XCTAssertFalse(titles.contains("Message 0"))
        XCTAssertFalse(titles.contains("Message 1"))
        XCTAssertEqual(titles.first, "Message \(ConversationArchive.limit + 1)")
    }

    // MARK: Titles

    func testTitleIsTheFirstLineMadeSingleSpaced() {
        XCTAssertEqual(ConversationArchive.title(from: "\n\n  Fix   the\tcart \nand more"), "Fix the cart")
    }

    func testALongTitleIsCutWithAnEllipsis() {
        let title = ConversationArchive.title(from: String(repeating: "word ", count: 30))
        XCTAssertEqual(title.count, ConversationArchive.titleLength)
        XCTAssertTrue(title.hasSuffix("…"))
    }

    func testAConversationWithoutMessagesSaysSo() {
        let summary = ConversationArchive.summary(of: [.note(kind: .info, text: "Ran tests")])
        XCTAssertEqual(summary.title, "Conversation without messages")
        XCTAssertEqual(summary.turns, 0)
        XCTAssertNil(summary.started)
    }

    // MARK: The list's second line

    func testDetailSaysWhenItWasLastUsedAndHowLongItIs() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let now = Date(timeIntervalSince1970: 1_795_000_000) // 18 Nov 2026, 10:13 UTC
        func detail(daysAgo: Double, turns: Int) -> String {
            let archived = now.addingTimeInterval(-daysAgo * 86400)
            return ArchivedConversation(id: "x", title: "x", started: archived.addingTimeInterval(-30 * 86400), archived: archived, turns: turns)
                .detail(now: now, calendar: calendar)
        }
        XCTAssertEqual(detail(daysAgo: 0, turns: 1), "today · 1 message")
        XCTAssertEqual(detail(daysAgo: 1, turns: 3), "yesterday · 3 messages")
        XCTAssertEqual(detail(daysAgo: 15, turns: 12), "3 Nov · 12 messages")
        XCTAssertEqual(detail(daysAgo: 365, turns: 2), "18 Nov 2025 · 2 messages")
    }

    // MARK: Claude Code's session files

    func testProjectFolderReplacesEverythingButLettersAndDigits() {
        XCTAssertEqual(ClaudeSessionFile.projectFolderName(for: "/Users/dev/Work Projects/my.app_2"), "-Users-dev-Work-Projects-my-app-2")
    }

    func testSessionExistsOnlyWhenItsLogIsThere() throws {
        let home = folder.appendingPathComponent("home")
        let id = "0b9c1f6e-1111-2222-3333-444455556666"
        XCTAssertFalse(ClaudeSessionFile.exists(sessionID: id, directory: "/Users/dev/demo", home: home))
        let log = ClaudeSessionFile.url(sessionID: id, directory: "/Users/dev/demo", home: home)
        try FileManager.default.createDirectory(at: log.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data().write(to: log)
        XCTAssertEqual(log.path, home.path + "/.claude/projects/-Users-dev-demo/\(id).jsonl")
        XCTAssertTrue(ClaudeSessionFile.exists(sessionID: id, directory: "/Users/dev/demo", home: home))
        XCTAssertFalse(ClaudeSessionFile.exists(sessionID: "../\(id)", directory: "/Users/dev/demo", home: home))
    }
}
