import XCTest

final class CommitPlanTests: XCTestCase {
    private typealias File = CommitPlan.File

    private let cart = File(path: "src/cart.ts", status: "M")
    private let docs = File(path: "docs/rounding.md", status: "A")
    private let gone = File(path: "old.txt", status: "D")
    private let fresh = File(path: "notes/new.md", status: "U")

    func testTrackedChangesStartTickedAndUnversionedFilesDoNot() {
        XCTAssertTrue(CommitPlan.startsTicked(cart))
        XCTAssertTrue(CommitPlan.startsTicked(docs))
        XCTAssertTrue(CommitPlan.startsTicked(gone))
        XCTAssertFalse(CommitPlan.startsTicked(fresh))
        XCTAssertEqual(CommitPlan.Group.of("U"), .unversioned)
        XCTAssertEqual(CommitPlan.Group.of("R"), .changes)
    }

    func testAGroupsBoxReadsAllSomeOrNone() {
        let files = [cart, docs]
        XCTAssertEqual(CommitPlan.tick(of: files, ticked: ["src/cart.ts", "docs/rounding.md"]), .all)
        XCTAssertEqual(CommitPlan.tick(of: files, ticked: ["src/cart.ts"]), .some)
        XCTAssertEqual(CommitPlan.tick(of: files, ticked: []), .none)
        XCTAssertEqual(CommitPlan.tick(of: [], ticked: []), .none)
    }

    func testTicksSurviveARefreshNewFilesGetTheirDefaultAndGoneFilesDrop() {
        let known: Set = ["src/cart.ts", "docs/rounding.md", "notes/new.md"]
        let ticked: Set = ["notes/new.md"] // the user unticked cart and docs and ticked the new file
        let now = [cart, fresh, gone] // docs was committed elsewhere; old.txt is newly deleted
        XCTAssertEqual(CommitPlan.update(ticked: ticked, known: known, files: now), ["notes/new.md", "old.txt"])
    }

    func testACommitAddsThenCommitsOnlyTheTickedFiles() {
        let commands = CommitPlan.commands(message: "  Round each line to cents\n\nTotals no longer drift.\n", files: [cart, docs, gone, fresh],
                                           ticked: ["src/cart.ts", "old.txt", "notes/new.md"], amend: false)
        XCTAssertEqual(commands, [
            ["add", "--all", "--", "src/cart.ts", "old.txt", "notes/new.md"],
            ["commit", "-m", "Round each line to cents\n\nTotals no longer drift.", "--", "src/cart.ts", "old.txt", "notes/new.md"],
        ])
    }

    func testAmending() {
        XCTAssertEqual(CommitPlan.commands(message: "Fix", files: [cart], ticked: ["src/cart.ts"], amend: true)?.last,
                       ["commit", "--amend", "-m", "Fix", "--", "src/cart.ts"])
        XCTAssertEqual(CommitPlan.commands(message: "Better words", files: [cart], ticked: [], amend: true),
                       [["commit", "--amend", "--only", "-m", "Better words"]], "nothing ticked: only the message changes")
    }

    func testNothingToCommit() {
        XCTAssertNil(CommitPlan.commands(message: "  \n ", files: [cart], ticked: ["src/cart.ts"], amend: false), "no message")
        XCTAssertNil(CommitPlan.commands(message: "Fix", files: [cart], ticked: [], amend: false), "nothing ticked")
        XCTAssertNil(CommitPlan.commands(message: "Fix", files: [cart], ticked: ["elsewhere.ts"], amend: false), "a tick for a file no longer changed")
    }

    func testWhatThePanelSaysAfterwards() {
        XCTAssertEqual(CommitPlan.done(files: 1, amend: false), "Committed 1 file")
        XCTAssertEqual(CommitPlan.done(files: 3, amend: false), "Committed 3 files")
        XCTAssertEqual(CommitPlan.done(files: 2, amend: true), "Amended the last commit with 2 files")
        XCTAssertEqual(CommitPlan.done(files: 0, amend: true), "Amended the last commit's message")
    }
}
