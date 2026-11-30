import XCTest

final class FileHistoryTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    func testLogLinesBecomeCommits() {
        let output = "a1b2c3d\u{1f}Aiko\u{1f}1799989200\u{1f}Fix the cart: round yen\nbadline\n"
        XCTAssertEqual(FileHistory.commits(output), [FileHistory.Commit(hash: "a1b2c3d", author: "Aiko", date: Date(timeIntervalSince1970: 1_799_989_200),
                                                                        subject: "Fix the cart: round yen")])
    }

    func testShortlogGivesAuthorsMostFirst() {
        let authors = FileHistory.authors("    12\tAiko Tanaka\n     3\tBen\n")
        XCTAssertEqual(authors.map(\.name), ["Aiko Tanaka", "Ben"])
        XCTAssertEqual(authors.map(\.commits), [12, 3])
    }

    func testBlameOfACommittedLine() {
        let porcelain = """
        4f1e2d3c4b5a69788796a5b4c3d2e1f001122334 42 42 1
        author Aiko
        author-mail <aiko@example.com>
        author-time 1799395200
        author-tz +0900
        summary Round totals per currency
        filename src/cart.ts
        \tconst total = round(sum)
        """
        let blame = FileHistory.blame(porcelain)
        XCTAssertEqual(blame?.commit?.hash, "4f1e2d3")
        XCTAssertEqual(blame?.commit?.author, "Aiko")
        XCTAssertEqual(blame?.commit?.subject, "Round totals per currency")
        let tip = TipText.blame(TipDetail("Line 42, column 3"), line: 42, blame, now: now)
        XCTAssertEqual(tip.lines, ["Line 42 last changed 7d ago by Aiko", "· Round totals per currency (4f1e2d3)"])
    }

    func testBlameOfAnUncommittedLineAndOfNothing() {
        let uncommitted = FileHistory.blame("0000000000000000000000000000000000000000 3 3 1\nauthor Not Committed Yet\n")
        XCTAssertEqual(uncommitted?.uncommitted, true)
        XCTAssertEqual(TipText.blame(TipDetail("Line 3"), line: 3, uncommitted).lines, ["Line 3 has changes not committed yet"])
        XCTAssertNil(FileHistory.blame("fatal: not a git repository"))
        XCTAssertEqual(TipText.blame(TipDetail("Line 3"), line: 3, nil).lines, [])
    }

    func testFileHistoryNamesTheLastChangeAndTheAuthors() {
        let last = FileHistory.Commit(hash: "a1b2c3d", author: "Aiko", date: now.addingTimeInterval(-3 * 3600), subject: "Round yen")
        let tip = TipText.history(TipDetail("cart.ts", lines: ["src"]), last: last, commits: 17,
                                  authors: [("Aiko", 9), ("Ben", 5), ("Cleo", 2), ("Dev", 1)], now: now)
        XCTAssertEqual(tip.lines, ["src", "Last changed 3h ago by Aiko", "· Round yen (a1b2c3d)",
                                   "17 commits by Aiko (9), Ben (5), Cleo (2) and 1 other"])
    }

    func testOneAuthorIsNotNamedTwiceAndNewFilesSaySo() {
        let last = FileHistory.Commit(hash: "a1b2c3d", author: "Aiko", date: now.addingTimeInterval(-90), subject: "Add it")
        XCTAssertEqual(TipText.history(TipDetail("a"), last: last, commits: 2, authors: [("Aiko", 2)], now: now).lines,
                       ["Last changed 1m ago by Aiko", "· Add it (a1b2c3d)", "2 commits"])
        XCTAssertEqual(TipText.history(TipDetail("a"), last: nil, commits: 0, authors: []).lines, ["Not committed yet"])
        XCTAssertEqual(TipText.history(TipDetail("a"), last: nil, commits: 0, authors: [], tracked: false).lines, [])
    }
}
