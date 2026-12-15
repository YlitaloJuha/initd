import Foundation

// What a Claude session starts with beyond Claude Code's own prompt is assembled here, in one place. Instructions for
// a repo live in its own CLAUDE.md, which Claude Code reads by itself; initd adds only what is about the app: how git
// works here, and that a branch is read-only.

/// A colleague's branch looked at without checking it out.
struct ReadOnlyBranch: Equatable {
    let ref: String
    let author: String?
    /// The branch it is compared with, for `git diff <base>...<ref>`.
    let base: String
}

/// What the assembler reads. Built by the app (`SessionSources`), by hand in tests.
struct SessionInputs: Equatable {
    var repoName: String
    var repoPath: String
    var readOnly: ReadOnlyBranch?
}

/// One piece of the appended prompt, as sent.
struct PromptPart: Equatable {
    enum Kind: String, CaseIterable {
        case gitPolicy, readOnly, initdTools
    }

    let kind: Kind
    /// Exactly the text sent for this part.
    let text: String
}

/// What `--append-system-prompt` carries.
struct SessionPrompt: Equatable {
    let parts: [PromptPart]
    /// The parts joined by a blank line. Empty when there is nothing to append.
    let text: String
}

enum SessionAssembler {
    /// `tools`: the session has initd's own tools (`InitdTool`), so the prompt says when to reach for them.
    static func prompt(_ inputs: SessionInputs, tools: Bool = false) -> SessionPrompt {
        var parts: [PromptPart] = []
        if let branch = inputs.readOnly {
            let text = "# Read-only branch\n"
                + "The user is viewing \(branch.ref) read-only; it belongs to \(branch.author ?? "a colleague"). "
                + "Inspect it with git commands that take a ref (git log, git show, git diff \(branch.base)...\(branch.ref)). "
                + "Don't check it out, change files, commit or push: initd blocks edits in this conversation."
            parts.append(PromptPart(kind: .readOnly, text: text))
        } else {
            let git = GitPolicy.instruction + "\n" + CommitMessageCheck.instruction
            parts.append(PromptPart(kind: .gitPolicy, text: "# Git in this app\n" + git))
        }
        if tools {
            let text = "# initd\n"
                + "The user reads this session in initd. Its tools (mcp__initd__*) show what they have open in its editor, "
                + "when explicitly shared. Resolve ambiguous references from the conversation. If a function or file is unclear, "
                + "ask which one. Never infer the subject from the active tab. Use open_files only for an attached editor snapshot. "
                + "A selection is frozen at attachment time. Prefer it over a later disk version. Start servers and "
                + "other long-running commands with run, not Bash in the background: the user sees each in its own tab, "
                + "can stop it, and its localhost address opens in initd's browser. Open a file for them only when it "
                + "helps them follow along."
            parts.append(PromptPart(kind: .initdTools, text: text))
        }
        return SessionPrompt(parts: parts, text: parts.map(\.text).joined(separator: "\n\n"))
    }
}
