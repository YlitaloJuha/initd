import XCTest

/// The Push button runs git in code. These run the real thing on a temporary repo with a local bare remote.
final class PushTests: XCTestCase {
    private var root: URL!
    private var repo: URL { root.appendingPathComponent("work") }
    private var remote: URL { root.appendingPathComponent("remote.git") }

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("initd-push-\(UUID().uuidString)")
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

    // MARK: Pushing

    func testAPushWithoutUpstreamSetsIt() async throws {
        try git(["switch", "-q", "-c", "feat/x"])
        try commit("a.txt", "a\n")
        let outcome = await Push.run(runner(repo))
        XCTAssertEqual(outcome, Push.Outcome(ok: true, lines: ["Pushed feat/x → origin · 1 commit"]))
        XCTAssertEqual(try git(["rev-parse", "--abbrev-ref", "@{upstream}"]), "origin/feat/x")
        XCTAssertEqual(try git(["rev-parse", "feat/x"], in: remote), try git(["rev-parse", "HEAD"]))
    }

    func testASecondPushSaysThereIsNothingToPush() async throws {
        try commit("a.txt", "a\n")
        try commit("b.txt", "b\n")
        let first = await Push.run(runner(repo))
        XCTAssertEqual(first.text, "Pushed main → origin · 2 commits")
        let second = await Push.run(runner(repo))
        XCTAssertEqual(second, Push.Outcome(ok: true, lines: ["Nothing to push: main is up to date with origin."]))
        XCTAssertEqual(try git(["rev-list", "--count", "@{upstream}..HEAD"]), "0")
    }

    func testUncommittedFilesAreMentionedAndNotPushed() async throws {
        try commit("a.txt", "a\n")
        try "changed\n".write(to: repo.appendingPathComponent("README.md"), atomically: true, encoding: .utf8)
        try "new\n".write(to: repo.appendingPathComponent("new.txt"), atomically: true, encoding: .utf8)
        let outcome = await Push.run(runner(repo))
        XCTAssertEqual(outcome.lines, ["Pushed main → origin · 1 commit", "2 uncommitted files were not pushed; press Commit first."])
        XCTAssertEqual(try git(["show", "main:README.md"], in: remote), "# demo")
    }

    func testARejectedPushShowsWhy() async throws {
        // Someone else pushes to main first.
        let other = root.appendingPathComponent("other")
        try git(["clone", "-q", remote.path, other.path], in: root)
        try "theirs\n".write(to: other.appendingPathComponent("theirs.txt"), atomically: true, encoding: .utf8)
        try git(["add", "-A"], in: other)
        try git(["commit", "-q", "-m", "Theirs"], in: other)
        try git(["push", "-q"], in: other)

        try commit("mine.txt", "mine\n")
        try "uncommitted\n".write(to: repo.appendingPathComponent("draft.txt"), atomically: true, encoding: .utf8)
        let outcome = await Push.run(runner(repo))
        XCTAssertFalse(outcome.ok)
        XCTAssertEqual(outcome.lines.count, 1, "after a failure, committing is not the next step")
        XCTAssertTrue(outcome.text.hasPrefix("Push failed: [rejected] main -> main"), outcome.text)
    }

    func testNoOriginMeansNoPush() async throws {
        try git(["remote", "remove", "origin"])
        let outcome = await Push.run(runner(repo))
        XCTAssertEqual(outcome, Push.Outcome(ok: false, lines: ["Push failed: this repo has no remote called origin."]))
    }

    func testADetachedHeadIsNotPushed() async throws {
        try git(["switch", "-q", "--detach"])
        let outcome = await Push.run(runner(repo))
        XCTAssertEqual(outcome, Push.Outcome(ok: false, lines: ["Not on a branch, so there is nothing to push."]))
    }

    // MARK: Text

    func testOutcomeText() {
        XCTAssertEqual(Push.pushedLine(branch: "feat/readme-steps", remote: "origin", commits: 2), "Pushed feat/readme-steps → origin · 2 commits")
        XCTAssertEqual(Push.pushedLine(branch: "a", remote: "upstream", commits: 1), "Pushed a → upstream · 1 commit")
        XCTAssertNil(Push.uncommittedLine(0))
        XCTAssertEqual(Push.uncommittedLine(1), "1 uncommitted file was not pushed; press Commit first.")
    }

    func testFirstErrorLinePrefersWhatWentWrong() {
        let rejected = """
        To /tmp/remote.git
         ! [rejected]        main -> main (fetch first)
        error: failed to push some refs to '/tmp/remote.git'
        hint: Updates were rejected because the remote contains work that you do not
        """
        XCTAssertEqual(Push.firstErrorLine(rejected), "[rejected] main -> main (fetch first)")
        XCTAssertEqual(Push.firstErrorLine("fatal: could not read Username for 'https://github.com': terminal prompts disabled\n"), "could not read Username for 'https://github.com': terminal prompts disabled")
        XCTAssertEqual(Push.firstErrorLine("Running checks…\nremote: error: GH006: Protected branch update failed\n"), "GH006: Protected branch update failed")
        XCTAssertEqual(Push.firstErrorLine("something odd\n"), "something odd")
        XCTAssertEqual(Push.firstErrorLine(""), "git push failed.")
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
        return result.text
    }

    private func commit(_ file: String, _ text: String) throws {
        try text.write(to: repo.appendingPathComponent(file), atomically: true, encoding: .utf8)
        try git(["add", file])
        try git(["commit", "-q", "-m", "Add \(file)"])
    }
}
