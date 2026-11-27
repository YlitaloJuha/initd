import Foundation

/// Reads from disk what `SessionAssembler` turns into a session's start: house rules and project notes from the home
/// repo, its skills, and the instruction files Claude Code loads by itself. Files are small and read whole: nothing is
/// cut here; the assembler decides, and says so when it does.
enum SessionSources {
    static func inputs(repo: URL, home: URL?, readOnly: ReadOnlyBranch? = nil) -> SessionInputs {
        var inputs = SessionInputs(repoName: repo.lastPathComponent, repoPath: repo.path, homePath: home?.path, readOnly: readOnly)
        if let home {
            if let file = HouseRules.file(in: home) { inputs.houseRules = read(file, label: file.lastPathComponent) }
            let notes = HomeRepo.projectNotes(in: home, for: repo.lastPathComponent)
            if home != repo { inputs.projectNotes = read(notes, label: "projects/\(repo.lastPathComponent).md") }
            inputs.policy = RepoPolicy.load(try? Data(contentsOf: home.appendingPathComponent(RepoPolicy.fileName)), repo: repo.lastPathComponent)
            // The home repo can pick which of its skills a repo's sessions are told about; none picked is all.
            let chosen = inputs.policy.skills.map(Set.init)
            inputs.skills = HomeRepo.skills(in: home).filter { chosen?.contains($0.name) ?? true }.map { skill(named: $0.name, $0.file) }
            inputs.nativeSkills = HomeRepo.entries(in: home.appendingPathComponent(".claude/skills")).compactMap { folder in
                let file = folder.appendingPathComponent("SKILL.md")
                return FileManager.default.fileExists(atPath: file.path) ? skill(named: folder.lastPathComponent, file) : nil
            }
        }
        inputs.loadedByClaudeCode = claudeCodeFiles(repo: repo)
        return inputs
    }

    /// The instruction files Claude Code reads by itself when it starts in `repo`, in the order it reads them.
    static func claudeCodeFiles(repo: URL) -> [PromptSource] {
        let user = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".claude/CLAUDE.md")
        let candidates: [(URL, String)] = [
            (user, "~/.claude/CLAUDE.md"),
            (repo.appendingPathComponent("CLAUDE.md"), "CLAUDE.md"),
            (repo.appendingPathComponent(".claude/CLAUDE.md"), ".claude/CLAUDE.md"),
            (repo.appendingPathComponent("CLAUDE.local.md"), "CLAUDE.local.md"),
        ]
        return candidates.compactMap { read($0.0, label: $0.1) }
    }

    private static func read(_ file: URL, label: String) -> PromptSource? {
        guard let text = try? String(contentsOf: file, encoding: .utf8),
              !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        return PromptSource(label: label, path: file.path, text: text)
    }

    private static func skill(named name: String, _ file: URL) -> PromptSkill {
        let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        return PromptSkill(name: name, description: SkillFrontMatter.description(in: text), path: file.path)
    }
}

extension ChatTarget {
    /// What this conversation's `claude` process starts with. Model, effort and hooks are still added by
    /// `ClaudeSession` this batch; they move into `LaunchOptions` when the composer chooses them.
    var launch: SessionLaunch {
        let branch = readOnlyRef.map { ReadOnlyBranch(ref: $0, author: author, base: "main") }
        return SessionAssembler.launch(SessionSources.inputs(repo: repo.url, home: home, readOnly: branch))
    }
}

/// Keeps the hash of the prompt each saved conversation last ran with, beside its transcript, so a restored
/// conversation can say once that the house rules changed.
enum PromptLedger {
    /// Writes what the conversation runs with. Call when the conversation is saved.
    static func save(_ prompt: SessionPrompt, to file: URL) {
        guard let data = try? JSONEncoder.sorted.encode(prompt.record) else { return }
        try? data.write(to: file, options: .atomic)
    }

    /// The note to show when restoring a conversation whose rules changed, or nil. Records the current prompt
    /// afterwards, so the note shows once, not on every launch.
    static func noteOnRestore(_ current: SessionPrompt, storedAt file: URL) -> String? {
        let stored = (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode(PromptRecord.self, from: $0) }
        let note = PromptDrift.note(stored: stored, current: current.record)
        if stored != nil { save(current, to: file) }
        return note
    }
}

private extension JSONEncoder {
    static var sorted: JSONEncoder {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        return encoder
    }
}

/// Settings for the home repo.
enum HomeSettings {
    /// True when the home repo is shared with a team: lessons then go to a personal file on this Mac instead.
    static let shared = "homeRepoShared"

    static var isShared: Bool { UserDefaults.standard.bool(forKey: shared) }
}
