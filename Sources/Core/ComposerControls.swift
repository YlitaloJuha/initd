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

/// Completion for `/` at the start of the composer: the session's commands and skills, filtered as you type.
enum SlashCompletion {
    struct Item: Equatable {
        let name: String
        let detail: String?
    }

    /// The text after the slash when the composer holds a command being typed (`/co`), or nil. Completion only runs
    /// while the first word is still being typed: no space, no new line.
    static func query(in text: String) -> String? {
        guard text.hasPrefix("/") else { return nil }
        let rest = text.dropFirst()
        return rest.contains(where: { $0.isWhitespace }) ? nil : String(rest)
    }

    /// Commands matching `query`, best first, at most `limit`. Prefix matches come before fuzzy ones; ties keep the
    /// order given, which puts well-known commands first.
    static func filter(_ commands: [String], skills: [String] = [], query: String, limit: Int = 8,
                       agent: AgentCommands = .claude) -> [Item] {
        var seen = Set<String>()
        var all: [Item] = []
        for name in commands + skills where seen.insert(name).inserted {
            all.append(Item(name: name, detail: agent.detail(name) ?? (skills.contains(name) && !commands.contains(name) ? "Skill" : nil)))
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

    /// Every command for the + menu, in two alphabetical lists: commands (built-in and the repo's own) and skills.
    /// The CLI lists skills among its commands too; here each shows once, under skills.
    static func catalog(_ commands: [String], skills: [String], agent: AgentCommands = .claude) -> (commands: [Item], skills: [Item]) {
        let skillSet = Set(skills)
        let plain = Set(commands).subtracting(skillSet).sorted()
        return (plain.map { Item(name: $0, detail: agent.detail($0)) },
                skillSet.sorted().map { Item(name: $0, detail: agent.detail($0)) })
    }
}

/// `@` mentions in the composer: a file of the repo, completed from the file index and sent as `@path`, which Claude
/// reads as a file to look at.
enum MentionCompletion {
    /// The mention being typed at `cursor` (a UTF-16 offset, as text views count): where its `@` is and the text after
    /// it. Only an `@` at the start or after white space counts, so an email address is never a mention.
    static func query(in text: String, cursor: Int) -> (at: Int, query: String)? {
        let units = Array(text.utf16)
        guard cursor > 0, cursor <= units.count else { return nil }
        var start = cursor
        while start > 0 {
            let unit = units[start - 1]
            if unit == 0x40 { // "@"
                let before = start - 1
                if before > 0, let scalar = Unicode.Scalar(units[before - 1]), !CharacterSet.whitespacesAndNewlines.contains(scalar) { return nil }
                let query = String(decoding: units[start..<cursor], as: UTF16.self)
                return (before, query)
            }
            if let scalar = Unicode.Scalar(unit), CharacterSet.whitespacesAndNewlines.contains(scalar) { return nil }
            start -= 1
        }
        return nil
    }

    /// What replaces `@query`: the path, quoted when it has a space, and a space to go on typing.
    static func insertion(for path: String) -> String {
        (path.contains(" ") ? "@\"\(path)\"" : "@" + path) + " "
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
