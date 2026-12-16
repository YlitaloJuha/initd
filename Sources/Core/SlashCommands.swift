import Foundation

/// What initd does with a slash command typed in the composer.
///
/// Most commands go to the agent as written: its skills, custom commands and the built-ins that work over a pipe
/// (for Claude Code, `/compact`, `/clear`, `/cost`, `/context`, `/mcp`, `/model opus`, …). Some built-ins only work in
/// the agent's own terminal interface: sent over stream-json they answer "isn't available in this environment", or
/// print usage text, or nothing at all. Those open initd's own control instead, or say in one quiet row why there is
/// none.
enum SlashAction: Equatable {
    /// The agent runs it.
    case pass
    /// The composer's model or effort menu.
    case modelMenu
    case effortMenu
    /// A model or effort chosen by name, as in the composer's menus, so the chip and the next launch agree.
    case setModel(String)
    case setEffort(String)
    /// Plan first, on or off (the composer's toggle).
    case planFirst
    /// The new-session sheet.
    case newSession
    /// Every session, by project (the Agent Sessions tool window).
    case sessions
    /// The session in front gets a new name; nil asks for one.
    case rename(String?)
    /// Puts the session in front aside, as its tab's ✕ does.
    case closeSession
    /// The whole conversation, every step, as a page in the editor.
    case fullTranscript
    /// The repo's instruction file (CLAUDE.md) in the editor.
    case memory
    /// What the status bar shows (model, context, plan usage), as one row in the conversation.
    case status
    /// The command list in the composer, as typing `/` opens it.
    case commandList
    /// initd's settings, on a pane (`agents`, `look`, `workspace`, `checks`).
    case settings(String)
    /// Nothing to do here: one quiet row says why, and where to go instead.
    case explain(String)
}

/// One agent's slash commands: which ones initd answers itself, and short descriptions for completion. Each agent CLI
/// brings its own (`SessionRecord.agent`); an agent initd knows nothing about passes every command through.
struct AgentCommands {
    let agent: String
    /// Short descriptions for completion and the + menu. Commands without one are listed by name only.
    let descriptions: [String: String]
    /// Commands initd answers that the agent may not list (for Claude Code, the ones its pipe mode leaves out).
    /// They are offered in completion beside the agent's own.
    let appCommands: [String]
    /// What a command does here, by name and argument (trimmed, maybe empty). Nil: it goes to the agent.
    let rule: (_ name: String, _ argument: String) -> SlashAction?

    /// The action for a whole composer text. Only text starting with `/` is a command.
    func action(for text: String) -> SlashAction {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("/") else { return .pass }
        let name = trimmed.dropFirst().prefix { !$0.isWhitespace }
        guard !name.isEmpty else { return .pass }
        let argument = trimmed.dropFirst(name.count + 1).trimmingCharacters(in: .whitespacesAndNewlines)
        return rule(String(name).lowercased(), argument) ?? .pass
    }

    /// The commands to offer: the agent's own (from its session) first, then initd's for it, without repeats.
    func offered(agentCommands: [String]) -> [String] {
        var seen = Set<String>()
        return (agentCommands + appCommands).filter { seen.insert($0).inserted }
    }

    /// What `name` does here, in a few words, for the command list: the description, or nil.
    func detail(_ name: String) -> String? { descriptions[name] }

    static func forAgent(_ agent: String) -> AgentCommands {
        switch agent {
        case Self.claude.agent: return .claude
        case "codex":
            return AgentCommands(agent: agent, descriptions: [:],
                                 appCommands: ["model", "effort", "plan", "new", "status", "sessions", "rename", "close", "settings"]) { name, argument in
                switch name {
                case "model": return argument.isEmpty ? .modelMenu : .setModel(argument)
                case "effort": return argument.isEmpty ? .effortMenu : .setEffort(argument)
                case "plan": return .planFirst
                case "new": return .newSession
                case "status": return .status
                case "sessions": return .sessions
                case "rename": return .rename(argument.isEmpty ? nil : argument)
                case "close": return .closeSession
                case "settings": return .settings("agents")
                default: return .explain("This command is unavailable in Codex chat.")
                }
            }
        default: return AgentCommands(agent: agent, descriptions: [:], appCommands: [], rule: { _, _ in nil })
        }
    }
}

extension AgentCommands {
    /// Claude Code (checked against CLI 2.1.332 in stream-json mode; see `Tests/SlashCommandsTests.swift`).
    static let claude = AgentCommands(
        agent: "claude",
        descriptions: [
            "add-dir": "Let Claude work in another folder",
            "agents": "Subagents: where their files live",
            "clear": "Start fresh; the transcript stays",
            "code-review": "Review the current diff for bugs",
            "compact": "Summarise the conversation to free context",
            "config": "initd's settings",
            "context": "What fills the context window",
            "cost": "What this session has cost",
            "doctor": "Check the Claude Code install",
            "effort": "Change how hard Claude thinks",
            "exit": "Put this session aside",
            "export": "The whole conversation as a page",
            "help": "The commands you can use",
            "init": "Write a CLAUDE.md for this repo",
            "insights": "What Claude learned in this session",
            "mcp": "MCP servers and their state",
            "memory": "Open this repo's CLAUDE.md",
            "model": "Change the model",
            "new": "Start a new session",
            "output-style": "Change how replies are written",
            "permissions": "How Claude asks before it acts",
            "plan": "Plan first, then ask before changing anything",
            "recap": "Recap this session",
            "rename": "Rename this session",
            "resume": "Every session, by project",
            "review": "Review the current changes",
            "security-review": "Security review of the pending changes",
            "simplify": "Tidy the changed code",
            "status": "Model, context and usage",
            "usage": "Plan usage and limits",
        ],
        appCommands: ["new", "resume", "rename", "memory", "permissions", "config", "export", "exit", "help", "plan", "status"],
        rule: { name, argument in
            let bare = argument.isEmpty
            switch name {
            // Without an argument the CLI only prints usage text; initd has menus for these.
            case "model": return bare ? .modelMenu : .setModel(argument)
            case "effort":
                guard !bare else { return .effortMenu }
                return EffortLevel(rawValue: argument.lowercased()).map { .setEffort($0.rawValue) } ?? .pass
            case "plan": return bare ? .planFirst : nil
            // "isn't available in this environment" over a pipe: initd's own control instead.
            case "new": return .newSession
            case "resume", "continue": return .sessions
            case "rename": return .rename(bare ? nil : argument)
            case "exit", "quit": return .closeSession
            case "export": return .fullTranscript
            case "memory": return .memory
            case "help": return .commandList
            case "config", "settings": return bare ? .settings("agents") : nil // `key=value` the CLI does handle
            case "theme": return .settings("look")
            case "status": return .status
            case "permissions", "allowed-tools":
                return .explain("Claude asks in the conversation before each step its rules don't allow; “Always” there adds a rule. Plan first (Shift-Tab) makes it plan and ask before changing anything. Rules live in .claude/settings.json.")
            case "hooks":
                return .explain("Hooks are set in .claude/settings.json; initd can't edit them here. Settings ▸ Agents can turn them off for sessions started here.")
            case "login", "logout":
                return .explain("Sign in or out by running claude in Terminal; initd uses the same account.")
            case "ide", "vim", "terminal-setup", "statusline", "keybindings", "focus":
                return .explain("/\(name) sets up Claude Code's own terminal interface; initd doesn't use it.")
            case "rewind", "checkpoint":
                return .explain("Undo Last Turn (⌥⌘Z) takes back the latest turn's edits.")
            case "bug", "feedback":
                return .explain("Send feedback by running claude in Terminal and typing /feedback there.")
            case "add-dir":
                return .explain("A session works in its repo's folder, or its own worktree. Start a session in the other repo to work there.")
            case "tasks", "bashes":
                return .explain("Background work shows in the conversation as steps while it runs; Stop ends it.")
            case "fast":
                return .explain("Fast mode isn't available to apps that run Claude Code, initd included. Choose a model or effort below the message box.")
            case "upgrade", "install-github-app", "privacy-settings", "release-notes", "plugin", "plugins", "migrate-installer":
                return .explain("/\(name) needs Claude Code's own terminal interface. Run claude in Terminal for it.")
            default: return nil
            }
        })
}
