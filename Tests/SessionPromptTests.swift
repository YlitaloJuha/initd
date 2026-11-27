import XCTest

/// The text every session starts with, against golden files in Tests/Golden/system-prompt. Any change in what sessions
/// are told shows up as a diff there. To accept a change on purpose, delete the golden file and run the tests twice.
final class SessionPromptTests: XCTestCase {
    private static let golden = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("Golden/system-prompt")

    private func inputs(readOnly: ReadOnlyBranch? = nil) -> SessionInputs {
        SessionInputs(repoName: "demo", repoPath: "/Users/dev/demo", readOnly: readOnly)
    }

    private func assertGolden(_ name: String, _ prompt: SessionPrompt, file: StaticString = #filePath, line: UInt = #line) throws {
        let url = Self.golden.appendingPathComponent(name + ".txt")
        guard let expected = try? String(contentsOf: url, encoding: .utf8) else {
            try FileManager.default.createDirectory(at: Self.golden, withIntermediateDirectories: true)
            try prompt.text.write(to: url, atomically: true, encoding: .utf8)
            XCTFail("Wrote a new golden file \(name).txt; check it and run again", file: file, line: line)
            return
        }
        XCTAssertEqual(prompt.text, expected, "the \(name) prompt changed", file: file, line: line)
    }

    // MARK: Goldens

    func testWritableSessionInARepo() throws {
        let prompt = SessionAssembler.prompt(inputs())
        try assertGolden("writable", prompt)
        XCTAssertEqual(prompt.parts.map(\.kind), [.gitPolicy])
        XCTAssertTrue(prompt.text.contains("Commit messages:"), "the commit-summaries rule is always on")
    }

    func testReadOnlySession() throws {
        let prompt = SessionAssembler.prompt(inputs(readOnly: ReadOnlyBranch(ref: "origin/chore/ci-cache", author: "Aiko", base: "main")))
        try assertGolden("read-only", prompt)
        XCTAssertEqual(prompt.parts.map(\.kind), [.readOnly])
        XCTAssertFalse(prompt.text.contains("Commit your work"), "read-only sessions get no git policy")
        XCTAssertTrue(prompt.text.contains("git diff main...origin/chore/ci-cache"))
    }

    /// Instructions for a repo live in its own CLAUDE.md, which Claude Code reads itself: initd never adds them.
    func testNothingFromTheRepoIsAddedToThePrompt() {
        let text = SessionAssembler.prompt(inputs()).text
        XCTAssertFalse(text.contains("/Users/dev/demo"))
        XCTAssertFalse(text.contains("CLAUDE.md"))
    }

    // MARK: Launch contract

    func testLaunchArgumentsForAWritableSession() {
        let launch = SessionAssembler.launch(inputs())
        XCTAssertEqual(launch.arguments, ["--append-system-prompt", launch.prompt.text])
        XCTAssertNil(launch.settingsJSON)
    }

    func testLaunchArgumentsForAReadOnlySession() {
        let launch = SessionAssembler.launch(inputs(readOnly: ReadOnlyBranch(ref: "origin/x", author: nil, base: "main")))
        XCTAssertEqual(Array(launch.arguments.prefix(4)), ["--disallowedTools", "Edit", "Write", "NotebookEdit"])
        XCTAssertFalse(launch.arguments.contains("--add-dir"))
    }

    func testOneSettingsObjectMergedFromADictionary() throws {
        let options = LaunchOptions(disableAllHooks: true, model: "claude-haiku-5-5", effort: "low", permissionMode: "plan")
        let launch = SessionAssembler.launch(inputs(), options)
        XCTAssertEqual(launch.arguments.filter { $0 == "--settings" }.count, 1)
        let json = try XCTUnwrap(launch.settingsJSON)
        XCTAssertEqual(json, #"{"disableAllHooks":true}"#)
        XCTAssertNotNil(try JSONSerialization.jsonObject(with: Data(json.utf8)))
        XCTAssertEqual(Array(launch.arguments.suffix(8)), ["--settings", json, "--permission-mode", "plan", "--model", "claude-haiku-5-5", "--effort", "low"])
    }
}
