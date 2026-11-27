import Foundation

/// A session on a branch of its own: the branch is checked out in a git worktree inside the repo, where Claude Code
/// puts its own (`.claude/worktrees/<name>`), so sessions on different branches never touch each other's files.
/// The rules (names, arguments, what counts as leaving the branch) are here; `Shell.run` runs git.
enum SessionWorktree {
    /// Relative to the repo's folder.
    static let folder = ".claude/worktrees"
    /// The line in `.git/info/exclude` that keeps the worktrees out of the repo's own status. Local only: nothing
    /// the repo shares changes.
    static let excludeLine = "/.claude/worktrees/"

    static func path(repo: String, branch: String) -> String {
        (repo as NSString).appendingPathComponent(folder + "/" + folderName(branch))
    }

    /// A branch's folder: slashes become dashes, so `fix/cart` is `fix-cart`.
    static func folderName(_ branch: String) -> String {
        branch.replacingOccurrences(of: "/", with: "-")
    }

    static func addArguments(branch: String, path: String, base: String) -> [String] {
        ["worktree", "add", "-b", branch, path, base]
    }

    /// Never `--force`: git refuses a worktree with changes in it, and that refusal stands.
    static func removeArguments(path: String) -> [String] {
        ["worktree", "remove", path]
    }

    /// The exclude file with the worktrees line added, or nil when it is there already.
    static func excluding(_ existing: String) -> String? {
        let lines = existing.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }
        guard !lines.contains(excludeLine), !lines.contains(String(excludeLine.dropFirst())) else { return nil }
        return existing + (existing.isEmpty || existing.hasSuffix("\n") ? "" : "\n") + excludeLine + "\n"
    }

    /// The git folder a worktree's `.git` file points to ("gitdir: /repo/.git/worktrees/x"), resolved against the
    /// worktree's own folder when relative.
    static func gitDir(dotGitFile contents: String, in folder: String) -> String? {
        guard let line = contents.split(whereSeparator: \.isNewline).first(where: { $0.hasPrefix("gitdir:") }) else { return nil }
        let path = line.dropFirst("gitdir:".count).trimmingCharacters(in: .whitespaces)
        guard !path.isEmpty else { return nil }
        return path.hasPrefix("/") ? path : ((folder as NSString).appendingPathComponent(path) as NSString).standardizingPath
    }

    // MARK: Branch names

    private static let skipped: Set<String> = ["a", "an", "the", "to", "for", "of", "and", "in", "on", "with", "my", "this", "that",
                                               "please", "can", "you", "it", "is", "be", "so", "we", "i"]

    /// A branch name from what the session is asked: the first few telling words, lowercase, joined by dashes.
    /// "Fix the cart rounding for yen" → `fix-cart-rounding-yen`. A name already `taken` gets a number.
    static func suggestedBranch(from message: String, taken: Set<String>) -> String {
        let words = message.folding(options: .diacriticInsensitive, locale: Locale(identifier: "en_GB")).lowercased()
            .split { !($0.isASCII && ($0.isLetter || $0.isNumber)) }
            .map(String.init)
            .filter { !skipped.contains($0) }
        var name = ""
        for word in words {
            let next = name.isEmpty ? word : name + "-" + word
            if next.count > 32 || next.split(separator: "-").count > 4 { break }
            name = next
        }
        if name.isEmpty { name = "session" }
        var candidate = name
        var number = 2
        while taken.contains(candidate) {
            candidate = "\(name)-\(number)"
            number += 1
        }
        return candidate
    }

    /// What is wrong with a branch name, in a sentence for the sheet; nil when git would take it and it is free.
    static func problem(with branch: String, taken: Set<String>) -> String? {
        if branch.isEmpty { return "Name the branch." }
        let banned = CharacterSet(charactersIn: " ~^:?*[\\").union(.controlCharacters).union(.whitespacesAndNewlines)
        if branch.unicodeScalars.contains(where: banned.contains) { return "A branch name can't have spaces or any of ~ ^ : ? * [ \\." }
        if branch.hasPrefix("-") || branch.hasPrefix("/") || branch.hasSuffix("/") || branch.hasSuffix(".") || branch.hasSuffix(".lock")
            || branch.contains("..") || branch.contains("//") || branch.contains("@{") || branch == "@"
            || branch.split(separator: "/").contains(where: { $0.hasPrefix(".") }) {
            return "Git won't take that as a branch name."
        }
        if taken.contains(branch) { return "A branch called \(branch) exists already." }
        return nil
    }

    // MARK: Staying on the branch

    /// True when a shell command would move the working copy to another branch (`git switch`, `git checkout <ref>`,
    /// `git checkout -b`). A session on its own branch is refused that: its worktree is that branch.
    /// `git checkout -- <file>` and `git checkout .` restore files and are fine; so is switching to `branch` itself.
    static func leavesBranch(_ command: String, branch: String?) -> Bool {
        let parts = command.replacingOccurrences(of: "&&", with: "\n").replacingOccurrences(of: "||", with: "\n")
            .split(whereSeparator: { $0 == "\n" || $0 == ";" || $0 == "|" })
        return parts.contains { part in
            let words = part.split(whereSeparator: { $0 == " " || $0 == "\t" })
                .map { $0.filter { $0 != "\"" && $0 != "'" } }
                .filter { !$0.isEmpty }
            guard let git = words.firstIndex(of: "git") else { return false }
            // Skip git's own options before the subcommand (`-C path`, `-c key=value`, `--no-pager`).
            var index = git + 1
            while index < words.count, words[index].hasPrefix("-") {
                index += (words[index] == "-C" || words[index] == "-c") ? 2 : 1
            }
            guard index < words.count else { return false }
            let subcommand = words[index]
            let args = Array(words.dropFirst(index + 1))
            if args.contains("-h") || args.contains("--help") { return false }
            let operands = args.filter { !$0.hasPrefix("-") }
            switch subcommand {
            case "switch":
                return !(operands.count == 1 && operands[0] == branch && !args.contains { $0 == "-c" || $0 == "-C" || $0 == "--create" })
            case "checkout":
                if args.contains("--") { return false }
                if args.contains(where: { $0 == "-b" || $0 == "-B" || $0 == "--orphan" }) { return true }
                guard let target = operands.first else { return false }
                return target != "." && target != branch
            default:
                return false
            }
        }
    }

    /// What the session is told when it tries.
    static func stayMessage(branch: String) -> String {
        "This session works on its own branch, \(branch), in its own worktree; it doesn't switch branches. "
            + "To restore a file use `git restore <file>`. For work on another branch, the user starts another session."
    }
}

extension SessionOrder {
    /// The session whose running turn keeps another from starting in the same working copy, if any. Sessions
    /// without a branch of their own share the repo's folder, so they take turns; read-only ones never write, so
    /// they neither wait nor make others wait.
    static func blocking(_ id: String, workingCopy: String, readOnly: Bool,
                         running: [(id: String, workingCopy: String, readOnly: Bool)]) -> String? {
        guard !readOnly else { return nil }
        return running.first { $0.id != id && !$0.readOnly && $0.workingCopy == workingCopy }?.id
    }
}
