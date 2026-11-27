import XCTest

/// The text every session starts with, against golden files in Tests/Golden/system-prompt. Any change in what sessions
/// are told shows up as a diff there. To accept a change on purpose, delete the golden file and run the tests twice.
final class SessionPromptTests: XCTestCase {
    private static let golden = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("Golden/system-prompt")

    private let home = "/Users/dev/home"
    private let rules = "# House rules\n\n- Tests never sleep.\n- British spelling in prose.\n- Prefer the standard library.\n"

    private func inputs(repo: String = "demo", home: String? = "/Users/dev/home", rulesLabel: String = "house-rules.md",
                        rulesText: String? = nil, notes: String? = "# demo\n\n- Uses port 8000.\n", readOnly: ReadOnlyBranch? = nil) -> SessionInputs {
        let repoPath = repo == "home" ? self.home : "/Users/dev/\(repo)"
        var inputs = SessionInputs(repoName: repo, repoPath: repoPath, homePath: home, readOnly: readOnly)
        guard let home else { return inputs }
        inputs.houseRules = PromptSource(label: rulesLabel, path: "\(home)/\(rulesLabel)", text: rulesText ?? rules)
        if let notes, repo != "home" { inputs.projectNotes = PromptSource(label: "projects/\(repo).md", path: "\(home)/projects/\(repo).md", text: notes) }
        inputs.skills = [PromptSkill(name: "review-pr", description: "Review a pull request against the house rules.", path: "\(home)/skills/review-pr/SKILL.md"),
                         PromptSkill(name: "release-notes", description: nil, path: "\(home)/skills/release-notes.md")]
        return inputs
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
        // The hash is of the exact bytes sent: the golden file's own bytes.
        XCTAssertEqual(prompt.sha256, SessionAssembler.sha256(expected), file: file, line: line)
    }

    // MARK: Goldens

    func testWritableSessionInARepo() throws {
        let prompt = SessionAssembler.prompt(inputs())
        try assertGolden("writable", prompt)
        XCTAssertEqual(prompt.parts.map(\.kind), [.gitPolicy, .houseRules, .projectNotes, .skills])
        // Pinned, so a change in hashing (not only in text) is noticed: stored hashes would all look changed.
        XCTAssertEqual(prompt.sha256, "e396af4a1d1b14c4810a3d0d44fb192f3ca9815bbc323344d7acba2ff411f9f5")
    }

    /// The home repo's rules for the repo: forbidden files and its wiki go in their own part; turning commit summaries
    /// off takes that line out of the git part.
    func testRepoRulesFromTheHomeRepo() throws {
        var withRules = inputs()
        withRules.policy = RepoPolicy(forbiddenFiles: ["AGENTS.md"], commitSummaries: true, skills: nil, wiki: "wiki/demo", keepWikiUp: true)
        let prompt = SessionAssembler.prompt(withRules)
        try assertGolden("repo-rules", prompt)
        XCTAssertEqual(prompt.parts.map(\.kind), [.gitPolicy, .houseRules, .projectNotes, .skills, .repoRules])
        XCTAssertTrue(prompt.text.contains("/Users/dev/home/wiki/demo"))

        var plain = inputs()
        plain.policy.commitSummaries = false
        XCTAssertFalse(SessionAssembler.prompt(plain).text.contains("Commit messages:"))
        XCTAssertTrue(SessionAssembler.prompt(inputs()).text.contains("Commit messages:"), "on by default")
        XCTAssertFalse(SessionAssembler.prompt(inputs()).parts.contains { $0.kind == .repoRules }, "no rules, no part")
    }

    func testReadOnlySession() throws {
        let prompt = SessionAssembler.prompt(inputs(readOnly: ReadOnlyBranch(ref: "origin/chore/ci-cache", author: "Aiko", base: "main")))
        try assertGolden("read-only", prompt)
        XCTAssertFalse(prompt.text.contains("Commit your work"), "read-only sessions get no git policy")
        XCTAssertTrue(prompt.text.hasSuffix("initd blocks edits in this conversation."), "the read-only notice comes last")
        XCTAssertTrue(prompt.text.contains("git diff main...origin/chore/ci-cache"))
    }

    func testNoHomeRepo() throws {
        let prompt = SessionAssembler.prompt(inputs(home: nil))
        try assertGolden("no-home", prompt)
        XCTAssertEqual(prompt.parts.map(\.kind), [.gitPolicy])
    }

    func testHomeRepoWithClaudeMdIsNotAddedTwice() throws {
        let prompt = SessionAssembler.prompt(inputs(repo: "home", rulesLabel: "CLAUDE.md"))
        try assertGolden("home-repo-claude-md", prompt)
        XCTAssertFalse(prompt.parts.contains { $0.kind == .houseRules })
        XCTAssertEqual(prompt.notes.count, 1)
    }

    func testHomeRepoWithHouseRulesFileStillGetsThem() {
        let prompt = SessionAssembler.prompt(inputs(repo: "home"))
        XCTAssertTrue(prompt.parts.contains { $0.kind == .houseRules })
        XCTAssertFalse(prompt.parts.contains { $0.kind == .projectNotes })
    }

    func testLongRulesWarnButAreSentInFull() throws {
        let long = "# House rules\n\n" + (1...240).map { "- Rule number \($0) applies." }.joined(separator: "\n") + "\n"
        let prompt = SessionAssembler.prompt(inputs(rulesText: long, notes: nil))
        try assertGolden("long-rules", prompt)
        let part = try XCTUnwrap(prompt.parts.first { $0.kind == .houseRules })
        XCTAssertEqual(part.lines, 242)
        XCTAssertEqual(part.warnings.count, 1)
        XCTAssertTrue(part.warnings[0].hasPrefix("House rules are 242 lines."))
        XCTAssertTrue(prompt.text.contains("- Rule number 240 applies."), "never cut silently")
    }

    // MARK: Rules

    func testVeryLongDocumentIsCutAndSaysSo() throws {
        let huge = String(repeating: "- A rule that keeps going and going.\n", count: 4_000)
        let prompt = SessionAssembler.prompt(inputs(rulesText: huge))
        let part = try XCTUnwrap(prompt.parts.first { $0.kind == .houseRules })
        XCTAssertTrue(part.text.contains("[Cut at 100,000 characters; the rest is in /Users/dev/home/house-rules.md.]"))
        XCTAssertTrue(part.warnings.contains("Cut at 100,000 characters: the end of house-rules.md never reaches Claude."))
        XCTAssertLessThan(part.text.count, 100_400)
    }

    func testNoCaptureInstructionAnyMore() {
        // Lessons are saved only when the user presses Remember; sessions are never told to write them.
        for prompt in [SessionAssembler.prompt(inputs()), SessionAssembler.prompt(inputs(readOnly: ReadOnlyBranch(ref: "x", author: nil, base: "main")))] {
            XCTAssertFalse(prompt.text.contains("learned.md"))
            XCTAssertFalse(prompt.text.contains("To review"))
        }
    }

    func testHashIsStableAndFollowsTheText() {
        let a = SessionAssembler.prompt(inputs())
        let b = SessionAssembler.prompt(inputs())
        XCTAssertEqual(a.sha256, b.sha256)
        XCTAssertEqual(a.sha256.count, 64)
        let edited = SessionAssembler.prompt(inputs(rulesText: rules + "- One more.\n"))
        XCTAssertNotEqual(a.sha256, edited.sha256)
        // Trailing whitespace in a file is not a change in what Claude is told.
        let padded = SessionAssembler.prompt(inputs(rulesText: rules + "\n\n  \n"))
        XCTAssertEqual(a.sha256, padded.sha256)
        XCTAssertEqual(SessionAssembler.sha256(""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
    }

    func testOverlapsAcrossLoadedFiles() {
        var given = inputs(notes: "# demo\n\n- Uses port 8000.\n- prefer the Standard library!\n")
        given.loadedByClaudeCode = [PromptSource(label: "CLAUDE.md", path: "/Users/dev/demo/CLAUDE.md", text: "# demo\n\n1. Tests never sleep.\n- Run make test.\n")]
        let overlaps = SessionAssembler.prompt(given).overlaps
        XCTAssertEqual(overlaps, [
            RuleOverlap(rule: "Tests never sleep.", sources: ["house-rules.md", "CLAUDE.md"]),
            RuleOverlap(rule: "Prefer the standard library.", sources: ["house-rules.md", "projects/demo.md"]),
        ])
    }

    func testOverlapsIgnoreShortLinesAndRepeatsInOneFile() {
        let overlaps = RuleOverlaps.find([("a.md", "# Tests\n- Tests.\n- Keep it short.\n- Keep it short.\n"), ("b.md", "# Tests\n- Tests.\n")])
        XCTAssertEqual(overlaps, [])
    }

    func testSkillFrontMatter() {
        XCTAssertEqual(SkillFrontMatter.description(in: "---\nname: x\ndescription: \"Does a thing.\"\n---\nBody"), "Does a thing.")
        XCTAssertNil(SkillFrontMatter.description(in: "# No front matter\ndescription: not this"))
        XCTAssertNil(SkillFrontMatter.description(in: "---\nname: x\n---\ndescription: after the end"))
    }

    // MARK: Launch contract

    func testLaunchArgumentsForAWritableSession() {
        let launch = SessionAssembler.launch(inputs())
        XCTAssertEqual(launch.arguments, ["--add-dir", home, "--append-system-prompt", launch.prompt.text])
        XCTAssertNil(launch.settingsJSON)
    }

    func testLaunchArgumentsForAReadOnlySession() {
        let launch = SessionAssembler.launch(inputs(readOnly: ReadOnlyBranch(ref: "origin/x", author: nil, base: "main")))
        XCTAssertEqual(Array(launch.arguments.prefix(6)), ["--add-dir", home, "--disallowedTools", "Edit", "Write", "NotebookEdit"])
    }

    func testHomeRepoIsNotAddedToItself() {
        let launch = SessionAssembler.launch(inputs(repo: "home"))
        XCTAssertFalse(launch.arguments.contains("--add-dir"))
    }

    func testOneSettingsObjectMergedFromADictionary() throws {
        let options = LaunchOptions(disableAllHooks: true, protectHome: true, model: "claude-haiku-5-5", effort: "low", permissionMode: "plan")
        let launch = SessionAssembler.launch(inputs(), options)
        XCTAssertEqual(launch.arguments.filter { $0 == "--settings" }.count, 1)
        let json = try XCTUnwrap(launch.settingsJSON)
        XCTAssertEqual(json, #"{"disableAllHooks":true,"permissions":{"deny":["Edit(//Users/dev/home/**)","Write(//Users/dev/home/**)"]}}"#)
        XCTAssertNotNil(try JSONSerialization.jsonObject(with: Data(json.utf8)))
        XCTAssertEqual(Array(launch.arguments.suffix(8)), ["--settings", json, "--permission-mode", "plan", "--model", "claude-haiku-5-5", "--effort", "low"])
    }

    func testHomeIsNeverProtectedFromItself() {
        let launch = SessionAssembler.launch(inputs(repo: "home"), LaunchOptions(protectHome: true))
        XCTAssertNil(launch.settingsJSON)
    }

    func testWithoutHomeOnlyThePromptIsPassed() {
        let launch = SessionAssembler.launch(inputs(home: nil))
        XCTAssertEqual(launch.arguments, ["--append-system-prompt", launch.prompt.text])
    }

    // MARK: Rules changed

    func testNoNoteWhenNothingChangedOrNoRecord() {
        let record = SessionAssembler.prompt(inputs()).record
        XCTAssertNil(PromptDrift.note(stored: record, current: record))
        XCTAssertNil(PromptDrift.note(stored: nil, current: record))
    }

    func testNoteNamesWhatChanged() {
        let before = SessionAssembler.prompt(inputs()).record
        let after = SessionAssembler.prompt(inputs(rulesText: rules + "- New rule.\n")).record
        XCTAssertEqual(PromptDrift.note(stored: before, current: after), "House rules changed since this conversation started: house-rules.md edited.")
    }

    func testNoteForAddedAndRemovedParts() {
        let before = SessionAssembler.prompt(inputs(notes: nil)).record
        let after = SessionAssembler.prompt(inputs()).record
        XCTAssertEqual(PromptDrift.note(stored: before, current: after), "House rules changed since this conversation started: projects/demo.md added.")
        XCTAssertEqual(PromptDrift.note(stored: after, current: before), "House rules changed since this conversation started: projects/demo.md removed.")
    }

    func testNoteSurvivesBeingStored() throws {
        let record = SessionAssembler.prompt(inputs()).record
        let decoded = try JSONDecoder().decode(PromptRecord.self, from: JSONEncoder().encode(record))
        XCTAssertEqual(decoded, record)
    }
}
