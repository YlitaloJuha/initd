import Foundation

/// What `SessionAssembler` turns into a session's start, and the repo's own instruction files, which Claude Code
/// reads by itself.
enum SessionSources {
    static func inputs(repo: URL, readOnly: ReadOnlyBranch? = nil) -> SessionInputs {
        SessionInputs(repoName: repo.lastPathComponent, repoPath: repo.path, readOnly: readOnly)
    }

    /// A file Claude Code loads on its own when it starts in a repo: its label ("CLAUDE.md") and where it is.
    struct InstructionFile: Equatable {
        let label: String
        let path: String
    }

    /// The repo's instruction files Claude Code reads when it starts there, in the order it reads them. Empty files
    /// are left out: they say nothing.
    static func instructionFiles(repo: URL) -> [InstructionFile] {
        ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"].compactMap { label in
            let file = repo.appendingPathComponent(label)
            guard let text = try? String(contentsOf: file, encoding: .utf8),
                  !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
            return InstructionFile(label: label, path: file.path)
        }
    }
}

extension ChatTarget {
    /// What this conversation's `claude` process starts with. Model, effort and hooks are still added by
    /// `ClaudeSession` this batch; they move into `LaunchOptions` when the composer chooses them.
    var launch: SessionLaunch {
        let branch = readOnlyRef.map { ReadOnlyBranch(ref: $0, author: author, base: "main") }
        return SessionAssembler.launch(SessionSources.inputs(repo: repo.url, readOnly: branch))
    }
}
