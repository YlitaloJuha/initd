import XCTest

/// Which slash commands initd answers itself, per agent, and `@` mentions.
///
/// Claude Code's table was checked against CLI 2.1.332 in stream-json mode, one command per process: `/permissions`,
/// `/resume`, `/memory`, `/help`, `/status`, `/export`, `/exit`, `/login`, `/hooks`, `/rewind`, `/add-dir`, `/tasks` and
/// the terminal set-up commands answer "isn't available in this environment"; `/model` and `/effort` without an
/// argument and `/config` without `key=value` print usage text; `/fast` is refused. `/compact`, `/clear`, `/cost`,
/// `/usage`, `/context`, `/mcp`, `/agents`, `/output-style`, `/recap`, `/model <name>` and prompt commands work.
final class SlashCommandsTests: XCTestCase {
    private let claude = AgentCommands.claude

    func testMenusForBareModelAndEffort() {
        XCTAssertEqual(claude.action(for: "/model"), .modelMenu)
        XCTAssertEqual(claude.action(for: " /effort "), .effortMenu)
        XCTAssertEqual(claude.action(for: "/model claude-sonnet-5-5"), .setModel("claude-sonnet-5-5"), "chosen as in the menu, so the chip agrees")
        XCTAssertEqual(claude.action(for: "/effort HIGH"), .setEffort("high"))
        XCTAssertEqual(claude.action(for: "/effort auto"), .pass, "levels initd has no menu entry for go to the CLI")
    }

    func testCommandsThatWorkOverThePipePassThrough() {
        for command in ["/compact", "/compact keep the API notes", "/clear", "/cost", "/usage", "/context", "/mcp", "/agents",
                        "/output-style", "/recap", "/init", "/review", "/security-review", "/config autoCompact=false"] {
            XCTAssertEqual(claude.action(for: command), .pass, command)
        }
    }

    func testSkillsAndCustomCommandsPassThrough() {
        XCTAssertEqual(claude.action(for: "/simplify"), .pass)
        XCTAssertEqual(claude.action(for: "/anthropic-skills:pdf read it"), .pass)
        XCTAssertEqual(claude.action(for: "/deploy-staging"), .pass)
        XCTAssertEqual(claude.action(for: "Fix the bug"), .pass, "not a command")
        XCTAssertEqual(claude.action(for: "/"), .pass)
    }

    func testTerminalOnlyCommandsOpenInitdsOwnControls() {
        XCTAssertEqual(claude.action(for: "/new"), .newSession)
        XCTAssertEqual(claude.action(for: "/resume"), .sessions)
        XCTAssertEqual(claude.action(for: "/rename Cart rounding"), .rename("Cart rounding"))
        XCTAssertEqual(claude.action(for: "/rename"), .rename(nil))
        XCTAssertEqual(claude.action(for: "/exit"), .closeSession)
        XCTAssertEqual(claude.action(for: "/export"), .fullTranscript)
        XCTAssertEqual(claude.action(for: "/memory"), .memory)
        XCTAssertEqual(claude.action(for: "/help"), .commandList)
        XCTAssertEqual(claude.action(for: "/config"), .settings("agents"))
        XCTAssertEqual(claude.action(for: "/plan"), .planFirst)
        XCTAssertEqual(claude.action(for: "/status"), .status)
        XCTAssertEqual(claude.action(for: "/MODEL"), .modelMenu, "names are matched without case")
    }

    func testTheRestSayWhyInOneRow() {
        for command in ["/permissions", "/hooks", "/login", "/logout", "/ide", "/vim", "/terminal-setup", "/rewind",
                        "/bug", "/add-dir ../other", "/tasks", "/fast", "/upgrade", "/plugin", "/statusline"] {
            guard case .explain(let text) = claude.action(for: command) else { return XCTFail(command) }
            XCTAssertFalse(text.isEmpty, command)
            XCTAssertLessThan(text.count, 220, "one quiet row: \(command)")
        }
    }

    func testEveryAppCommandIsAnsweredAndDescribed() {
        for name in claude.appCommands {
            XCTAssertNotEqual(claude.action(for: "/" + name), .pass, name)
            XCTAssertNotNil(claude.detail(name), name)
        }
        XCTAssertEqual(claude.offered(agentCommands: ["compact", "rename", "model"]).prefix(3), ["compact", "rename", "model"],
                       "the agent's own come first, without repeats")
        XCTAssertEqual(claude.offered(agentCommands: ["rename"]).filter { $0 == "rename" }.count, 1)
    }

    func testAnotherAgentBringsItsOwnList() {
        XCTAssertEqual(AgentCommands.forAgent("claude").agent, "claude")
        let codex = AgentCommands.forAgent("codex")
        XCTAssertEqual(codex.action(for: "/model"), .modelMenu)
        XCTAssertEqual(codex.action(for: "/plan"), .planFirst)
        XCTAssertEqual(codex.action(for: "/new"), .newSession)
        XCTAssertFalse(codex.appCommands.contains("rewind"))
        let unknown = AgentCommands.forAgent("unregistered")
        XCTAssertEqual(unknown.action(for: "/model"), .pass, "an agent initd doesn't know: everything goes to it")
        XCTAssertEqual(unknown.action(for: "/permissions"), .pass)
        XCTAssertTrue(unknown.appCommands.isEmpty)
        XCTAssertEqual(SlashCompletion.filter(["model"], query: "mod", agent: unknown).first?.detail, nil, "no Claude descriptions for it")
    }

    func testStatusSummaryLeavesOutWhatNobodySaid() {
        XCTAssertEqual(ClaudeStatus().summary(), "Claude Code's default model")
        var status = ClaudeStatus(model: "claude-opus-5-5", effort: "high", contextTokens: 182_000, contextWindow: 1_000_000, costUSD: 1.24)
        status.fiveHour = RateLimit.Window(utilization: 0.45, resetsAt: nil, status: nil)
        XCTAssertEqual(status.summary(), "Opus 5.5, effort high · 182,000 of 1,000,000 tokens · $1.24 this session (estimate) · Five-hour window 45 %")
    }

    // MARK: The + menu's list

    func testCatalogSplitsCommandsFromSkills() {
        let catalog = SlashCompletion.catalog(["model", "simplify", "compact", "pdf"], skills: ["simplify", "pdf"])
        XCTAssertEqual(catalog.commands.map(\.name), ["compact", "model"])
        XCTAssertEqual(catalog.skills.map(\.name), ["pdf", "simplify"])
        XCTAssertEqual(catalog.commands.first?.detail, "Summarise the conversation to free context")
    }

    // MARK: Mentions

    func testMentionQueryAtTheCursor() {
        XCTAssertEqual(MentionCompletion.query(in: "@", cursor: 1)?.query, "")
        XCTAssertEqual(MentionCompletion.query(in: "Look at @src/ca", cursor: 15).map { [String($0.at), $0.query] }, ["8", "src/ca"])
        XCTAssertNil(MentionCompletion.query(in: "mail me@example.com", cursor: 19), "an @ inside a word is no mention")
        XCTAssertNil(MentionCompletion.query(in: "@src/cart.ts and", cursor: 16), "the cursor has moved past it")
        XCTAssertEqual(MentionCompletion.query(in: "@src/cart.ts and", cursor: 5)?.query, "src/", "only up to the cursor")
        XCTAssertNil(MentionCompletion.query(in: "plain", cursor: 5))
        XCTAssertNil(MentionCompletion.query(in: "", cursor: 0))
    }

    func testMentionInsertion() {
        XCTAssertEqual(MentionCompletion.insertion(for: "src/cart.ts"), "@src/cart.ts ")
        XCTAssertEqual(MentionCompletion.insertion(for: "docs/read me.md"), "@\"docs/read me.md\" ")
    }
}
