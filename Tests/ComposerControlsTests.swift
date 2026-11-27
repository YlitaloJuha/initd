import XCTest

/// Model names, effort, the commands the composer answers itself, slash completion, control requests and the
/// process arguments a session starts with.
final class ComposerControlsTests: XCTestCase {
    // MARK: Models

    func testModelNamesFromIdsAndAliases() {
        XCTAssertEqual(ModelCatalog.name(for: "claude-opus-5-5"), "Opus 5.5")
        XCTAssertEqual(ModelCatalog.name(for: "claude-sonnet-5-5"), "Sonnet 5.5")
        XCTAssertEqual(ModelCatalog.name(for: "claude-fable-5-2"), "Fable 5.2")
        XCTAssertEqual(ModelCatalog.name(for: "claude-haiku-5-5-20261001"), "Haiku 5.5", "a dated id keeps only the version")
        XCTAssertEqual(ModelCatalog.name(for: "claude-opus-5-5[1m]"), "Opus 5.5 (1M)")
        XCTAssertEqual(ModelCatalog.name(for: "haiku"), "Haiku", "the -model haiku launch argument")
        XCTAssertEqual(ModelCatalog.name(for: "<synthetic>"), "<synthetic>", "anything else shows as it is")
        XCTAssertEqual(ModelCatalog.choices.map(\.id), ["claude-opus-5-5", "claude-sonnet-5-5", "claude-fable-5-2", "claude-haiku-5-5"])
    }

    func testEffortLevels() {
        XCTAssertEqual(EffortLevel.allCases.map(\.rawValue), ["low", "medium", "high", "xhigh", "max"])
        XCTAssertTrue(EffortLevel.allCases.allSatisfy { !$0.blurb.isEmpty })
    }

    // MARK: Control requests (shapes verified with CLI 2.1.330)

    func testControlRequestShapes() {
        XCTAssertEqual(JSONValue.object(ComposerRequest.setModel("claude-haiku-5-5")).json, #"{"model":"claude-haiku-5-5","subtype":"set_model"}"#)
        XCTAssertEqual(JSONValue.object(ComposerRequest.setEffort("high")).json, #"{"settings":{"effortLevel":"high"},"subtype":"apply_flag_settings"}"#)
        XCTAssertEqual(JSONValue.object(ComposerRequest.contextUsage).json, #"{"detail":"summary","subtype":"get_context_usage"}"#)
    }

    // MARK: Commands the app answers

    func testComposerCommands() {
        XCTAssertEqual(ComposerCommand.parse("/remember Tests never sleep."), .remember("Tests never sleep."))
        XCTAssertEqual(ComposerCommand.parse("/remember"), .remember(""))
        XCTAssertEqual(ComposerCommand.parse("/model"), .openModelMenu)
        XCTAssertEqual(ComposerCommand.parse(" /effort "), .openEffortMenu)
        XCTAssertEqual(ComposerCommand.parse("/model opus"), .message("/model opus"), "with an argument it goes to the CLI")
        XCTAssertEqual(ComposerCommand.parse("/compact"), .message("/compact"))
        XCTAssertEqual(ComposerCommand.parse("/rememberance"), .message("/rememberance"))
        XCTAssertEqual(ComposerCommand.parse("Fix the bug"), .message("Fix the bug"))
    }

    // MARK: Slash completion

    func testCompletionQueryOnlyWhileTheFirstWordIsTyped() {
        XCTAssertEqual(SlashCompletion.query(in: "/"), "")
        XCTAssertEqual(SlashCompletion.query(in: "/co"), "co")
        XCTAssertNil(SlashCompletion.query(in: "/compact now"))
        XCTAssertNil(SlashCompletion.query(in: "hello /co"))
        XCTAssertNil(SlashCompletion.query(in: "/co\n"))
    }

    func testCompletionFilter() {
        let commands = ["clear", "compact", "context", "cost", "model", "code-review", "security-review"]
        let names = { (query: String) in SlashCompletion.filter(commands, skills: ["code-review"], query: query).map(\.name) }
        XCTAssertEqual(names("co"), ["cost", "compact", "context", "code-review"], "prefix matches, shortest first")
        XCTAssertEqual(names("rev"), ["code-review", "security-review"], "then names containing the text")
        XCTAssertEqual(names("cmpct"), ["compact"], "then fuzzy")
        XCTAssertEqual(names("rem"), ["remember"], "the app's own command is listed")
        XCTAssertEqual(names("").first, "remember")
        XCTAssertEqual(SlashCompletion.filter(Array(repeating: "x", count: 1) + (1...20).map { "c\($0)" }, query: "c").count, 8, "at most eight rows")
        XCTAssertEqual(names("zzz"), [])
        let compact = SlashCompletion.filter(commands, query: "compact").first
        XCTAssertEqual(compact?.detail, "Summarise the conversation to free context")
        XCTAssertEqual(SlashCompletion.filter(["model"], skills: ["tidy-imports"], query: "tidy").first?.detail, "Skill")
    }

    // MARK: Launch

    func testArgvHasExactlyOneSettingsAndOnePermissionMode() {
        let inputs = SessionInputs(repoName: "demo", repoPath: "/Users/dev/demo", homePath: "/Users/dev/home", readOnly: nil)
        let options = LaunchOptions(disableAllHooks: true, model: "haiku", effort: "high", permissionMode: "manual")
        let argv = SessionAssembler.processArguments(resume: "abc", launch: SessionAssembler.launch(inputs, options), extra: [])
        XCTAssertEqual(argv.filter { $0 == "--settings" }.count, 1)
        XCTAssertEqual(argv.filter { $0 == "--permission-mode" }.count, 1)
        XCTAssertEqual(argv.filter { $0 == "--model" }.count, 1)
        XCTAssertEqual(argv.filter { $0 == "--effort" }.count, 1)
        XCTAssertEqual(value(after: "--settings", in: argv), #"{"disableAllHooks":true}"#)
        XCTAssertEqual(value(after: "--permission-mode", in: argv), "manual")
        XCTAssertEqual(value(after: "--model", in: argv), "haiku", "-model haiku passes through as given")
        XCTAssertEqual(value(after: "--effort", in: argv), "high")
        XCTAssertEqual(value(after: "--resume", in: argv), "abc")
        XCTAssertEqual(Array(argv.prefix(2)), ["-p", "--input-format"])
        XCTAssertTrue(argv.contains("--replay-user-messages"))
    }

    func testArgvWithoutChoicesLeavesThemToClaudeCode() {
        let inputs = SessionInputs(repoName: "demo", repoPath: "/Users/dev/demo", homePath: nil, readOnly: nil)
        let argv = SessionAssembler.processArguments(resume: nil, launch: SessionAssembler.launch(inputs, LaunchOptions(permissionMode: "plan")))
        XCTAssertFalse(argv.contains("--settings"), "no hooks setting, no settings flag")
        XCTAssertFalse(argv.contains("--model"))
        XCTAssertFalse(argv.contains("--effort"))
        XCTAssertFalse(argv.contains("--resume"))
        XCTAssertEqual(value(after: "--permission-mode", in: argv), "plan")
    }

    /// A split-off session resumes a copy of its parent: `--fork-session` goes with `--resume`, and never alone.
    func testForkGoesOnlyWithResume() {
        let inputs = SessionInputs(repoName: "demo", repoPath: "/Users/dev/demo", homePath: nil, readOnly: nil)
        let launch = SessionAssembler.launch(inputs, LaunchOptions(permissionMode: "default"))
        let forked = SessionAssembler.processArguments(resume: "parent-1", fork: true, launch: launch)
        XCTAssertEqual(value(after: "--resume", in: forked), "parent-1")
        XCTAssertTrue(forked.contains("--fork-session"))
        XCTAssertFalse(SessionAssembler.processArguments(resume: nil, fork: true, launch: launch).contains("--fork-session"))
        XCTAssertFalse(SessionAssembler.processArguments(resume: "parent-1", launch: launch).contains("--fork-session"))
    }

    func testConversationMetaRoundTrip() throws {
        let meta = ConversationMeta(model: "claude-sonnet-5-5", effort: "high")
        let data = try JSONEncoder().encode(meta)
        XCTAssertEqual(try JSONDecoder().decode(ConversationMeta.self, from: data), meta)
        XCTAssertEqual(try JSONDecoder().decode(ConversationMeta.self, from: Data("{}".utf8)), ConversationMeta())
    }

    private func value(after flag: String, in argv: [String]) -> String? {
        guard let index = argv.firstIndex(of: flag), index + 1 < argv.count else { return nil }
        return argv[index + 1]
    }
}
