import Foundation

/// Who does what with git in this app:
/// - Commits are Claude's job and never wait for a click.
/// - Pushes and pull requests happen only when the user presses a button (or asks in the conversation).
/// - Anything that can destroy work always asks.
enum GitPolicy {
    /// Added to every writable session's instructions.
    static let instruction = """
    Commit your work in this workspace without asking for confirmation: stage what belongs together, write clear \
    messages, and say briefly what you committed. Do not push and do not open or change pull requests unless the user \
    asks for it; in this app they ask with its Push and Pull Request buttons. Never force-push, reset --hard, or delete \
    branches or files unless the user asks for that specifically. Run git and gh as plain commands, one per call or \
    joined with &&, without file redirection or command substitution; plain ones run without a permission prompt.
    """

    /// What the Commit button sends.
    static let commit = """
    Commit my current changes. Look at the diff first, split unrelated changes into separate commits, and write clear \
    messages. Do not push. Don't ask me to confirm; tell me in one or two lines what you committed.
    """

    /// What the Push button sends.
    static let push = """
    Push the current branch, setting its upstream if it has none. If there are uncommitted changes, commit them first. \
    Don't ask me to confirm; tell me in one line what was pushed.
    """

    /// What the Pull Request button sends.
    static let pullRequest = """
    Open a pull request for the current branch: commit anything uncommitted, push, then create the pull request with a \
    clear title and a short description of what changed and why. If one already exists, push and give me its link. \
    Don't ask me to confirm; reply with the link.
    """

    private static let localSubcommands: Set<String> = [
        "status", "diff", "log", "show", "add", "commit", "pull", "fetch", "switch", "stash", "merge", "rebase",
        "rev-parse", "remote", "branch", "checkout", "ls-files", "blame", "shortlog", "describe", "tag", "cherry-pick",
    ]
    private static let ghReadCommands: Set<String> = ["view", "status", "list", "checks", "diff"]
    private static let ghWriteCommands: Set<String> = ["create", "ready", "edit", "comment"]
    private static let forbidden = ["--force", "--hard", "--no-verify", "--delete", "`", "$(", ">", "<"]

    /// True when a shell command is nothing but routine git work, so it can run without asking.
    /// `remote` is true only for a turn the user started with the Push or Pull Request button; without it,
    /// pushing and creating or changing pull requests get the normal prompt.
    /// It errs towards asking: anything it does not recognise gets the prompt.
    static func autoAllows(_ command: String, remote: Bool) -> Bool {
        // A commit message is often passed as a here-document; its text is not a command, so take it out first.
        var text = command
        while let open = text.range(of: #"\$\(cat <<-?'?(\w+)'?\n"#, options: .regularExpression) {
            let marker = text[open].replacingOccurrences(of: #"[^\w]"#, with: "", options: .regularExpression).replacingOccurrences(of: "cat", with: "")
            guard let close = text.range(of: "\n\(marker)\n", range: open.upperBound..<text.endIndex)
                ?? text.range(of: "\n\(marker)", options: .backwards, range: open.upperBound..<text.endIndex)
            else { return false }
            // Swallow the `)` that closes the substitution.
            let rest = text[close.upperBound...].drop { $0 == " " || $0 == "\n" }
            guard rest.first == ")" else { return false }
            text.replaceSubrange(open.lowerBound..<text.index(after: rest.startIndex), with: "MESSAGE")
        }
        // Merging or discarding error output writes no file; any other redirection still asks.
        text = text.replacingOccurrences(of: #"\s*2>(&1|/dev/null)(?=[\s;|&]|$)"#, with: "", options: .regularExpression)
        if forbidden.contains(where: text.contains) { return false }

        let segments = text
            .replacingOccurrences(of: "&&", with: "\n").replacingOccurrences(of: "||", with: "\n")
            .replacingOccurrences(of: ";", with: "\n").replacingOccurrences(of: "|", with: "\n")
            .split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        guard !segments.isEmpty else { return false }
        return segments.allSatisfy { isRoutine($0, remote: remote) }
    }

    private static func isRoutine(_ segment: String, remote: Bool) -> Bool {
        let words = segment.split(separator: " ", omittingEmptySubsequences: true).map(String.init)
        guard let first = words.first else { return false }
        switch first {
        case "cd":
            return words.count == 2
        case "head", "tail", "wc", "grep", "echo", "pwd", "true": // trimming or labelling output; none of these can write a file
            return true
        case "git":
            guard words.count > 1 else { return false }
            let flags = Set(words.dropFirst(2))
            if words[1] == "push" {
                return remote && !flags.contains("-f") && !flags.contains { $0.hasPrefix("+") || $0.hasPrefix(":") }
            }
            guard localSubcommands.contains(words[1]) else { return false }
            switch words[1] {
            case "branch": return flags.isDisjoint(with: ["-D", "-d", "-M", "-m"])
            case "checkout": return flags.contains("-b") // creating a branch only; plain checkout can discard work
            case "stash": return flags.isDisjoint(with: ["drop", "clear"])
            case "tag": return !flags.contains("-d")
            case "remote": return flags.isSubset(of: ["-v", "show", "origin"])
            default: return true
            }
        case "gh":
            guard words.count > 2, words[1] == "pr" else { return false }
            return ghReadCommands.contains(words[2]) || (remote && ghWriteCommands.contains(words[2]))
        default:
            return false
        }
    }
}
