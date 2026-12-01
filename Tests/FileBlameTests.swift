import XCTest

/// The gutter's blame: a whole file's `git blame --porcelain` as blocks of lines from one commit.
final class FileBlameTests: XCTestCase {
    private let aiko = "4f1e2d3c4b5a69788796a5b4c3d2e1f001122334"
    private let ben = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678"
    private let zero = String(repeating: "0", count: 40)

    private var porcelain: String {
        """
        \(aiko) 1 1 2
        author Aiko
        author-mail <aiko@example.com>
        author-time 1799395200
        author-tz +0900
        committer Aiko
        summary Round totals per currency
        filename src/cart.ts
        \texport function lineTotal() {
        \(aiko) 2 2
        \t  return 1;
        \(zero) 3 3 1
        author Not Committed Yet
        author-time 1800000000
        summary Version of src/cart.ts from src/cart.ts
        filename src/cart.ts
        \t  // mine
        \(ben) 3 4 1
        author Ben
        author-time 1790000000
        summary Start the cart
        previous 0000000 src/basket.ts
        filename src/basket.ts
        \t}
        \(aiko) 9 5 1
        filename src/cart.ts
        \t
        """
    }

    func testBlocksGroupLinesFromOneCommit() throws {
        let blame = try XCTUnwrap(FileBlame(porcelain: porcelain))
        XCTAssertEqual(blame.blocks.map(\.lines), [1...2, 3...3, 4...4, 5...5])
        XCTAssertEqual(blame.blocks.map { $0.commit?.author }, ["Aiko", nil, "Ben", "Aiko"])
        XCTAssertEqual(blame.lineCount, 5)
        XCTAssertEqual(blame.blocks[0].commit?.shortHash, "4f1e2d3")
        XCTAssertEqual(blame.blocks[0].commit?.summary, "Round totals per currency")
        XCTAssertEqual(blame.blocks[2].commit?.filename, "src/basket.ts", "the name the file had in that commit, for its diff")
        XCTAssertEqual(blame.blocks[3].commit, blame.blocks[0].commit, "a commit described once is known again later")
    }

    func testFindingTheBlockOfALine() throws {
        let blame = try XCTUnwrap(FileBlame(porcelain: porcelain))
        XCTAssertEqual(blame.block(containing: 2)?.lines, 1...2)
        XCTAssertEqual(blame.blockIndex(containing: 4), 2)
        XCTAssertNil(blame.block(containing: 6))
        XCTAssertNil(blame.block(containing: 0))
    }

    func testNothingUsableIsNil() {
        XCTAssertNil(FileBlame(porcelain: "fatal: no such path 'x' in HEAD"))
        XCTAssertNil(FileBlame(porcelain: ""))
    }

    func testLabelsAndThePopover() throws {
        let utc = TimeZone(identifier: "UTC")!
        let blame = try XCTUnwrap(FileBlame(porcelain: porcelain))
        XCTAssertEqual(FileBlame.label(blame.blocks[0].commit, timeZone: utc).date, "8 Jan 2027")
        XCTAssertEqual(FileBlame.label(blame.blocks[0].commit, timeZone: utc).author, "Aiko")
        XCTAssertEqual(FileBlame.label(nil).date, "Not committed")
        let tip = TipText.blame(blame.blocks[0], now: Date(timeIntervalSince1970: 1_800_000_000), timeZone: utc)
        XCTAssertEqual(tip.title, "Round totals per currency")
        XCTAssertEqual(tip.lines, ["4f1e2d3 · Aiko · 8 Jan 2027, 08:00 (7d ago)", "Lines 1–2"])
        XCTAssertEqual(tip.note, "Click to see this commit's changes to the file")
        XCTAssertEqual(TipText.blame(blame.blocks[1]).title, "Not committed yet")
        XCTAssertEqual(TipText.blame(blame.blocks[1]).lines, ["Line 3 changed since the last commit"])
    }

    func testArgumentsBlameTheEditorsTextWhenGiven() {
        XCTAssertEqual(FileBlame.arguments(path: "src/cart.ts", contents: false), ["-c", "core.quotepath=off", "blame", "--porcelain", "--", "src/cart.ts"])
        XCTAssertEqual(FileBlame.arguments(path: "a.ts", contents: true).suffix(4), ["--contents", "-", "--", "a.ts"])
    }
}
