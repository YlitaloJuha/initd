import XCTest

/// First launch: the repo scan, and reading what the tools say about themselves.
final class FirstLaunchTests: XCTestCase {
    private var root: URL!
    private let fm = FileManager.default

    override func setUpWithError() throws {
        root = fm.temporaryDirectory.appendingPathComponent("initd-first-\(UUID().uuidString)").standardizedFileURL
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? fm.removeItem(at: root)
    }

    private func repo(_ path: String, head: String = "ref: refs/heads/main\n") throws {
        let git = root.appendingPathComponent(path).appendingPathComponent(".git")
        try fm.createDirectory(at: git, withIntermediateDirectories: true)
        try head.write(to: git.appendingPathComponent("HEAD"), atomically: true, encoding: .utf8)
    }

    private func names(_ found: [RepoScan.Found]) -> [String] {
        // The temporary folder is reached through /var or /private/var, so compare what follows the test's folder.
        found.map { url in
            let parts = url.url.pathComponents
            let start = (parts.firstIndex(of: root.lastPathComponent) ?? parts.count - 1) + 1
            return parts[start...].joined(separator: "/")
        }
    }

    // MARK: Scan

    func testFindsReposBeyondTwoFolders() throws {
        try repo("a")
        try repo("work/b")
        try repo("work/deeper/c")
        XCTAssertEqual(names(RepoScan.scan(root)), ["a", "work/b", "work/deeper/c"])
    }

    func testSkipsDependencyAndHiddenFolders() throws {
        try repo("node_modules/pkg")
        try repo(".hidden/x")
        try repo("app/node_modules")
        try repo("tools/build/y")
        XCTAssertEqual(names(RepoScan.scan(root)), [])
    }

    func testNestedReposHaveTheirOwnGitTarget() throws {
        try repo("outer")
        try repo("outer/vendor")
        let found = RepoScan.scan(root)
        XCTAssertEqual(names(found), ["outer", "outer/vendor"])
        let path = root.appendingPathComponent("outer/vendor/README.md").path
        XCTAssertEqual(ReaderPaths.owner(of: path, among: found.map { $0.url.path }), root.appendingPathComponent("outer/vendor").path)
        XCTAssertNil(ReaderPaths.owner(of: root.appendingPathComponent("notes.md").path, among: found.map { $0.url.path }))
    }

    func testTheRootCanBeARepoAndStillHoldOthers() throws {
        try repo("")
        try repo("inner")
        XCTAssertEqual(names(RepoScan.scan(root)).sorted(), ["", "inner"])
    }

    func testReadsTheBranchOrADetachedHead() throws {
        try repo("a")
        try repo("b", head: "0123456789abcdef\n")
        XCTAssertEqual(RepoScan.scan(root).map(\.branch), ["main", "0123456"])
    }

    func testEmptyFolderHasNoRepos() {
        XCTAssertEqual(RepoScan.scan(root), [])
        XCTAssertEqual(WorkspaceState.of(root: root, scanned: true, repoCount: 0), .ready)
        XCTAssertEqual(WorkspaceState.of(root: root, scanned: false, repoCount: 0), .scanning)
        XCTAssertEqual(WorkspaceState.of(root: nil, scanned: true, repoCount: 3), .noWorkspace)
        XCTAssertEqual(WorkspaceState.of(root: root, scanned: true, repoCount: 2), .ready)
    }

    func testOpeningADeepFolderContinuesDiscoveryWithoutFollowingLinks() throws {
        try repo("services/data/src/api")
        let folder = root.appendingPathComponent("services/data/src/api")
        let link = root.appendingPathComponent("alias")
        try fm.createSymbolicLink(at: link, withDestinationURL: folder)
        XCTAssertTrue(RepoScan.scan(root, entryBudget: 1).isEmpty)
        XCTAssertEqual(names(RepoScan.along(folder, under: root)), ["services/data/src/api"])
        XCTAssertTrue(RepoScan.along(link, under: root).isEmpty)
        XCTAssertTrue(RepoScan.along(root.deletingLastPathComponent(), under: root).isEmpty)
    }

    func testLinkedWorktreeAndIdenticalNames() throws {
        try repo("one/api")
        let worktree = root.appendingPathComponent("two/api")
        try fm.createDirectory(at: worktree, withIntermediateDirectories: true)
        let git = root.appendingPathComponent(".metadata")
        try fm.createDirectory(at: git, withIntermediateDirectories: true)
        try "gitdir: ../../.metadata\n".write(to: worktree.appendingPathComponent(".git"), atomically: true, encoding: .utf8)
        try "ref: refs/heads/linked\n".write(to: git.appendingPathComponent("HEAD"), atomically: true, encoding: .utf8)
        let found = RepoScan.scan(root)
        XCTAssertEqual(names(found), ["one/api", "two/api"])
        XCTAssertEqual(found.map(\.branch), ["main", "linked"])
    }

    // MARK: Requirements

    func testClaudeVersionAndSignIn() {
        let version = Requirements.Output(status: 0, output: "2.1.332 (Claude Code)\n")
        XCTAssertEqual(Requirements.claude(version: version, auth: .init(status: 0, output: #"{"loggedIn": true, "authMethod": "claude.ai"}"#)), .ready("2.1.332"))
        XCTAssertEqual(Requirements.claude(version: version, auth: .init(status: 1, output: #"{"loggedIn": false}"#)), .signedOut)
        // An older CLI that has no `auth status`: installed, sign-in unknown.
        XCTAssertEqual(Requirements.claude(version: version, auth: .init(status: 1, output: "", error: "error: unknown command 'auth'")), .unclear("2.1.332"))
        XCTAssertEqual(Requirements.claude(version: .init(status: -1, output: ""), auth: nil), .missing)
        XCTAssertEqual(Requirements.claude(version: .init(status: 127, output: ""), auth: nil), .missing)
    }

    func testGitHubSignIn() {
        let current = "github.com\n  ✓ Logged in to github.com account tess (keyring)\n  - Active account: true\n"
        XCTAssertEqual(Requirements.github(.init(status: 0, output: current)), .ready("tess"))
        let older = "github.com\n  ✓ Logged in to github.com as tess (/Users/dev/.config/gh/hosts.yml)\n"
        XCTAssertEqual(Requirements.github(.init(status: 0, output: "", error: older)), .ready("tess"))
        XCTAssertEqual(Requirements.github(.init(status: 1, output: "", error: "You are not logged into any GitHub hosts. To log in, run: gh auth login")), .signedOut)
        XCTAssertEqual(Requirements.github(.init(status: 127, output: "", error: "env: gh: No such file or directory")), .missing)
    }

    func testGitVersion() {
        XCTAssertEqual(Requirements.git(.init(status: 0, output: "git version 2.39.5 (Apple Git-154)\n")), .ready("2.39.5"))
        XCTAssertEqual(Requirements.git(.init(status: 127, output: "")), .missing)
    }

    func testEveryProblemSaysWhatToDo() {
        for tool in Requirements.Tool.allCases {
            for state in [Requirements.State.missing, .signedOut] where !(tool == .git && state == .signedOut) {
                XCTAssertNotNil(Requirements.command(tool, state), "\(tool) \(state)")
                XCTAssertFalse(Requirements.line(tool, state).isEmpty)
            }
            XCTAssertNil(Requirements.command(tool, .ready(nil)))
        }
    }
}
