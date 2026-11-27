import XCTest

/// Sessions on a branch of their own: where the worktree goes, how git is asked, what a branch may be called, and
/// what counts as leaving the branch.
final class SessionWorktreeTests: XCTestCase {
    func testPathAndArguments() {
        XCTAssertEqual(SessionWorktree.path(repo: "/r/demo", branch: "fix/cart"), "/r/demo/.claude/worktrees/fix-cart")
        XCTAssertEqual(SessionWorktree.addArguments(branch: "fix-cart", path: "/r/demo/.claude/worktrees/fix-cart", base: "main"),
                       ["worktree", "add", "-b", "fix-cart", "/r/demo/.claude/worktrees/fix-cart", "main"])
        XCTAssertEqual(SessionWorktree.removeArguments(path: "/w"), ["worktree", "remove", "/w"])
        XCTAssertFalse(SessionWorktree.removeArguments(path: "/w").contains("--force"))
    }

    func testExcludeIsAddedOnce() {
        XCTAssertEqual(SessionWorktree.excluding(""), "/.claude/worktrees/\n")
        XCTAssertEqual(SessionWorktree.excluding("# git ls-files\n*.log"), "# git ls-files\n*.log\n/.claude/worktrees/\n")
        XCTAssertNil(SessionWorktree.excluding("*.log\n/.claude/worktrees/\n"))
        XCTAssertNil(SessionWorktree.excluding(".claude/worktrees/\n"))
    }

    func testGitDirOfAWorktree() {
        XCTAssertEqual(SessionWorktree.gitDir(dotGitFile: "gitdir: /r/demo/.git/worktrees/fix\n", in: "/r/demo/.claude/worktrees/fix"),
                       "/r/demo/.git/worktrees/fix")
        XCTAssertEqual(SessionWorktree.gitDir(dotGitFile: "gitdir: ../../../.git/worktrees/fix", in: "/r/demo/.claude/worktrees/fix"),
                       "/r/demo/.git/worktrees/fix")
        XCTAssertNil(SessionWorktree.gitDir(dotGitFile: "nonsense", in: "/r"))
    }

    func testSuggestedBranchNames() {
        XCTAssertEqual(SessionWorktree.suggestedBranch(from: "Fix the cart rounding for yen", taken: []), "fix-cart-rounding-yen")
        XCTAssertEqual(SessionWorktree.suggestedBranch(from: "Can you add a health check endpoint please?", taken: []), "add-health-check-endpoint")
        XCTAssertEqual(SessionWorktree.suggestedBranch(from: "Päivitä README", taken: []), "paivita-readme")
        XCTAssertEqual(SessionWorktree.suggestedBranch(from: "", taken: []), "session")
        XCTAssertEqual(SessionWorktree.suggestedBranch(from: "Fix it", taken: ["fix", "fix-2"]), "fix-3")
        XCTAssertLessThanOrEqual(SessionWorktree.suggestedBranch(from: "internationalisation localisation documentation reorganisation", taken: []).count, 32)
    }

    func testBranchNameProblems() {
        XCTAssertNil(SessionWorktree.problem(with: "fix/cart-rounding", taken: []))
        XCTAssertNotNil(SessionWorktree.problem(with: "", taken: []))
        XCTAssertNotNil(SessionWorktree.problem(with: "fix cart", taken: []))
        for bad in ["-x", "/x", "x/", "x.", "x.lock", "a..b", "a//b", "a@{b", "@", "a/.b", "a~1", "a^", "a:b", "a?", "a*", "a[b", "a\\b"] {
            XCTAssertNotNil(SessionWorktree.problem(with: bad, taken: []), bad)
        }
        XCTAssertEqual(SessionWorktree.problem(with: "main", taken: ["main"]), "A branch called main exists already.")
    }

    func testLeavingTheBranch() {
        let branch = "fix-cart"
        for leaving in ["git switch main", "git checkout main", "git checkout -b other", "git switch -c other", "cd x && git checkout develop",
                        "git -C . switch main", "git switch -", "git checkout --orphan x"] {
            XCTAssertTrue(SessionWorktree.leavesBranch(leaving, branch: branch), leaving)
        }
        for staying in ["git checkout -- src/cart.ts", "git checkout .", "git switch fix-cart", "git checkout fix-cart", "git status",
                        "git restore src/cart.ts", "git checkout main -- src/cart.ts", "git switch --help", "echo git checkout"] {
            XCTAssertFalse(SessionWorktree.leavesBranch(staying, branch: branch), staying)
        }
    }

    func testSessionsSharingACheckoutTakeTurns() {
        let running = [(id: "a", workingCopy: "/r/demo", readOnly: false), (id: "w", workingCopy: "/r/demo/.claude/worktrees/x", readOnly: false)]
        XCTAssertEqual(SessionOrder.blocking("b", workingCopy: "/r/demo", readOnly: false, running: running), "a")
        XCTAssertNil(SessionOrder.blocking("a", workingCopy: "/r/demo", readOnly: false, running: running), "not by itself")
        XCTAssertNil(SessionOrder.blocking("c", workingCopy: "/r/demo/.claude/worktrees/y", readOnly: false, running: running))
        XCTAssertNil(SessionOrder.blocking("r", workingCopy: "/r/demo", readOnly: true, running: running), "read-only never waits")
        XCTAssertNil(SessionOrder.blocking("b", workingCopy: "/r/demo", readOnly: false,
                                           running: [(id: "r", workingCopy: "/r/demo", readOnly: true)]), "nor makes others wait")
    }
}
