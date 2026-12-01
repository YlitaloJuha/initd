import XCTest

final class FileLogTests: XCTestCase {
    private let rs = "\u{1e}", us = "\u{1f}"

    /// Three commits, newest first: an edit, the rename that gave the file its name, and the commit that added it.
    private var output: String {
        rs + "c3c3c3c3\(us)Aiko\(us)1700000300\(us)Round in cents\n\nM\tsrc/cart.ts\n"
            + rs + "b2b2b2b2\(us)Tess\(us)1700000200\(us)Rename basket to cart\n\nR091\tsrc/basket.ts\tsrc/cart.ts\n"
            + rs + "a1a1a1a1\(us)Tess\(us)1700000100\(us)Add the basket\n\nA\tsrc/basket.ts\n"
    }

    func testReadsEachCommitWithTheFilesNameThen() {
        let list = FileLog.revisions(output, path: "src/cart.ts")
        XCTAssertEqual(list.map(\.short), ["c3c3c3c", "b2b2b2b", "a1a1a1a"])
        XCTAssertEqual(list.map(\.path), ["src/cart.ts", "src/cart.ts", "src/basket.ts"])
        XCTAssertEqual(list[1].oldPath, "src/basket.ts")
        XCTAssertEqual(list.map(\.change), ["M", "R", "A"])
        XCTAssertEqual(list[0].author, "Aiko")
        XCTAssertEqual(list[0].subject, "Round in cents")
        XCTAssertEqual(list[2].date, Date(timeIntervalSince1970: 1_700_000_100))
    }

    func testACommitWithoutAStatusLineKeepsTheNameBeforeIt() {
        let merge = rs + "d4d4d4d4\(us)Aiko\(us)1700000400\(us)Merge branch 'fix'\n\n" + output
        let list = FileLog.revisions(merge, path: "src/cart.ts")
        XCTAssertEqual(list.first?.path, "src/cart.ts")
        XCTAssertEqual(list.count, 4)
    }

    func testIgnoresWhatIsNotARecord() {
        XCTAssertEqual(FileLog.revisions("", path: "a").count, 0)
        XCTAssertEqual(FileLog.revisions(rs + "garbage\n", path: "a").count, 0)
    }

    func testOneRowOpensItsCommitsChangeUnderTheNameItHadThen() {
        let list = FileLog.revisions(output, path: "src/cart.ts")
        let rename = FileLog.change(list[1])
        XCTAssertEqual(rename.sides, .commit(hash: "b2b2b2b2", subject: "Rename basket to cart"))
        XCTAssertEqual(rename.file, "src/cart.ts")
        XCTAssertEqual(rename.oldFile, "src/basket.ts")
        XCTAssertEqual(FileLog.change(list[2]).file, "src/basket.ts")
    }

    func testTwoRowsCompareOlderWithNewerWhicheverWasPickedFirst() {
        let list = FileLog.revisions(output, path: "src/cart.ts")
        let subject = FileLog.compare(list[0], list[2], in: list)
        XCTAssertEqual(subject, FileLog.compare(list[2], list[0], in: list))
        XCTAssertEqual(subject.sides, .versions(from: "a1a1a1a1", to: "c3c3c3c3"))
        XCTAssertEqual(subject.file, "src/cart.ts")
        XCTAssertEqual(subject.oldFile, "src/basket.ts")
        XCTAssertEqual(subject.arguments, ["diff", "--no-color", DiffSubject.wholeFile, "-M", "a1a1a1a1", "c3c3c3c3", "--", "src/basket.ts", "src/cart.ts"])
        XCTAssertEqual(subject.label, "a1a1a1a…c3c3c3c")
        XCTAssertFalse(subject.followsDisk)
    }

    func testARowAgainstTheFileAsItIsNow() {
        let list = FileLog.revisions(output, path: "src/cart.ts")
        let subject = FileLog.compareWithCurrent(list[0], currentPath: "src/cart.ts")
        XCTAssertEqual(subject.arguments, ["diff", "--no-color", DiffSubject.wholeFile, "-M", "c3c3c3c3", "--", "src/cart.ts"])
        XCTAssertEqual(subject.label, "c3c3c3c…now")
        XCTAssertEqual(subject.detail, "commit c3c3c3c compared with the file as it is now")
    }

    func testVersionsSurviveSavingTheTab() throws {
        let subject = DiffSubject(.versions(from: "a1", to: nil), file: "x.ts", oldFile: "y.ts")
        let back = try JSONDecoder().decode(DiffSubject.self, from: JSONEncoder().encode(subject))
        XCTAssertEqual(back, subject)
    }

    func testAsksGitToFollowRenames() {
        let arguments = FileLog.arguments(path: "src/cart.ts", limit: 10)
        XCTAssertTrue(arguments.contains("--follow"))
        XCTAssertTrue(arguments.contains("--max-count=10"))
        XCTAssertEqual(arguments.suffix(2), ["--", "src/cart.ts"])
    }
}
