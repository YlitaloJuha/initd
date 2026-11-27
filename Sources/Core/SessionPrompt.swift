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
        case gitPolicy, readOnly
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
    static func prompt(_ inputs: SessionInputs) -> SessionPrompt {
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
        return SessionPrompt(parts: parts, text: parts.map(\.text).joined(separator: "\n\n"))
    }
}
