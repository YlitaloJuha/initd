import XCTest

/// The home repo's rules for the repos: read and merged, written back, forbidden files found in paths and shell
/// commands, and commit messages checked.
final class RepoPolicyTests: XCTestCase {
    private let json = Data("""
    { "defaults": { "forbiddenFiles": ["AGENTS.md", "*.local.json"], "commitSummaries": true, "skills": ["review-pr"],
                    "wiki": "wiki", "keepWikiUp": true },
      "repos": { "demo": { "skills": ["release-notes"], "wiki": "wiki/demo" },
                 "plc-line": { "forbiddenFiles": [], "commitSummaries": false, "skills": null } } }
    """.utf8)

    func testDefaultsAndARepoLaidOverThem() {
        let other = RepoPolicy.load(json, repo: "other")
        XCTAssertEqual(other.forbiddenFiles, ["AGENTS.md", "*.local.json"])
        XCTAssertEqual(other.skills, ["review-pr"])
        XCTAssertEqual(other.wiki, "wiki")
        XCTAssertTrue(other.keepWikiUp)

        let demo = RepoPolicy.load(json, repo: "demo")
        XCTAssertEqual(demo.skills, ["release-notes"])
        XCTAssertEqual(demo.wiki, "wiki/demo")
        XCTAssertEqual(demo.forbiddenFiles, ["AGENTS.md", "*.local.json"], "not overridden, so the default stays")

        let plc = RepoPolicy.load(json, repo: "plc-line")
        XCTAssertEqual(plc.forbiddenFiles, [])
        XCTAssertFalse(plc.commitSummaries)
        XCTAssertNil(plc.skills, "null is all skills")
    }

    func testNoFileOrABrokenOneIsTheDefaults() {
        XCTAssertEqual(RepoPolicy.load(nil, repo: "demo"), RepoPolicy())
        XCTAssertEqual(RepoPolicy.load(Data("not json".utf8), repo: "demo"), RepoPolicy())
        XCTAssertTrue(RepoPolicy().commitSummaries)
        XCTAssertTrue(RepoPolicy().forbiddenFiles.isEmpty)
    }

    func testWritingOneEntryKeepsTheRest() throws {
        var demo = RepoPolicy.load(json, repo: "demo")
        demo.forbiddenFiles = ["CLAUDE.local.md"]
        let written = try XCTUnwrap(RepoPolicy.updating(json, repo: "demo", with: demo))
        XCTAssertEqual(RepoPolicy.load(written, repo: "demo").forbiddenFiles, ["CLAUDE.local.md"])
        XCTAssertEqual(RepoPolicy.load(written, repo: "other").forbiddenFiles, ["AGENTS.md", "*.local.json"])
        XCTAssertFalse(RepoPolicy.load(written, repo: "plc-line").commitSummaries)

        var defaults = RepoPolicy()
        defaults.wiki = "notes"
        let fresh = try XCTUnwrap(RepoPolicy.updating(nil, repo: nil, with: defaults))
        XCTAssertEqual(RepoPolicy.load(fresh, repo: "any").wiki, "notes")
    }

    func testForbiddenPaths() {
        let policy = RepoPolicy(forbiddenFiles: ["AGENTS.md", "*.local.json", "docs/private/*"])
        XCTAssertEqual(policy.forbidden("/r/demo/AGENTS.md", root: "/r/demo"), "AGENTS.md")
        XCTAssertEqual(policy.forbidden("/r/demo/sub/agents.md", root: "/r/demo"), "AGENTS.md", "any folder, any case")
        XCTAssertEqual(policy.forbidden("/r/demo/.claude/settings.local.json", root: "/r/demo"), "*.local.json")
        XCTAssertEqual(policy.forbidden("/r/demo/docs/private/plan.md", root: "/r/demo"), "docs/private/*")
        XCTAssertNil(policy.forbidden("/r/demo/README.md", root: "/r/demo"))
        XCTAssertNil(policy.forbidden("/r/demo/AGENTS.md.bak", root: "/r/demo"))
    }

    func testShellCommandsThatWouldWriteAForbiddenFile() {
        let policy = RepoPolicy(forbiddenFiles: ["AGENTS.md"])
        for writing in ["echo hi > AGENTS.md", "cat x >> AGENTS.md", "echo hi >AGENTS.md", "touch AGENTS.md", "cp CLAUDE.md AGENTS.md",
                        "mv notes.md docs/AGENTS.md", "git mv CLAUDE.md AGENTS.md", "echo x | tee AGENTS.md", "cd a && touch AGENTS.md"] {
            XCTAssertEqual(policy.forbiddenWrite(in: writing, root: "/r/demo"), "AGENTS.md", writing)
        }
        for fine in ["cat AGENTS.md", "rm AGENTS.md", "git rm AGENTS.md", "cp AGENTS.md CLAUDE.md", "grep x AGENTS.md", "ls 2>&1", "echo AGENTS.md"] {
            XCTAssertNil(policy.forbiddenWrite(in: fine, root: "/r/demo"), fine)
        }
        XCTAssertNil(RepoPolicy().forbiddenWrite(in: "touch AGENTS.md", root: "/r/demo"))
    }

    /// Forbidden files reach the CLI as deny rules too, so they hold in every permission mode.
    func testForbiddenFilesBecomeDenyRules() throws {
        var inputs = SessionInputs(repoName: "demo", repoPath: "/Users/dev/demo", homePath: "/Users/dev/home", readOnly: nil)
        inputs.policy = RepoPolicy(forbiddenFiles: ["AGENTS.md", "docs/private/*"])
        let settings = try XCTUnwrap(SessionAssembler.launch(inputs).settingsJSON)
        for rule in ["Edit(**/AGENTS.md)", "Write(**/AGENTS.md)", "Edit(docs/private/*)", "Write(docs/private/*)"] {
            XCTAssertTrue(settings.contains(rule), rule)
        }
        XCTAssertNil(SessionAssembler.launch(SessionInputs(repoName: "demo", repoPath: "/Users/dev/demo", homePath: nil, readOnly: nil)).settingsJSON)
    }

    /// The one-click home repo starts with rules that read: commit summaries on, the wiki folder, all skills.
    func testTheTemplateHomeRepoStartsWithWorkingRules() throws {
        let file = try XCTUnwrap(HomeSetup.files.first { $0.path == RepoPolicy.fileName })
        let policy = RepoPolicy.load(Data(file.text.utf8), repo: "any")
        XCTAssertTrue(policy.commitSummaries)
        XCTAssertEqual(policy.wiki, "wiki")
        XCTAssertTrue(policy.keepWikiUp)
        XCTAssertNil(policy.skills)
        XCTAssertEqual(policy.forbiddenFiles, [])
    }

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
