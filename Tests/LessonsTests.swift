import XCTest

/// The lessons file: parsing, adding under "To review", keeping (moves exactly one line) and deleting.
final class LessonsTests: XCTestCase {
    /// The fixture's wiki/learned.md, plus a third lesson.
    private let fixture = """
    # Learned

    ## To review

    - 2026-11-24 Wants a flat black editor look.
    - 2026-11-23 [demo] Run the seed script with --dry-run before writing.
    - 2026-11-22 [demo, just me] Open the cart first.

    ## Accepted

    - 2026-11-20 Uses British spelling.

    """

    func testParsesTheFixture() {
        let lessons = Lessons.parse(fixture)
        XCTAssertEqual(lessons.count, 4)
        XCTAssertEqual(lessons.filter { $0.section == .toReview }.count, 3)
        XCTAssertEqual(lessons[0].date, "2026-11-24")
        XCTAssertEqual(lessons[0].scope, .all, "an old line without a tag is read as [all]")
        XCTAssertEqual(lessons[0].text, "Wants a flat black editor look.")
        XCTAssertEqual(lessons[1].scope, .repo("demo"))
        XCTAssertEqual(lessons[1].text, "Run the seed script with --dry-run before writing.")
        XCTAssertEqual(lessons[2].scope, .personal("demo"))
        XCTAssertEqual(lessons[3].section, .accepted)
    }

    func testLineWithoutDateOrTag() {
        let lesson = Lessons.parseItem("- Just a thought.", in: .toReview)
        XCTAssertEqual(lesson?.date, "")
        XCTAssertEqual(lesson?.scope, .all)
        XCTAssertEqual(lesson?.text, "Just a thought.")
    }

    func testLineFormat() {
        XCTAssertEqual(Lessons.line(text: "Run it\nwith care. ", scope: .repo("demo"), date: "2026-11-25"), "- 2026-11-25 [demo] Run it with care.")
        XCTAssertEqual(Lessons.line(text: "x", scope: .all, date: "2026-11-25"), "- 2026-11-25 [all] x")
        XCTAssertEqual(Lessons.line(text: "x", scope: .personal("demo"), date: "2026-11-25"), "- 2026-11-25 [demo, just me] x")
    }

    func testAddingCreatesFileAndHeading() {
        XCTAssertEqual(Lessons.adding("- 2026-11-25 [all] A.", to: ""), "# Lessons\n\n## To review\n\n- 2026-11-25 [all] A.\n")
        XCTAssertEqual(Lessons.adding("- B.", to: "# Notes\n\nSome text.\n"), "# Notes\n\nSome text.\n\n## To review\n\n- B.\n")
    }

    func testAddingGoesAfterTheLastLessonToReview() {
        let added = Lessons.adding("- 2026-11-25 [all] New.", to: fixture)
        XCTAssertTrue(added.contains("- 2026-11-22 [demo, just me] Open the cart first.\n- 2026-11-25 [all] New.\n\n## Accepted"))
        XCTAssertEqual(Lessons.parse(added).filter { $0.section == .toReview }.count, 4)
    }

    func testAddingUnderAnEmptyHeadingKeepsABlankLineBeforeTheNext() {
        let added = Lessons.adding("- A.", to: "# Lessons\n\n## To review\n## Accepted\n\n- B.\n")
        XCTAssertEqual(added, "# Lessons\n\n## To review\n\n- A.\n\n## Accepted\n\n- B.\n")
    }

    func testKeepingMovesExactlyOneLine() throws {
        let lesson = Lessons.parse(fixture)[1]
        let kept = try XCTUnwrap(Lessons.accepting(lesson, note: "kept 2026-11-25", in: fixture))
        let expected = fixture
            .replacingOccurrences(of: "- 2026-11-23 [demo] Run the seed script with --dry-run before writing.\n", with: "")
            .replacingOccurrences(of: "- 2026-11-20 Uses British spelling.\n", with: "- 2026-11-20 Uses British spelling.\n- 2026-11-23 [demo] Run the seed script with --dry-run before writing. (kept 2026-11-25)\n")
        XCTAssertEqual(kept, expected)
    }

    func testKeepingAppendsToLearnedInRules() {
        let rules = "# House rules\n\n- Tests never sleep.\n"
        XCTAssertEqual(Lessons.appendingRule("Wants a flat look.", to: rules), "# House rules\n\n- Tests never sleep.\n\n## Learned\n\n- Wants a flat look.\n")
        let again = Lessons.appendingRule("Second.", to: Lessons.appendingRule("Wants a flat look.", to: rules))
        XCTAssertTrue(again.hasSuffix("## Learned\n\n- Wants a flat look.\n- Second.\n"))
    }

    func testDeletingRemovesOnlyThatLine() throws {
        let lesson = Lessons.parse(fixture)[0]
        let without = try XCTUnwrap(Lessons.removing(lesson, from: fixture))
        XCTAssertEqual(without, fixture.replacingOccurrences(of: "- 2026-11-24 Wants a flat black editor look.\n", with: ""))
    }

    func testAChangedFileAbortsTheWrite() {
        let lesson = Lessons.parse(fixture)[0]
        let edited = fixture.replacingOccurrences(of: "Wants a flat black editor look.", with: "Wants a flat black look.")
        XCTAssertNil(Lessons.removing(lesson, from: edited))
        XCTAssertNil(Lessons.accepting(lesson, note: "kept", in: edited))
    }

    func testTheSameLineInAnotherSectionIsNotTouched() {
        let text = "## Accepted\n\n- Same.\n\n## To review\n\n- Same.\n"
        let lesson = Lessons.parse(text).first { $0.section == .toReview }!
        XCTAssertEqual(Lessons.removing(lesson, from: text), "## Accepted\n\n- Same.\n\n## To review\n\n")
    }

    // MARK: Files

    private func files() throws -> (LessonFiles, URL) {
        let home = FileManager.default.temporaryDirectory.appendingPathComponent("lessons-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: home.appendingPathComponent("wiki"), withIntermediateDirectories: true)
        try "# House rules\n\n- Tests never sleep.\n".write(to: home.appendingPathComponent("house-rules.md"), atomically: true, encoding: .utf8)
        addTeardownBlock { try? FileManager.default.removeItem(at: home) }
        let files = LessonFiles(lessons: home.appendingPathComponent("wiki/learned.md"), houseRules: home.appendingPathComponent("house-rules.md"),
                                projectNotes: { home.appendingPathComponent("projects/\($0).md") }, today: "2026-11-25")
        return (files, home)
    }

    func testRememberWritesTheConfirmedLineAndRefusesDuplicates() throws {
        let (files, home) = try files()
        XCTAssertEqual(files.remember("Run the seed script with --dry-run first", scope: .repo("demo")), .done)
        XCTAssertEqual(files.read(home.appendingPathComponent("wiki/learned.md")),
                       "# Lessons\n\n## To review\n\n- 2026-11-25 [demo] Run the seed script with --dry-run first\n")
        XCTAssertEqual(files.remember("run the seed script with --dry-run first.", scope: .all), .duplicate("your lessons"))
        XCTAssertEqual(files.remember("Tests never sleep", scope: .all), .duplicate("your house rules"))
    }

    func testPromoteToHouseRulesAndToNotes() throws {
        let (files, home) = try files()
        _ = files.remember("Prefer small commits.", scope: .all)
        _ = files.remember("Use port 8000.", scope: .repo("demo"))
        let waiting = files.list()
        XCTAssertEqual(files.promote(waiting[0]), .done)
        XCTAssertEqual(files.promote(waiting[1]), .done)
        XCTAssertEqual(files.read(home.appendingPathComponent("house-rules.md")), "# House rules\n\n- Tests never sleep.\n\n## Learned\n\n- Prefer small commits.\n")
        XCTAssertEqual(files.read(home.appendingPathComponent("projects/demo.md")), "# demo\n\n## Learned\n\n- Use port 8000.\n")
        XCTAssertEqual(files.list().map(\.section), [.accepted, .accepted])
        XCTAssertEqual(files.promote(waiting[0]), .changedOnDisk, "a lesson already moved is not kept twice")
    }

    func testDeleteAfterAnEditElsewhereWritesNothing() throws {
        let (files, home) = try files()
        _ = files.remember("Prefer small commits.", scope: .all)
        let lesson = files.list()[0]
        let file = home.appendingPathComponent("wiki/learned.md")
        try "# Lessons\n\n## To review\n\n- 2026-11-25 [all] Prefer small, focused commits.\n".write(to: file, atomically: true, encoding: .utf8)
        XCTAssertEqual(files.delete(lesson), .changedOnDisk)
        XCTAssertTrue(files.read(file).contains("small, focused"))
    }

    func testDuplicates() {
        let sources = [("your house rules", "# House rules\n\n- British spelling in prose.\n"), ("your lessons", fixture)]
        XCTAssertEqual(Lessons.duplicate(of: "british spelling in prose", in: sources), "your house rules")
        XCTAssertEqual(Lessons.duplicate(of: "Run the seed script with --dry-run before writing!", in: sources), "your lessons")
        XCTAssertNil(Lessons.duplicate(of: "Something new.", in: sources))
    }
}
