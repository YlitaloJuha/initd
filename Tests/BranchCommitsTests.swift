import XCTest

/// Commits as the Changes list reads them, and commit messages checked against the summary rule.
final class BranchCommitsTests: XCTestCase {
    func testBranchCommitsParse() {
        let output = "a1b2c3d\u{1f}Round cart totals per line\u{1f}Totals no longer drift by a cent.\n\u{1e}\n"
            + "e4f5a6b\u{1f}Fix typo\u{1f}\u{1e}\n"
        XCTAssertEqual(BranchCommits.parse(output), [
            BranchCommit(hash: "a1b2c3d", subject: "Round cart totals per line", body: "Totals no longer drift by a cent."),
            BranchCommit(hash: "e4f5a6b", subject: "Fix typo", body: ""),
        ])
        XCTAssertEqual(BranchCommits.parse(""), [])
    }

    func testCommitMessages() {
        XCTAssertEqual(CommitMessageCheck.problems("Round cart totals per line\n\nTotals no longer drift by a cent on long carts."), [])
        XCTAssertEqual(CommitMessageCheck.problems("Fix"), ["no sentences on what changed and why"])
        XCTAssertTrue(CommitMessageCheck.problems(String(repeating: "x", count: 80) + "\n\nWhy.").contains { $0.contains("over 72") })
        XCTAssertTrue(CommitMessageCheck.problems("Update files\n\n- src/cart.ts\n- src/money.ts\n- tests/cart.test.ts").contains { $0.contains("lists files") })
        XCTAssertFalse(CommitMessageCheck.listsFiles("Rounds each line first.\nThe totals test covers yen."))
        XCTAssertTrue(CommitMessageCheck.reword("abc1234", problems: ["no subject"]).contains("--amend"))
    }
}
