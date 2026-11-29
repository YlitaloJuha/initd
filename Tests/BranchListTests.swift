import XCTest

/// The Branches tool window: what it reads from git, how it groups and filters, and the rules for its actions.
final class BranchListTests: XCTestCase {
    // MARK: Parsing

    private func record(_ fields: String...) -> String { fields.joined(separator: "\u{1f}") + "\u{1e}\n" }

    func testRefsAreParsedLocalAndRemote() {
        let output = record("refs/heads/feat/readme-steps", "aaa", "*", "origin/feat/readme-steps", "ahead 2", "/ws/demo", "2 days ago", "Add working notes")
            + record("refs/heads/main", "bbb", " ", "origin/main", "behind 1", "", "3 days ago", "Start the shop")
            + record("refs/remotes/origin/HEAD", "ccc", " ", "", "", "", "3 days ago", "Start the shop")
            + record("refs/remotes/origin/fix/cart-rounding", "ddd", " ", "", "", "", "a week ago", "Round line totals; per item")
            + record("refs/remotes/team/aiko/spike", "eee", " ", "", "", "", "1 hour ago", "Try tax rules")
        let refs = BranchList.refs(output, remotes: ["origin", "team/aiko"])
        XCTAssertEqual(refs.map(\.name), ["feat/readme-steps", "main", "origin/fix/cart-rounding", "team/aiko/spike"])
        XCTAssertEqual(refs[0], BranchRef(ref: "refs/heads/feat/readme-steps", name: "feat/readme-steps", remote: nil, sha: "aaa", isCurrent: true,
                                          upstream: "origin/feat/readme-steps", ahead: 2, behind: 0, upstreamGone: false,
                                          worktree: "/ws/demo", age: "2 days ago", subject: "Add working notes"))
        XCTAssertEqual(refs[1].behind, 1)
        XCTAssertFalse(refs[1].isCurrent)
        XCTAssertNil(refs[1].worktree)
        XCTAssertEqual(refs[2].remote, "origin")
        XCTAssertEqual(refs[2].shortName, "fix/cart-rounding")
        XCTAssertEqual(refs[2].subject, "Round line totals; per item")
        // A remote with a slash in its name is told apart from a branch with one.
        XCTAssertEqual(refs[3].remote, "team/aiko")
        XCTAssertEqual(refs[3].shortName, "spike")
        XCTAssertEqual(BranchList.refs("", remotes: []), [])
    }

    func testTracking() {
        XCTAssertTrue(BranchList.tracking("ahead 2, behind 1") == (2, 1, false))
        XCTAssertTrue(BranchList.tracking("behind 4") == (0, 4, false))
        XCTAssertTrue(BranchList.tracking("gone") == (0, 0, true))
        XCTAssertTrue(BranchList.tracking("") == (0, 0, false))
    }

    func testWorktreesFromPorcelain() {
        let porcelain = """
        worktree /ws/demo
        HEAD 1111111111111111111111111111111111111111
        branch refs/heads/feat/readme-steps

        worktree /ws/demo/.claude/worktrees/fix-totals
        HEAD 2222222222222222222222222222222222222222
        branch refs/heads/fix/totals
        locked

        worktree /ws/old
        HEAD 3333333333333333333333333333333333333333
        detached
        prunable gitdir file points to non-existent location

        """
        let trees = BranchList.worktrees(porcelain)
        XCTAssertEqual(trees, [
            Worktree(path: "/ws/demo", head: "1111111111111111111111111111111111111111", branch: "feat/readme-steps", isMain: true, isLocked: false, isPrunable: false),
            Worktree(path: "/ws/demo/.claude/worktrees/fix-totals", head: "2222222222222222222222222222222222222222", branch: "fix/totals", isMain: false, isLocked: true, isPrunable: false),
            Worktree(path: "/ws/old", head: "3333333333333333333333333333333333333333", branch: nil, isMain: false, isLocked: false, isPrunable: true),
        ])
        XCTAssertEqual(BranchList.worktrees("worktree /ws/bare.git\nbare\n"), [], "a bare repo has no files to show")
    }

    func testDifferencesFromNameStatus() {
        let output = "M\0src/cart.ts\0R100\0docs/old.md\0docs/new.md\0A\0notes.md\0D\0gone.txt\0"
        XCTAssertEqual(BranchList.differences(output), [
            FileDifference(status: "M", path: "src/cart.ts", oldPath: nil),
            FileDifference(status: "R", path: "docs/new.md", oldPath: "docs/old.md"),
            FileDifference(status: "A", path: "notes.md", oldPath: nil),
            FileDifference(status: "D", path: "gone.txt", oldPath: nil),
        ])
        XCTAssertEqual(BranchList.differences(""), [])
        XCTAssertEqual(BranchList.differences(output)[1].folder, "docs")
    }

    // MARK: Groups and filter

    private func ref(_ name: String, remote: String? = nil, current: Bool = false, upstream: String? = nil, ahead: Int = 0, behind: Int = 0,
                     gone: Bool = false, worktree: String? = nil) -> BranchRef {
        BranchRef(ref: (remote == nil ? "refs/heads/" : "refs/remotes/") + name, name: name, remote: remote, sha: "s", isCurrent: current,
                  upstream: upstream, ahead: ahead, behind: behind, upstreamGone: gone, worktree: worktree, age: "now", subject: "x")
    }

    func testGroupsSortAndFilter() {
        let refs = [ref("main"), ref("feat/b"), ref("Feat/a", current: true),
                    ref("origin/main", remote: "origin"), ref("origin/fix/cart", remote: "origin"), ref("aiko/spike/tax", remote: "aiko")]
        let trees = [Worktree(path: "/ws/demo", head: "h", branch: "Feat/a", isMain: true, isLocked: false, isPrunable: false),
                     Worktree(path: "/ws/demo/.claude/worktrees/fix-totals", head: "h", branch: "fix/totals", isMain: false, isLocked: false, isPrunable: false)]
        let all = BranchList.groups(refs, worktrees: trees, remotes: ["aiko", "origin"], filter: "")
        XCTAssertEqual(all.local.map(\.name), ["Feat/a", "feat/b", "main"])
        XCTAssertEqual(all.remotes.map(\.name), ["aiko", "origin"])
        XCTAssertEqual(all.remotes[1].branches.map(\.shortName), ["fix/cart", "main"])
        XCTAssertEqual(all.remoteCount, 3)
        XCTAssertEqual(all.worktrees.count, 2)

        let cart = BranchList.groups(refs, worktrees: trees, remotes: ["aiko", "origin"], filter: " CART ")
        XCTAssertEqual(cart.local, [])
        XCTAssertEqual(cart.remotes.map(\.name), ["origin"], "a remote without matches is left out")
        XCTAssertEqual(cart.remotes[0].branches.map(\.name), ["origin/fix/cart"])
        XCTAssertEqual(cart.worktrees, [])

        // The remote's own name matches its branches; a worktree matches by branch or folder.
        XCTAssertEqual(BranchList.groups(refs, worktrees: trees, remotes: ["aiko", "origin"], filter: "aiko/").remotes.map(\.name), ["aiko"])
        XCTAssertEqual(BranchList.groups(refs, worktrees: trees, remotes: [], filter: "totals").worktrees.map(\.branch), ["fix/totals"])
        XCTAssertTrue(BranchList.groups(refs, worktrees: trees, remotes: [], filter: "nothing like it").isEmpty)
    }

    // MARK: Sessions in worktrees

    func testSessionsInAWorktree() {
        let repo = "/ws/demo", tree = "/ws/demo/.claude/worktrees/fix-totals"
        var own = SessionRecord(id: "a", repo: repo, workingCopy: tree, branch: "fix/totals", lastUsed: Date(timeIntervalSince1970: 10))
        own.title = "Fix the totals"
        var older = SessionRecord(id: "b", repo: repo, lastUsed: Date(timeIntervalSince1970: 5))
        older.title = "Seed data"
        var newer = SessionRecord(id: "c", repo: repo, lastUsed: Date(timeIntervalSince1970: 20))
        newer.title = "Explain the cart"
        var aside = SessionRecord(id: "d", repo: repo, lastUsed: Date(timeIntervalSince1970: 30), archived: true)
        aside.title = "Put aside"
        let draft = SessionRecord(id: "e", repo: repo)
        // Looks at someone else's branch: it doesn't live on what the folder has checked out.
        var readOnly = SessionRecord(id: "f", repo: repo, lastUsed: Date(timeIntervalSince1970: 40), readOnlyRef: "aiko/login-retry")
        readOnly.title = "Why is the login test flaky?"
        let records = [own, older, newer, aside, draft, readOnly]

        XCTAssertEqual(BranchList.sessions(in: tree + "/", among: records).map(\.id), ["a"])
        XCTAssertEqual(BranchList.sessions(in: repo, among: records).map(\.id), ["c", "b"])
        XCTAssertEqual(BranchList.occupants(BranchList.sessions(in: tree, among: records)), "Fix the totals")
        XCTAssertEqual(BranchList.occupants(BranchList.sessions(in: repo, among: records)), "Explain the cart and 1 more")
        XCTAssertNil(BranchList.occupants([]))
    }

    func testDisplayPath() {
        XCTAssertEqual(BranchList.displayPath("/ws/demo", repo: "/ws/demo/", home: "/Users/dev"), "demo")
        XCTAssertEqual(BranchList.displayPath("/ws/demo/.claude/worktrees/fix-totals", repo: "/ws/demo", home: "/Users/dev"), ".claude/worktrees/fix-totals")
        XCTAssertEqual(BranchList.displayPath("/Users/dev/trees/demo-hotfix", repo: "/ws/demo", home: "/Users/dev"), "~/trees/demo-hotfix")
        XCTAssertEqual(BranchList.displayPath("/ws/demo-2", repo: "/ws/demo", home: "/Users/dev"), "/ws/demo-2")

        XCTAssertTrue(BranchList.folderLabel("/ws/demo", repo: "/ws/demo", home: "/Users/dev") == ("demo", ""))
        XCTAssertTrue(BranchList.folderLabel("/ws/demo/.claude/worktrees/fix-totals", repo: "/ws/demo", home: "/Users/dev") == ("fix-totals", ".claude/worktrees"))
        XCTAssertTrue(BranchList.folderLabel("/Users/dev/trees/demo-hotfix", repo: "/ws/demo", home: "/Users/dev") == ("demo-hotfix", "~/trees"))
        XCTAssertTrue(BranchList.folderLabel("/ws/demo-2", repo: "/ws/demo", home: "/Users/dev") == ("demo-2", "/ws"))
    }

    // MARK: Words

    func testAheadBehindWords() {
        XCTAssertEqual(BranchList.aheadBehind(ref("a", upstream: "origin/a", ahead: 2, behind: 1)), "↑2 ↓1")
        XCTAssertEqual(BranchList.aheadBehind(ref("a", upstream: "origin/a")), "")
        XCTAssertEqual(BranchList.upstreamSentence(ref("a", upstream: "origin/a", ahead: 2)), "2 commits to push to origin/a")
        XCTAssertEqual(BranchList.upstreamSentence(ref("a", upstream: "origin/a", behind: 1)), "1 commit to pull from origin/a")
        XCTAssertEqual(BranchList.upstreamSentence(ref("a", upstream: "origin/a", ahead: 1, behind: 3)), "1 commit to push and 3 to pull, against origin/a")
        XCTAssertEqual(BranchList.upstreamSentence(ref("a", upstream: "origin/a")), "Up to date with origin/a")
        XCTAssertEqual(BranchList.upstreamSentence(ref("a")), "Not pushed yet")
        XCTAssertEqual(BranchList.upstreamSentence(ref("a", upstream: "origin/a", gone: true)), "origin/a was deleted on the remote")
        XCTAssertNil(BranchList.upstreamSentence(ref("origin/a", remote: "origin")))
    }

    func testGitMessagesArePlain() {
        let refused = """
        error: Your local changes to the following files would be overwritten by checkout:
        \tREADME.md
        Please commit your changes or stash them before you switch branches.
        Aborting

        """
        XCTAssertEqual(BranchList.message(refused), "Your local changes to the following files would be overwritten by checkout:\n    README.md\nPlease commit your changes or stash them before you switch branches.")
        XCTAssertEqual(BranchList.message("fatal: 'x' is already used by worktree at '/ws/x'\nhint: use --ignore-other-worktrees\n"), "'x' is already used by worktree at '/ws/x'")
        XCTAssertEqual(BranchList.message(""), "Git didn't say why.")
        XCTAssertEqual(BranchList.message("a\nb\nc", limit: 2), "a\nb\n…")
    }

    // MARK: Rules

    func testWhatEachBranchOffers() {
        XCTAssertEqual(BranchCommand.actions(for: ref("main", current: true)), [.checkout, .newBranch, .showCommits, .compare, .update, .push, .rename, .delete])
        XCTAssertEqual(BranchCommand.actions(for: ref("feat")), [.checkout, .newBranch, .showCommits, .compare, .push, .rename, .delete])
        XCTAssertEqual(BranchCommand.actions(for: ref("origin/x", remote: "origin")), [.checkout, .newBranch, .showCommits, .compare])
    }

    func testWhatWaitsAndWhy() {
        let here = BranchContext(place: "/ws/demo")
        let current = ref("feat", current: true, upstream: "origin/feat", worktree: "/ws/demo")
        let other = ref("main", upstream: "origin/main")
        let elsewhere = ref("fix/totals", worktree: "/ws/demo/.claude/worktrees/fix-totals")

        XCTAssertNil(BranchCommand.reason(.checkout, for: other, in: here))
        XCTAssertEqual(BranchCommand.reason(.checkout, for: current, in: here), "Already checked out")
        XCTAssertEqual(BranchCommand.reason(.checkout, for: elsewhere, in: here), "Checked out in another worktree")
        XCTAssertEqual(BranchCommand.reason(.showCommits, for: current, in: here), "This is the current branch")
        XCTAssertNil(BranchCommand.reason(.update, for: current, in: here))
        XCTAssertEqual(BranchCommand.reason(.update, for: ref("solo", current: true), in: here), "No upstream to update from")
        XCTAssertEqual(BranchCommand.reason(.delete, for: current, in: here), "The current branch can't be deleted")
        XCTAssertEqual(BranchCommand.reason(.delete, for: elsewhere, in: here), "Checked out in another worktree")
        XCTAssertNil(BranchCommand.reason(.delete, for: other, in: here))

        // While Claude works in the repo, checkout, update, delete and push wait; looking and naming don't.
        var working = here
        working.claudeWorking = true
        for action in [BranchAction.checkout, .delete, .push] {
            XCTAssertEqual(BranchCommand.reason(action, for: other, in: working), BranchCommand.claudeWorking, action.rawValue)
        }
        XCTAssertEqual(BranchCommand.reason(.update, for: current, in: working), BranchCommand.claudeWorking)
        for action in [BranchAction.newBranch, .showCommits, .compare, .rename] {
            XCTAssertNil(BranchCommand.reason(action, for: other, in: working), action.rawValue)
        }

        // A session's own worktree stays on its branch.
        let session = BranchContext(sessionWorktree: true, place: "/ws/demo/.claude/worktrees/fix-totals")
        let sessionBranch = ref("fix/totals", current: true, worktree: "/ws/demo/.claude/worktrees/fix-totals")
        XCTAssertEqual(BranchCommand.reason(.checkout, for: other, in: session), "This session's worktree stays on its own branch")
        XCTAssertEqual(BranchCommand.reason(.rename, for: sessionBranch, in: session), "A session works on this branch")

        var pushing = here
        pushing.pushing = true
        XCTAssertEqual(BranchCommand.reason(.push, for: other, in: pushing), "A push is running")
    }

    func testGitArguments() {
        let local = Set(["main", "feat"])
        XCTAssertEqual(BranchCommand.checkout(ref("main"), localNames: local), ["switch", "main"])
        XCTAssertEqual(BranchCommand.checkout(ref("origin/fix/cart", remote: "origin"), localNames: local), ["switch", "--track", "origin/fix/cart"])
        XCTAssertEqual(BranchCommand.checkout(ref("origin/main", remote: "origin"), localNames: local), ["switch", "main"])
        XCTAssertFalse(BranchCommand.checkout(ref("main"), localNames: local).contains { $0.hasPrefix("-f") || $0 == "--force" || $0 == "--discard-changes" })

        XCTAssertEqual(BranchCommand.create("fix/x", from: "origin/main", checkout: true), ["switch", "--no-track", "-c", "fix/x", "origin/main"])
        XCTAssertEqual(BranchCommand.create("fix/x", from: "main", checkout: false), ["branch", "--no-track", "fix/x", "main"])
        XCTAssertEqual(BranchCommand.rename("a", to: "b"), ["branch", "-m", "a", "b"])

        // Force only for an unmerged branch whose box was ticked.
        XCTAssertEqual(BranchCommand.delete("x", unmerged: 0, force: true), ["branch", "-d", "x"])
        XCTAssertEqual(BranchCommand.delete("x", unmerged: 3, force: false), ["branch", "-d", "x"])
        XCTAssertEqual(BranchCommand.delete("x", unmerged: 3, force: true), ["branch", "-D", "x"])

        XCTAssertEqual(BranchCommand.update, ["pull", "--ff-only"])
        XCTAssertEqual(BranchCommand.commits(of: "refs/heads/x").suffix(2), ["HEAD..refs/heads/x", "--"])
    }

    func testHeadings() {
        // Short enough for a row three levels into the tree; the tooltip names the branch.
        XCTAssertEqual(BranchCommand.commitsHeading(0, more: false), "No commits ahead")
        XCTAssertEqual(BranchCommand.commitsHeading(1, more: false), "1 commit ahead")
        XCTAssertEqual(BranchCommand.commitsHeading(50, more: true), "Latest 50 commits ahead")
        XCTAssertEqual(BranchCommand.commitsDetail(1, more: false, current: "feat/readme-steps"), "1 commit ahead of feat/readme-steps")
        XCTAssertEqual(BranchCommand.commitsDetail(0, more: false, current: "main"), "No commits that main does not have")
        XCTAssertEqual(BranchCommand.filesHeading(2), "2 files differ")
        XCTAssertEqual(BranchCommand.filesDetail(2, current: "main"), "2 files differ from main")
        XCTAssertEqual(BranchCommand.filesDetail(0, current: "main"), "Same files as main")
        XCTAssertEqual(BranchCommand.forceDeleteBox(unmerged: 1), "Delete it anyway and lose that commit unless another branch has them")
    }
}

/// The same against real git, on a temporary repo with a local bare remote, so the formats are git's own.
final class BranchGitTests: XCTestCase {
    private var root: URL!
    private var repo: URL { root.appendingPathComponent("work") }
    private var remote: URL { root.appendingPathComponent("remote.git") }

    override func setUpWithError() throws {
        root = URL(fileURLWithPath: ReaderPaths.normal(FileManager.default.temporaryDirectory.appendingPathComponent("initd-branches-\(UUID().uuidString)").path))
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        try git(["init", "-q", "--bare", "-b", "main", remote.path], in: root)
        try git(["init", "-q", "-b", "main"])
        try commit("README.md", "# demo\n")
        try git(["remote", "add", "origin", remote.path])
        try git(["push", "-q", "-u", "origin", "main"])
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    private func load() throws -> (refs: [BranchRef], trees: [Worktree]) {
        let remotes = BranchList.remotes(try git(BranchList.remotesArguments))
        let refs = BranchList.refs(try git(BranchList.refsArguments), remotes: remotes)
        return (refs, BranchList.worktrees(try git(BranchList.worktreesArguments)))
    }

    func testRealRefsWorktreesAndCompare() throws {
        try git(["switch", "-q", "-c", "feat/x"])
        try commit("a.txt", "a\n")
        try commit("b.txt", "b\n")
        try git(["push", "-q", "-u", "origin", "feat/x"])
        try commit("c.txt", "c\n")
        let tree = repo.appendingPathComponent(".claude/worktrees/fix-totals").path
        try git(SessionWorktree.addArguments(branch: "fix/totals", path: tree, base: "main"))

        let (refs, trees) = try load()
        XCTAssertEqual(refs.map(\.name), ["feat/x", "fix/totals", "main", "origin/feat/x", "origin/main"])
        let feat = try XCTUnwrap(refs.first { $0.name == "feat/x" })
        XCTAssertTrue(feat.isCurrent)
        XCTAssertEqual(feat.upstream, "origin/feat/x")
        XCTAssertEqual(feat.ahead, 1)
        XCTAssertEqual(feat.subject, "Add c.txt")
        XCTAssertEqual(feat.worktree.map(ReaderPaths.normal), repo.path)
        XCTAssertEqual(refs.first { $0.name == "fix/totals" }?.worktree.map(ReaderPaths.normal), tree)
        XCTAssertEqual(trees.map { ReaderPaths.normal($0.path) }, [repo.path, tree])
        XCTAssertEqual(trees.map(\.branch), ["feat/x", "fix/totals"])
        XCTAssertEqual(trees.map(\.isMain), [true, false])

        // From main: feat/x has three commits main doesn't, and three files differ.
        try git(["switch", "-q", "main"])
        let log = try git(BranchCommand.commits(of: "refs/heads/feat/x"))
        XCTAssertEqual(BranchCommits.parse(log).map(\.subject), ["Add c.txt", "Add b.txt", "Add a.txt"])
        XCTAssertEqual(BranchList.differences(try git(BranchCommand.compare(with: "refs/heads/feat/x"))).map(\.path), ["a.txt", "b.txt", "c.txt"])
        XCTAssertEqual(try git(BranchCommand.unmerged("refs/heads/feat/x")), "3")
    }

    func testCheckoutRefusesOverLocalChangesAndNeverForces() throws {
        try git(["switch", "-q", "-c", "feat/x"])
        try commit("README.md", "# changed on the branch\n")
        try git(["switch", "-q", "main"])
        try "# mine, not committed\n".write(to: repo.appendingPathComponent("README.md"), atomically: true, encoding: .utf8)

        let (refs, _) = try load()
        let feat = try XCTUnwrap(refs.first { $0.name == "feat/x" })
        let result = Self.run(BranchCommand.checkout(feat, localNames: ["main", "feat/x"]), in: repo)
        XCTAssertFalse(result.ok)
        XCTAssertTrue(BranchList.message(result.error).contains("would be overwritten by checkout"), result.error)
        XCTAssertEqual(try String(contentsOf: repo.appendingPathComponent("README.md"), encoding: .utf8), "# mine, not committed\n")
        XCTAssertEqual(try git(["branch", "--show-current"]), "main")
    }

    func testARemoteBranchChecksOutAsATrackingBranch() throws {
        try git(["switch", "-q", "-c", "fix/cart"])
        try commit("cart.ts", "x\n")
        try git(["push", "-q", "origin", "fix/cart"])
        try git(["switch", "-q", "main"])
        try git(["branch", "-q", "-D", "fix/cart"])

        let (refs, _) = try load()
        let remoteRef = try XCTUnwrap(refs.first { $0.name == "origin/fix/cart" })
        try git(BranchCommand.checkout(remoteRef, localNames: ["main"]))
        XCTAssertEqual(try git(["branch", "--show-current"]), "fix/cart")
        XCTAssertEqual(try git(["rev-parse", "--abbrev-ref", "@{upstream}"]), "origin/fix/cart")
    }

    func testANewBranchFromARemoteDoesNotTrackIt() throws {
        try git(["fetch", "-q"])
        try git(BranchCommand.create("fix/new", from: "origin/main", checkout: true))
        XCTAssertEqual(try git(["branch", "--show-current"]), "fix/new")
        XCTAssertFalse(Self.run(["rev-parse", "--abbrev-ref", "@{upstream}"], in: repo).ok, "its first push sets its own upstream")
    }

    func testDeletingAnUnmergedBranchNeedsTheBox() throws {
        try git(["switch", "-q", "-c", "feat/x"])
        try commit("a.txt", "a\n")
        try git(["switch", "-q", "main"])
        let unmerged = Int(try git(BranchCommand.unmerged("refs/heads/feat/x"))) ?? 0
        XCTAssertEqual(unmerged, 1)

        let refused = Self.run(BranchCommand.delete("feat/x", unmerged: unmerged, force: false), in: repo)
        XCTAssertFalse(refused.ok)
        XCTAssertTrue(BranchList.message(refused.error).contains("not fully merged"), refused.error)
        XCTAssertTrue(try git(["branch", "--list", "feat/x"]).contains("feat/x"))

        try git(BranchCommand.delete("feat/x", unmerged: unmerged, force: true))
        XCTAssertEqual(try git(["branch", "--list", "feat/x"]), "")
    }

    func testPushingABranchThatIsNotCheckedOut() async throws {
        try git(["switch", "-q", "-c", "feat/x"])
        try commit("a.txt", "a\n")
        try git(["switch", "-q", "main"])

        let first = await Push.run(branch: "feat/x", runner(repo))
        XCTAssertEqual(first, Push.Outcome(ok: true, lines: ["Pushed feat/x → origin · 1 commit"]))
        XCTAssertEqual(try git(["rev-parse", "--abbrev-ref", "feat/x@{upstream}"]), "origin/feat/x")
        XCTAssertEqual(try git(["rev-parse", "feat/x"], in: remote), try git(["rev-parse", "feat/x"]))
        XCTAssertEqual(try git(["branch", "--show-current"]), "main", "pushing never checks out")

        try git(["switch", "-q", "feat/x"])
        try commit("b.txt", "b\n")
        try git(["switch", "-q", "main"])
        let second = await Push.run(branch: "feat/x", runner(repo))
        XCTAssertEqual(second.text, "Pushed feat/x → origin · 1 commit")
        let third = await Push.run(branch: "feat/x", runner(repo))
        XCTAssertEqual(third.text, "Nothing to push: feat/x is up to date with origin.")
    }

    // MARK: Helpers

    /// git with the user's own configuration left out (signing, hooks paths, aliases), at a fixed identity.
    private static let environment: [String: String] = {
        var environment = ProcessInfo.processInfo.environment
        environment["GIT_CONFIG_GLOBAL"] = "/dev/null"
        environment["GIT_CONFIG_NOSYSTEM"] = "1"
        environment["GIT_TERMINAL_PROMPT"] = "0"
        for (key, value) in ["NAME": "Tess", "EMAIL": "tess@example.com"] {
            environment["GIT_AUTHOR_\(key)"] = value
            environment["GIT_COMMITTER_\(key)"] = value
        }
        return environment
    }()

    private static func run(_ arguments: [String], in directory: URL) -> Push.GitOutput {
        let process = Process()
        let stdout = Pipe(), stderr = Pipe()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["git"] + arguments
        process.currentDirectoryURL = directory
        process.environment = environment
        process.standardOutput = stdout
        process.standardError = stderr
        process.standardInput = FileHandle.nullDevice
        do { try process.run() } catch { return Push.GitOutput(status: -1, output: "", error: error.localizedDescription) }
        var errorData = Data()
        let group = DispatchGroup()
        group.enter()
        DispatchQueue.global().async {
            errorData = stderr.fileHandleForReading.readDataToEndOfFile()
            group.leave()
        }
        let outputData = stdout.fileHandleForReading.readDataToEndOfFile()
        group.wait()
        process.waitUntilExit()
        return Push.GitOutput(status: process.terminationStatus, output: String(decoding: outputData, as: UTF8.self), error: String(decoding: errorData, as: UTF8.self))
    }

    private func runner(_ directory: URL) -> Push.Git {
        { arguments in Self.run(arguments, in: directory) }
    }

    @discardableResult
    private func git(_ arguments: [String], in directory: URL? = nil) throws -> String {
        let result = Self.run(arguments, in: directory ?? repo)
        guard result.ok else { throw NSError(domain: "git", code: Int(result.status), userInfo: [NSLocalizedDescriptionKey: "git \(arguments.joined(separator: " ")): \(result.error)"]) }
        // Raw output: a parser needs git's trailing separators. Callers compare trimmed text.
        return arguments.first == "for-each-ref" || arguments.contains("-z") || arguments.first == "worktree" || arguments.first == "log"
            ? result.output : result.text
    }

    private func commit(_ file: String, _ text: String) throws {
        try text.write(to: repo.appendingPathComponent(file), atomically: true, encoding: .utf8)
        try git(["add", file])
        try git(["commit", "-q", "-m", "Add \(file)"])
    }
}
