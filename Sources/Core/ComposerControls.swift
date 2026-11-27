import Foundation

/// The models the composer offers. Stored and sent as full ids, so what the user picked is what the CLI is told.
enum ModelCatalog {
    struct Choice: Equatable {
        let id: String
        let name: String
    }

    static let choices: [Choice] = [
        Choice(id: "claude-opus-5-5", name: "Opus 5.5"),
        Choice(id: "claude-sonnet-5-5", name: "Sonnet 5.5"),
        Choice(id: "claude-fable-5-2", name: "Fable 5.2"),
        Choice(id: "claude-haiku-5-5", name: "Haiku 5.5"),
    ]

    /// A short name for any model id or alias the CLI or a launch argument may use: "claude-opus-5-5" and
    /// "claude-opus-5-5[1m]" give "Opus 5.5", "claude-haiku-5-5-20261001" gives "Haiku 5.5", "haiku" gives "Haiku".
    /// Anything else is shown as it is.
    static func name(for id: String) -> String {
        let trimmed = id.trimmingCharacters(in: .whitespaces)
        let base = trimmed.split(separator: "[").first.map(String.init) ?? trimmed
        let longContext = trimmed.hasSuffix("[1m]") ? " (1M)" : ""
        var parts = base.split(separator: "-").map(String.init)
        if parts.first == "claude" { parts.removeFirst() }
        guard let family = parts.first, !family.isEmpty, family.allSatisfy(\.isLetter) else { return trimmed }
        let numbers = parts.dropFirst().prefix { $0.count <= 2 && Int($0) != nil }
        let version = numbers.isEmpty ? "" : " " + numbers.joined(separator: ".")
        return family.prefix(1).uppercased() + family.dropFirst() + version + longContext
    }
}

/// How hard Claude thinks. Passed as `--effort` at launch and as `effortLevel` mid-session.
enum EffortLevel: String, CaseIterable, Equatable {
    case low, medium, high, xhigh, max

    /// One line on when to choose it.
    var blurb: String {
        switch self {
        case .low: return "Quick answers, small edits, lookups"
        case .medium: return "Most work"
        case .high: return "Bugs in unfamiliar code, flaky tests, migrations"
        case .xhigh: return "Hard design problems and long changes"
        case .max: return "Hard autonomous problems; can overthink"
        }
    }

    var title: String { rawValue == "xhigh" ? "Extra high" : rawValue.prefix(1).uppercased() + rawValue.dropFirst() }
}

/// The control requests the composer sends to a running session. Shapes verified with CLI 2.1.330 (PROTOCOL.md).
enum ComposerRequest {
    static func setModel(_ id: String) -> [String: JSONValue] {
        ["subtype": .string("set_model"), "model": .string(id)]
    }

    static func setEffort(_ level: String) -> [String: JSONValue] {
        ["subtype": .string("apply_flag_settings"), "settings": .object(["effortLevel": .string(level)])]
    }

    /// Asks how full the context window is. Answered without a model call.
    static let contextUsage: [String: JSONValue] = ["subtype": .string("get_context_usage"), "detail": .string("summary")]
}

/// What the text in the composer means when it is sent.
enum ComposerCommand: Equatable {
    /// Sent to Claude as written (slash commands included).
    case message(String)
    /// `/remember <text>`: kept by the app as a lesson; never sent to the CLI.
    case remember(String)
    /// `/model` or `/effort` with no argument: open the composer's menu instead of sending.
    case openModelMenu
    case openEffortMenu

    static func parse(_ text: String) -> ComposerCommand {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("/") else { return .message(trimmed) }
        let name = trimmed.dropFirst().prefix { !$0.isWhitespace }
        let argument = trimmed.dropFirst(name.count + 1).trimmingCharacters(in: .whitespacesAndNewlines)
        switch (name, argument.isEmpty) {
        case ("remember", _): return .remember(argument)
        case ("model", true): return .openModelMenu
        case ("effort", true): return .openEffortMenu
        default: return .message(trimmed)
        }
    }
}

/// Completion for `/` at the start of the composer: the session's commands and skills, filtered as you type.
enum SlashCompletion {
    struct Item: Equatable {
        let name: String
        let detail: String?
        /// Handled by initd itself rather than the CLI.
        var isAppCommand = false
    }

    /// Commands the app handles itself; they are listed with the CLI's.
    static let appCommands = [Item(name: "remember", detail: "Keep a lesson in the home repo", isAppCommand: true)]

    /// Short descriptions of the CLI's built-in commands the app knows. Others are listed by name only.
    static let descriptions: [String: String] = [
        "clear": "Start fresh; the transcript stays",
        "compact": "Summarise the conversation to free context",
        "context": "What fills the context window",
        "cost": "What this session has cost",
        "usage": "Plan usage and limits",
        "effort": "Change how hard Claude thinks",
        "model": "Change the model",
        "init": "Write a CLAUDE.md for this repo",
        "review": "Review the current changes",
        "security-review": "Security review of the pending changes",
        "code-review": "Review the current diff for bugs",
        "simplify": "Tidy the changed code",
        "agents": "List the subagents",
        "mcp": "MCP servers and their state",
        "memory": "Edit memory files",
        "output-style": "Change how replies are written",
        "recap": "Recap this session",
        "rename": "Rename this session",
        "insights": "What Claude learned in this session",
        "doctor": "Check the Claude Code install",
    ]

    /// The text after the slash when the composer holds a command being typed (`/co`), or nil. Completion only runs
    /// while the first word is still being typed: no space, no new line.
    static func query(in text: String) -> String? {
        guard text.hasPrefix("/") else { return nil }
        let rest = text.dropFirst()
        return rest.contains(where: { $0.isWhitespace }) ? nil : String(rest)
    }

    /// Commands matching `query`, best first, at most `limit`. Prefix matches come before fuzzy ones; ties keep the
    /// order given, which puts app commands and well-known commands first.
    static func filter(_ commands: [String], skills: [String] = [], query: String, limit: Int = 8) -> [Item] {
        var seen = Set<String>()
        var all: [Item] = []
        for item in appCommands where seen.insert(item.name).inserted { all.append(item) }
        for name in commands + skills where seen.insert(name).inserted {
            all.append(Item(name: name, detail: descriptions[name] ?? (skills.contains(name) && !commands.contains(name) ? "Skill" : nil)))
        }
        let q = query.lowercased()
        guard !q.isEmpty else { return Array(all.prefix(limit)) }
        let pattern = FuzzyMatch.Pattern(q)
        let scored: [(item: Item, rank: Int, score: Int, index: Int)] = all.enumerated().compactMap { index, item in
            let name = item.name.lowercased()
            if name.hasPrefix(q) { return (item, 0, -name.count, index) }
            if name.contains(q) { return (item, 1, -name.count, index) }
            guard let match = FuzzyMatch.match(pattern, item.name, positions: false) else { return nil }
            return (item, 2, match.score, index)
        }
        return scored.sorted {
            if $0.rank != $1.rank { return $0.rank < $1.rank }
            if $0.score != $1.score { return $0.score > $1.score }
            return $0.index < $1.index
        }.prefix(limit).map(\.item)
    }
}

/// Per-conversation choices kept beside the saved transcript, so a conversation keeps its model and effort.
struct ConversationMeta: Codable, Equatable {
    var model: String?
    var effort: String?
}

extension SessionAssembler {
    /// The flags every session starts with, before the assembled ones: stream JSON both ways, permission prompts
    /// through stdio, and each message echoed with its uuid.
    static let baseArguments = [
        "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
        "--include-partial-messages", "--permission-prompt-tool", "stdio",
        // Echo each message back with its uuid, so the app knows what each prompt is stored under.
        "--replay-user-messages",
    ]

    /// The whole argument list of a `claude` process: the base flags, the session to resume, the assembled launch
    /// (one `--settings`, one `--permission-mode`, model and effort) and any extra flags for testing.
    /// `fork`: resume a copy of the session under a new id (a session split off from another), leaving the original
    /// as it was.
    static func processArguments(resume sessionID: String?, fork: Bool = false, launch: SessionLaunch, extra: [String] = []) -> [String] {
        var arguments = baseArguments
        if let sessionID, !sessionID.isEmpty {
            arguments += ["--resume", sessionID]
            if fork { arguments.append("--fork-session") }
        }
        return arguments + launch.arguments + extra
    }
}
