import XCTest

/// The Pull Requests tool window's rules: the list's filters, search and row wording; a pull request read in full
/// from `gh pr view`; the git behind its diffs and Check out; and the words and `gh` calls of what publishes.
/// No `gh`, git or model is run here.
final class PRToolWindowTests: XCTestCase {
    private let now = ISO8601DateFormatter().date(from: "2026-11-24T12:00:00Z")!
    private let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()

    private func page(_ file: String) throws -> PRPage {
        try PRPage.decode(Data(contentsOf: root.appendingPathComponent(file))).get()
    }

    private func everything() throws -> [PullRequest] {
        try ["scripts/fixture-prs.json", "scripts/fixtures/pull-requests/merged.json", "scripts/fixtures/pull-requests/closed.json"]
            .flatMap { try page($0).requests }
    }

    private func details() throws -> PRDetails {
        let data = try Data(contentsOf: root.appendingPathComponent("scripts/fixtures/pull-requests/example-demo-12.json"))
        return try XCTUnwrap(PRDetails.decode(data, repo: "example/demo"))
    }

    // MARK: The list

    func testTheListReadsStateAndBranch() throws {
        let open = try page("scripts/fixture-prs.json").requests
        XCTAssertTrue(open.allSatisfy { $0.state == .open })
        XCTAssertEqual(open.first { $0.number == 12 }?.headRef, "chore/ci-cache")
        XCTAssertEqual(open.first { $0.number == 6 }?.crossRepository, true)
        XCTAssertEqual(try page("scripts/fixtures/pull-requests/merged.json").requests.map(\.state), [.merged, .merged, .merged])
        XCTAssertEqual(try page("scripts/fixtures/pull-requests/closed.json").requests.map(\.state), [.closed])
    }

    func testStateFilterAndNewestUpdateFirst() throws {
        let all = try everything()
        let open = PRList.rows(all, filter: .init(), viewer: "tess", now: now)
        XCTAssertEqual(open.map(\.request.number), [15, 6, 11, 10, 13, 7, 12, 16, 9])
        XCTAssertEqual(PRList.rows(all, filter: .init(state: .merged), viewer: "tess", now: now).map(\.request.number), [8, 5, 4])
        XCTAssertEqual(PRList.rows(all, filter: .init(state: .closed), viewer: "tess", now: now).map(\.request.number), [14])
    }

    func testMineAndReviewRequested() throws {
        let all = try everything()
        XCTAssertEqual(PRList.rows(all, filter: .init(mine: true), viewer: "tess", now: now).map(\.request.number), [15, 11, 10, 7, 9])
        XCTAssertEqual(PRList.rows(all, filter: .init(reviewRequested: true), viewer: "tess", now: now).map(\.request.number), [12, 16],
                       "asked directly, or through a team GitHub says you are in")
        XCTAssertEqual(PRList.rows(all, filter: .init(mine: true, reviewRequested: true), viewer: "tess", now: now), [])
        XCTAssertEqual(PRList.rows(all, filter: .init(mine: true), viewer: "TESS", now: now).count, 5, "logins compare case-insensitively")
    }

    func testSearchFindsTitleAuthorBranchRepoAndNumber() throws {
        let all = try everything()
        func found(_ search: String) -> [Int] { PRList.rows(all, filter: .init(search: search), viewer: "tess", now: now).map(\.request.number) }
        XCTAssertEqual(found("cache"), [12])
        XCTAssertEqual(found("CACHE ci"), [12], "every word must match, in any case")
        XCTAssertEqual(found("jonas"), [13, 16])
        XCTAssertEqual(found("invoice"), [7, 16], "titles and branches")
        XCTAssertEqual(found("billing"), [6, 13, 7, 16], "the repo's name and titles")
        XCTAssertEqual(found("readme-steps"), [9], "the branch")
        XCTAssertEqual(found("#12"), [12])
        XCTAssertEqual(found("12"), [12])
        XCTAssertEqual(found("#99"), [])
        XCTAssertEqual(found("  "), found(""), "blank is no search")
        XCTAssertEqual(found("tídy"), [15], "accents do not matter")
    }

    func testRowWording() throws {
        let rows = Dictionary(uniqueKeysWithValues: PRList.rows(try everything(), filter: .init(), viewer: "tess", now: now).map { ($0.request.number, $0) })
        let ci = try XCTUnwrap(rows[12])
        XCTAssertEqual(ci.number, "demo#12", "two repos in the list: numbers say which")
        XCTAssertEqual(ci.author, "aiko")
        XCTAssertEqual(ci.branch, "chore/ci-cache")
        XCTAssertEqual(ci.checks, .passed)
        XCTAssertEqual(ci.checksText, "Checks passed")
        XCTAssertEqual(ci.review?.text, "review requested from you 2 days ago")
        XCTAssertEqual(ci.review?.tone, .strong)
        XCTAssertEqual(ci.reviewShort, PRDesk.Fact(text: "your review", tone: .strong))
        XCTAssertEqual(rows[16]?.reviewShort?.text, "your review", "through your team")
        XCTAssertEqual(rows[10]?.reviewShort, PRDesk.Fact(text: "approved", tone: .good))
        XCTAssertEqual(rows[7]?.reviewShort, PRDesk.Fact(text: "changes requested", tone: .strong), "on your own: yours to answer")
        XCTAssertEqual(rows[11]?.reviewShort?.text, "waiting on jonas")
        XCTAssertEqual(rows[13]?.reviewShort?.text, "draft")
        XCTAssertNil(rows[15]?.reviewShort, "no review required")
        XCTAssertEqual(ci.updated, "21h")
        XCTAssertEqual(ci.updatedDetail, "Updated 21 hours ago")
        XCTAssertEqual(ci.spoken, "Cache dependencies in CI, demo#12 by aiko, checks passed, review requested from you 2 days ago, updated 21 hours ago")
        XCTAssertEqual(rows[11]?.author, "you")
        XCTAssertEqual(rows[11]?.checksText, "1 of 4 checks failed")
        XCTAssertEqual(rows[13]?.checksText, "No checks")

        let merged = PRList.rows(try everything(), filter: .init(state: .merged), viewer: "tess", now: now)
        XCTAssertEqual(merged.first?.review?.text, "approved by aiko", "merged ones say only how the review ended")
        let demoOnly = PRList.rows(try page("scripts/fixture-prs.json").requests.filter { $0.repoName == "demo" }, filter: .init(), viewer: "tess", now: now)
        XCTAssertEqual(demoOnly.first { $0.request.number == 12 }?.number, "#12", "one repo: the number alone")
        let fromDemo = Dictionary(uniqueKeysWithValues: PRList.rows(try everything(), filter: .init(), viewer: "tess", now: now, home: "demo").map { ($0.request.number, $0.number) })
        XCTAssertEqual(fromDemo[12], "#12", "the repo in front needs no name")
        XCTAssertEqual(fromDemo[16], "billing#16")
    }

    func testEmptyListSaysWhy() {
        XCTAssertEqual(PRList.empty(.init(), loaded: 0), "No open pull requests involve you.")
        XCTAssertEqual(PRList.empty(.init(state: .merged, search: " cache "), loaded: 3), "No merged pull requests match “cache”.")
        XCTAssertEqual(PRList.empty(.init(mine: true), loaded: 3), "None of the open pull requests are yours.")
        XCTAssertEqual(PRList.empty(.init(reviewRequested: true), loaded: 3), "No open pull requests ask for your review.")
        XCTAssertEqual(PRList.empty(.init(mine: true, reviewRequested: true), loaded: 3), "Nothing is both yours and waiting for your review.")
    }

    // MARK: One pull request in full

    func testDetailsReadGhPrView() throws {
        let pr = try details()
        XCTAssertEqual(pr.id, "example/demo#12")
        XCTAssertEqual(pr.author, "aiko")
        XCTAssertEqual(pr.branches, "main ← chore/ci-cache")
        XCTAssertEqual(pr.headOid, "9b2e4d6f8a0c1e3b5d7f9a2c4e6b8d0f1a3c5e7b")
        XCTAssertEqual(pr.files, [.init(path: ".github/workflows/ci.yml", change: .modified, additions: 14, deletions: 2)])
        XCTAssertEqual(pr.commits.map(\.headline), ["Cache pip and npm downloads in CI", "Key the cache on both lockfiles"])
        XCTAssertEqual(pr.commits.first?.short, "5d2a8c4")
        XCTAssertEqual(pr.commits.first?.author, "aiko")
        XCTAssertEqual(pr.checks.map(\.name), ["build", "test", "lint"])
        XCTAssertEqual(pr.checks.first?.workflow, "CI")
        XCTAssertEqual(pr.checksText, "3 checks passed")
        XCTAssertEqual(pr.overallChecks, .passed)
        XCTAssertEqual(pr.reviewers, [.init(name: "jonas", state: .commented), .init(name: "tess", state: .requested)])
        XCTAssertEqual(pr.conversation.map(\.author), ["jonas", "aiko", "jonas"], "comments and reviews in the order written")
        XCTAssertEqual(pr.conversation.last?.kind, .reviewed)
        XCTAssertEqual(pr.labels, ["ci"])
        XCTAssertNil(pr.mergedAt)
        XCTAssertTrue(pr.complete)
        XCTAssertEqual(pr.stateText, "Open")
        XCTAssertEqual(pr.opened(now: now), "aiko opened this 3 days ago")
    }

    func testDetailsTolerateWhatGitHubLeavesOut() throws {
        let json = #"""
        {"number": 3, "title": "T", "url": "https://github.com/o/r/pull/3", "state": "MERGED", "mergedAt": "2026-11-20T10:00:00Z",
         "closedAt": "0001-01-01T00:00:00Z", "isCrossRepository": true, "headRepositoryOwner": {"login": "fork"}, "headRefName": "fix",
         "baseRefName": "main", "statusCheckRollup": [{"__typename": "StatusContext", "context": "ci/jenkins", "state": "ERROR"},
           {"__typename": "CheckRun", "name": "test", "status": "IN_PROGRESS", "conclusion": ""}],
         "reviewRequests": [{"__typename": "Team", "name": "Billing reviewers", "slug": "billing"}, {"__typename": "User", "login": "aiko"}],
         "latestReviews": [{"author": {"login": "aiko"}, "state": "CHANGES_REQUESTED"}, {"author": {"login": "me"}, "state": "COMMENTED"}],
         "reviews": [{"author": {"login": "aiko"}, "state": "COMMENTED", "body": "  "}], "author": {"login": "me"}}
        """#
        let pr = try XCTUnwrap(PRDetails.decode(Data(json.utf8), repo: "o/r"))
        XCTAssertEqual(pr.state, .merged)
        XCTAssertNil(pr.closedAt, "Go's zero time is no time")
        XCTAssertEqual(pr.branches, "main ← fork:fix")
        XCTAssertEqual(pr.checks.map(\.state), [.failed, .running])
        XCTAssertEqual(pr.checksText, "1 of 2 checks failed")
        XCTAssertEqual(pr.reviewers, [.init(name: "billing", isTeam: true, state: .requested), .init(name: "aiko", state: .requested)],
                       "asked again after asking for changes: the request is what waits; the author is no reviewer")
        XCTAssertEqual(pr.conversation, [], "a review with no words holds only line comments")
        XCTAssertEqual(pr.stateText, "Merged")
        XCTAssertNil(PRDetails.decode(Data("{}".utf8), repo: "o/r"))
        XCTAssertNil(PRDetails.decode(Data("not json".utf8), repo: "o/r"))
    }

    func testDetailsFromTheListComeFirst() throws {
        let request = try XCTUnwrap(try page("scripts/fixture-prs.json").requests.first { $0.number == 7 })
        let pr = PRDetails(summary: request)
        XCTAssertFalse(pr.complete)
        XCTAssertEqual(pr.files.count, request.files.count)
        XCTAssertEqual(pr.reviewers.map(\.name), ["aiko"])
        XCTAssertEqual(pr.reviewers.first?.state, .changesRequested)
        XCTAssertEqual(pr.checksText, "1 check failed")
        XCTAssertEqual(pr.commits, [])
        XCTAssertEqual(pr.branches, "main ← feat/invoice-retry")
    }

    func testAskingGhForOnePullRequest() {
        let arguments = PRDetailsQuery.arguments(number: 12, repo: "example/demo")
        XCTAssertEqual(Array(arguments.prefix(5)), ["pr", "view", "12", "--repo", "example/demo"])
        XCTAssertEqual(arguments[5], "--json")
        for field in ["headRefOid", "baseRefOid", "commits", "statusCheckRollup", "reviewRequests", "latestReviews", "comments"] {
            XCTAssertTrue(arguments[6].split(separator: ",").contains(Substring(field)), field)
        }
    }

    func testConversationPage() throws {
        let page = try details().conversationPage(now: now)
        XCTAssertTrue(page.hasPrefix("# Cache dependencies in CI #12\n\naiko opened this 3 days ago · `main ← chore/ci-cache` · [Open on GitHub](https://github.com/example/demo/pull/12)"))
        XCTAssertTrue(page.contains("### jonas commented · 2 days ago\n\nNice. Does the key change when a lockfile does?"))
        XCTAssertTrue(page.contains("### jonas reviewed · 2 days ago"))
        XCTAssertLessThan(try XCTUnwrap(page.range(of: "Adds `actions/cache`")).lowerBound, try XCTUnwrap(page.range(of: "### jonas commented")).lowerBound,
                          "the description opens the conversation")
    }

    func testAFileOnGitHubIsItsDiffAnchor() throws {
        // printf '.github/workflows/ci.yml' | shasum -a 256
        let url = try details().gitHubURL(for: ".github/workflows/ci.yml")
        XCTAssertEqual(url.absoluteString, "https://github.com/example/demo/pull/12/files#diff-b803fcb7f17ed9235f1e5cb1fcd2f5d3b2838429d4368ae4c57ce4436577f03f")
    }

    // MARK: Git

    func testDiffSidesAreFetchedOnlyWhenMissing() {
        XCTAssertEqual(PRGit.headSource(number: 12, head: "chore/ci-cache", oid: "abc", present: true), .commit("abc"))
        XCTAssertEqual(PRGit.headSource(number: 12, head: "chore/ci-cache", oid: "abc", present: false), .fetch([
            ["fetch", "--no-tags", "--quiet", "origin", "refs/pull/12/head"],
            ["fetch", "--no-tags", "--quiet", "origin", "refs/heads/chore/ci-cache"],
        ]), "the pull request's own ref first, then the branch by name")
        XCTAssertEqual(PRGit.baseSource(base: "main", oid: "", present: true), .fetch([["fetch", "--no-tags", "--quiet", "origin", "refs/heads/main"]]))
        XCTAssertEqual(DiffSubject(.pullRequest(number: 12, base: "b", head: "h", branches: ""), file: "a b.txt").arguments,
                       ["diff", "--no-color", DiffSubject.wholeFile, "-M", "b...h", "--", "a b.txt"])
    }

    func testCheckOut() {
        XCTAssertEqual(PRGit.checkout(number: 12, head: "chore/ci-cache", crossRepository: false, existsLocally: false), [
            ["fetch", "--no-tags", "--quiet", "origin", "chore/ci-cache"],
            ["switch", "-c", "chore/ci-cache", "--track", "origin/chore/ci-cache"],
        ])
        XCTAssertEqual(PRGit.checkout(number: 12, head: "chore/ci-cache", crossRepository: false, existsLocally: true).last, ["switch", "chore/ci-cache"])
        XCTAssertEqual(PRGit.checkout(number: 6, head: "main", crossRepository: true, existsLocally: false), [
            ["fetch", "--no-tags", "--quiet", "origin", "refs/pull/6/head"],
            ["switch", "-c", "pr/6", "FETCH_HEAD"],
        ], "a fork's branch gets a name of its own, so it never lands on yours")
        for steps in [PRGit.checkout(number: 1, head: "x", crossRepository: false, existsLocally: false), PRGit.checkout(number: 1, head: "x", crossRepository: true, existsLocally: true)] {
            for step in steps {
                XCTAssertTrue(GitPolicy.autoAllows("git " + step.joined(separator: " "), remote: false), "\(step) is routine git")
            }
        }
    }

    func testCheckOutProblemsInWords() {
        let local = "error: Your local changes to the following files would be overwritten by checkout:\n\tREADME.md\n\tsrc/cart.ts\nPlease commit your changes or stash them before you switch branches.\nAborting\n"
        XCTAssertEqual(PRGit.problem(local, branch: "chore/ci-cache"),
                       "Your uncommitted changes to README.md, src/cart.ts would be overwritten. Commit them first, then check out again.")
        XCTAssertEqual(PRGit.problem("fatal: 'chore/ci-cache' is already used by worktree at '/w/x'\n", branch: "chore/ci-cache"),
                       "chore/ci-cache is checked out in another worktree.")
        XCTAssertEqual(PRGit.problem("\nfatal: couldn't find remote ref chore/x\n", branch: "chore/x"), "git said: couldn't find remote ref chore/x")
        XCTAssertEqual(PRGit.problem("", branch: "x"), "git stopped without saying why.")
    }

    // MARK: What publishes

    func testReviewNeedsWordsWhereGitHubDoes() {
        XCTAssertNil(PRReview.problem(.approve, body: "", isAuthor: false, isOpen: true))
        XCTAssertEqual(PRReview.problem(.approve, body: "", isAuthor: true, isOpen: true), "You can't approve your own pull request.")
        XCTAssertEqual(PRReview.problem(.requestChanges, body: "  ", isAuthor: false, isOpen: true), "Say what should change first.")
        XCTAssertEqual(PRReview.problem(.comment, body: "", isAuthor: true, isOpen: true), "Write the comment first.")
        XCTAssertNil(PRReview.problem(.comment, body: "Thanks", isAuthor: true, isOpen: true))
        XCTAssertEqual(PRReview.problem(.comment, body: "Thanks", isAuthor: false, isOpen: false), "Only an open pull request can be reviewed.")
    }

    func testReviewCalls() {
        XCTAssertEqual(PRReview.arguments(.approve, number: 12, repo: "example/demo", body: " "), ["pr", "review", "12", "--repo", "example/demo", "--approve"])
        XCTAssertEqual(PRReview.arguments(.requestChanges, number: 12, repo: "example/demo", body: "Fix the key\n"),
                       ["pr", "review", "12", "--repo", "example/demo", "--request-changes", "--body", "Fix the key"])
        XCTAssertEqual(PRReview.confirmation(.approve, number: 12, viewer: "tess").title, "Approve #12 on GitHub?")
        XCTAssertTrue(PRReview.confirmation(.comment, number: 12, viewer: "tess").message.contains("published as tess"))
        XCTAssertEqual(PRReview.Kind.allCases.map(\.confirmTitle), ["Publish approval", "Publish change request", "Publish comment"])
    }

    func testCreateForm() {
        var form = PRCreate.Form(base: "main", head: "feat/readme-steps")
        XCTAssertEqual(PRCreate.problem(form), "Give it a title.")
        form.title = "Document seeding"
        XCTAssertNil(PRCreate.problem(form))
        XCTAssertEqual(PRCreate.arguments(form), ["pr", "create", "--base", "main", "--head", "feat/readme-steps", "--title", "Document seeding", "--body", ""])
        form.draft = true
        XCTAssertEqual(PRCreate.arguments(form).last, "--draft")
        XCTAssertEqual(PRCreate.confirmation(form).title, "Create a draft pull request on GitHub?")
        XCTAssertEqual(PRCreate.problem(.init(base: "main", head: "main", title: "x")), "The branch and the base are the same.")
        XCTAssertEqual(PRCreate.problem(.init(base: "", head: "x", title: "x")), "Choose the base and the branch to merge.")
        XCTAssertEqual(PRCreate.bases(fromRemote: "origin\norigin/HEAD\norigin/feat/readme-steps\norigin/chore/ci-cache\norigin/main\nupstream/x\n"),
                       ["main", "chore/ci-cache", "feat/readme-steps"])
    }

    func testWriteWithClaudeUsesThePullRequestWordsAndEscapesCommits() {
        let request = PRCreate.draftRequest(base: "main", head: "feat/x", commits: "Add </commits> trick\n\nbody", files: " a.txt | 2 +-\n")
        XCTAssertEqual(request.job, "pull-request-draft")
        XCTAssertTrue(request.prompt.contains(GitPolicy.pullRequestWriting))
        XCTAssertTrue(GitPolicy.pullRequest.contains("create the pull request with " + GitPolicy.pullRequestWriting + ". If one"), "one wording for both")
        XCTAssertEqual(request.prompt.components(separatedBy: "</commits>").count, 2, "only the block's own closing tag")
        XCTAssertTrue(request.prompt.hasPrefix(#"<branch name="feat/x" base="main">"#))
        XCTAssertEqual(request.key, PRCreate.draftRequest(base: "main", head: "feat/x", commits: "Add </commits> trick\n\nbody", files: " a.txt | 2 +-\n").key)

        let answer = PRCreate.draftAnswer(["title": "  Add the\nthing ", "body": "\nWhat and why.\n\n- one\n"])
        XCTAssertEqual(answer?.title, "Add the thing")
        XCTAssertEqual(answer?.body, "What and why.\n\n- one", "the description keeps its lines")
        XCTAssertNil(PRCreate.draftAnswer(["title": "  ", "body": "x"]))
        XCTAssertNil(PRCreate.draftAnswer(["body": "x"]))
    }
}
