import Foundation

/// Who does what with git in this app:
/// - Commits are Claude's job and never wait for a click.
/// - Pushes are the app's job: the Push button runs git itself (`Push`), with no Claude turn.
/// - Pull requests happen only when the user presses Pull Request (or asks in the conversation).
/// - Anything that can destroy work always asks.
enum GitPolicy {
    /// Added to every writable session's instructions.
    static let instruction = """
    Commit your work in this workspace without asking for confirmation: stage what belongs together, write clear \
    messages, and say briefly what you committed. Do not push: pushing is the job of this app's Push button, which \
    runs git push itself, so leave it to the user unless they ask you to push in the conversation. Do not open or \
    change pull requests unless the user asks for it; in this app they ask with its Pull Request button. Never \
    force-push, reset --hard, or delete branches or files unless the user asks for that specifically. Run git and gh \
    as plain commands, one per call or joined with &&, without file redirection or command substitution; plain ones \
    run without a permission prompt.
    """

    /// What the Commit button sends.
    static let commit = """
    Commit my current changes. Look at the diff first, split unrelated changes into separate commits, and write clear \
    messages. Do not push. Don't ask me to confirm; tell me in one or two lines what you committed.
    """

    /// What the Pull Request button sends.
    static let pullRequest = """
    Open a pull request for the current branch: commit anything uncommitted, push, then create the pull request with \
    \(pullRequestWriting). If one already exists, push and give me its link. Don't ask me to confirm; reply with the link.
    """

    /// What a pull request should say, wherever Claude writes one: in a turn (`pullRequest`) or in the Pull
    /// Requests tool window's form (`PRCreate.draftRequest`).
    static let pullRequestWriting = "a clear title and a short description of what changed and why"

    /// What takes a git subcommand out of "routine": short flags (also inside a cluster such as `-fd`) and long options
    /// (also abbreviated, as git accepts `--ex` for `--exec`) that run a program, write a file, discard work or rewrite
    /// a branch. A subcommand that is not listed here always asks.
    private struct Rule {
        var short: Set<Character> = []
        var long: [String] = []
    }

    private static let rules: [String: Rule] = [
        "status": Rule(), "ls-files": Rule(), "blame": Rule(), "shortlog": Rule(), "describe": Rule(), "rev-parse": Rule(),
        "add": Rule(), "merge": Rule(long: ["--no-verify"]), "cherry-pick": Rule(), "stash": Rule(), "remote": Rule(),
        "diff": Rule(long: ["--output"]), "log": Rule(long: ["--output"]), "show": Rule(long: ["--output"]),
        "commit": Rule(short: ["n"], long: ["--no-verify"]),
        "rebase": Rule(short: ["x", "i"], long: ["--exec", "--interactive", "--edit-todo", "--no-verify"]),
        "fetch": Rule(short: ["f"], long: ["--upload-pack", "--force"]),
        "pull": Rule(short: ["f"], long: ["--upload-pack", "--force", "--no-verify"]),
        "switch": Rule(short: ["f", "C"], long: ["--force", "--discard-changes", "--force-create"]),
        "checkout": Rule(short: ["f", "B"], long: ["--force"]),
        "branch": Rule(short: ["D", "d", "M", "m", "C", "f"], long: ["--delete", "--move", "--force"]),
        "tag": Rule(short: ["d", "f"], long: ["--delete", "--force"]),
        "push": Rule(short: ["f", "d"], long: ["--force", "--delete", "--mirror", "--prune", "--receive-pack", "--exec", "--all", "--no-verify"]),
    ]
    private static let ghReadCommands: Set<String> = ["view", "status", "list", "checks", "diff"]
    private static let ghWriteCommands: Set<String> = ["create", "ready", "edit", "comment"]
    /// Never routine anywhere in the command: forcing, command substitution, redirection, ANSI-C quoting.
    private static let forbidden = ["--force", "--hard", "--no-verify", "--delete", "`", "$(", ">", "<", "$'", "$\""]

    /// True when a shell command is nothing but routine git work, so it can run without asking.
    /// `remote` is true only for a turn the user started with the Push or Pull Request button; without it, pushing and
    /// creating or changing pull requests get the normal prompt.
    /// It errs towards asking: anything it does not recognise, and any shell feature that could hide a flag or a
    /// second command from this check, gets the prompt.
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
        // Control characters other than newline and tab have no place in a routine command.
        if text.unicodeScalars.contains(where: { $0.value < 0x20 && $0 != "\n" && $0 != "\t" }) { return false }

        // Shell features that could smuggle a flag or a second command past the checks below:
        // a variable (its value is unknown here; `$?` is the one harmless use), brace expansion (`{-D,x}` becomes
        // `-D x`; `@{upstream}` is git's own syntax and stays), and `&` on its own (runs what follows as a new command).
        if text.replacingOccurrences(of: "$?", with: "").contains("$") { return false }
        if text.replacingOccurrences(of: #"@\{[\w-]*\}"#, with: "", options: .regularExpression).contains(where: { $0 == "{" || $0 == "}" }) { return false }
        let commandsText = text.replacingOccurrences(of: "&&", with: "\n").replacingOccurrences(of: "||", with: "\n").replacingOccurrences(of: ";", with: "\n")
        if commandsText.contains("&") { return false }

        let commands = commandsText.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        guard !commands.isEmpty else { return false }
        return commands.allSatisfy { command in
            // A pipeline: the first stage does the work, the rest may only trim its output.
            let stages = command.split(separator: "|", omittingEmptySubsequences: false).map { words(in: String($0)) }
            guard let first = stages.first, isRoutine(first, remote: remote) else { return false }
            return stages.dropFirst().allSatisfy(isFilter)
        }
    }

    /// Splits on spaces and tabs and removes quoting, so `"-D"`, `'-x'` and `-\D` are seen as the flags the shell
    /// would pass on. Splitting ignores quotes on purpose: a quoted phrase becomes several words, and each is checked.
    private static func words(in stage: String) -> [String] {
        stage.split(whereSeparator: { $0 == " " || $0 == "\t" })
            .map { $0.filter { $0 != "\"" && $0 != "'" && $0 != "\\" } }
            .filter { !$0.isEmpty }
    }

    /// `head -20`, `tail -n 5`, `wc -l`, `grep -i pattern`: allowed only after a pipe and only without a file to read,
    /// so they cannot be used to read a file that would otherwise need permission.
    private static func isFilter(_ words: [String]) -> Bool {
        guard let name = words.first else { return false }
        let operands = words.dropFirst().filter { !$0.hasPrefix("-") }
        switch name {
        case "head", "tail": return operands.allSatisfy { Int($0) != nil }
        case "wc": return operands.isEmpty
        case "grep": return operands.count <= 1 && !words.dropFirst().contains { isFlag($0, short: ["f", "r", "R"], long: ["--file", "--recursive", "--dereference-recursive"]) }
        default: return false
        }
    }

    /// True when `word` is one of the given short flags (alone or inside a cluster of letters) or one of the long
    /// options, written in full, with `=value`, or abbreviated to a prefix.
    private static func isFlag(_ word: String, short: Set<Character>, long: [String]) -> Bool {
        if word.hasPrefix("--") {
            let name = String(word.prefix { $0 != "=" })
            guard name.count > 2 else { return false } // a bare `--` ends the options
            return long.contains { $0.hasPrefix(name) || name.hasPrefix($0) }
        }
        guard word.hasPrefix("-"), word.count > 1 else { return false }
        let letters = word.dropFirst()
        // Only a pure cluster of letters is a set of flags; `-n5` or `-U3` carry a value.
        return letters.allSatisfy(\.isLetter) && letters.contains { short.contains($0) }
    }

    private static func isRoutine(_ words: [String], remote: Bool) -> Bool {
        guard let first = words.first else { return false }
        switch first {
        case "cd":
            return words.count == 2 && !words[1].hasPrefix("-")
        case "echo", "pwd", "true": // labelling output; redirection is refused above, so none of these can write a file
            return true
        case "git":
            guard words.count > 1, let rule = rules[words[1]] else { return false }
            let arguments = Array(words.dropFirst(2))
            if arguments.contains(where: { isFlag($0, short: rule.short, long: rule.long) }) { return false }
            // A file name can look like a flag; only `add` and `ls-files` take patterns, and neither has a harmful flag.
            if arguments.contains(where: { $0.contains("*") || $0.contains("?") || $0.contains("[") }), !["add", "ls-files"].contains(words[1]) { return false }
            switch words[1] {
            case "push":
                return remote && !arguments.contains { $0.hasPrefix("+") || $0.hasPrefix(":") }
            case "fetch", "pull":
                return !arguments.contains { $0.hasPrefix("+") } // a forced refspec
            case "checkout": // creating a branch only; a plain checkout can discard work
                return arguments.contains { $0.hasPrefix("-") && !$0.hasPrefix("--") && $0.dropFirst().allSatisfy(\.isLetter) && $0.contains("b") }
            case "stash":
                return Set(arguments).isDisjoint(with: ["drop", "clear"])
            case "remote":
                return Set(arguments).isSubset(of: ["-v", "show", "origin"])
            default:
                return true
            }
        case "gh":
            guard words.count > 2, words[1] == "pr" else { return false }
            return ghReadCommands.contains(words[2]) || (remote && ghWriteCommands.contains(words[2]))
        default:
            return false
        }
    }
}
