import Foundation

/// How much a tool call can do, decided by rules in code (never by the model), for the permission card's tag.
/// It is a heuristic and errs towards the higher tier: when a command is not known to be harmless, it is at least
/// `run`. A shell command is split into its parts (`&&`, `||`, `;`, `|`, new lines) and the highest part wins.
enum PermissionRisk: Int, Comparable, CaseIterable {
    /// Only reads: files, searches, git history.
    case read
    /// Changes files in the working tree (reviewable, and undoable through git).
    case edit
    /// Runs a program on this Mac.
    case run
    /// Sends or fetches something over the network: pushes, uploads, installs, web requests.
    case network
    /// Deletes data or discards work in a way git may not bring back.
    case destructive

    static func < (a: PermissionRisk, b: PermissionRisk) -> Bool { a.rawValue < b.rawValue }

    /// The tag on the card, in plain words.
    var label: String {
        switch self {
        case .read: return "Reads only"
        case .edit: return "Edits files"
        case .run: return "Runs on this Mac"
        case .network: return "Leaves this Mac"
        case .destructive: return "Deletes data"
        }
    }

    /// Whether the card should stand out: the tiers that cannot simply be undone.
    var isRisky: Bool { self >= .network }

    // MARK: Tools

    static func of(tool: String, input: [String: JSONValue]) -> PermissionRisk {
        switch tool {
        case "Read", "Glob", "Grep", "LS", "NotebookRead", "ToolSearch", "TodoWrite", "AskUserQuestion", "ExitPlanMode", "EnterPlanMode":
            return .read
        case "Edit", "Write", "MultiEdit", "NotebookEdit":
            let path = input["file_path"]?.string ?? input["notebook_path"]?.string ?? ""
            return sensitivePath(path) ? .destructive : .edit
        case "WebFetch", "WebSearch":
            return .network
        case "Bash":
            return command(input["command"]?.string ?? "")
        default:
            // initd's own tools: running a script runs the repo's code; the rest only read or open a tab.
            if let initd = InitdTool.named(tool) { return initd.asks ? .run : .read }
            // MCP tools talk to a server that may be anywhere; anything else unknown can at least run something.
            return tool.hasPrefix("mcp__") ? .network : .run
        }
    }

    /// Files whose change is hard to see or undo: git's own data, shell start-up files, keys.
    static func sensitivePath(_ path: String) -> Bool {
        let p = path.trimmingCharacters(in: CharacterSet(charactersIn: "\"' "))
        if p.contains("/.git/") || p.hasPrefix(".git/") || p == ".git" { return true }
        if p.contains("/.ssh/") || p.hasPrefix("~/.ssh") { return true }
        let name = (p as NSString).lastPathComponent
        return [".zshrc", ".bashrc", ".bash_profile", ".profile", ".zprofile", ".zshenv"].contains(name)
    }

    // MARK: Shell commands

    static func command(_ text: String) -> PermissionRisk {
        let parts = split(text)
        guard !parts.isEmpty else { return .run }
        var tier = parts.map(part).max() ?? .run
        // Command substitution runs something the split cannot see into.
        if text.contains("$(") || text.contains("`") { tier = max(tier, .run) }
        return tier
    }

    /// Splits a command line on `&&`, `||`, `;`, `|`, `&` and new lines, outside quotes.
    static func split(_ text: String) -> [[String]] {
        var parts: [[String]] = []
        var words: [String] = []
        var word = ""
        var quote: Character?
        var escaped = false
        func endWord() { if !word.isEmpty { words.append(word); word = "" } }
        func endPart() { endWord(); if !words.isEmpty { parts.append(words); words = [] } }
        for c in text {
            if escaped { word.append(c); escaped = false; continue }
            if c == "\\" && quote != "'" { escaped = true; continue }
            if let q = quote {
                if c == q { quote = nil } else { word.append(c) }
                continue
            }
            switch c {
            case "\"", "'": quote = c
            case " ", "\t": endWord()
            case "\n", ";", "&", "|": endPart()
            case ">":
                // A redirect is kept as its own word so the target can be checked.
                endWord(); words.append(">")
            default: word.append(c)
            }
        }
        endPart()
        return parts
    }

    private static let readOnly: Set<String> = [
        "ls", "cat", "head", "tail", "less", "more", "pwd", "echo", "printf", "grep", "rg", "ag", "wc", "which", "whereis",
        "file", "stat", "du", "df", "tree", "cd", "true", "false", "test", "[", "basename", "dirname", "realpath",
        "date", "printenv", "uname", "whoami", "id", "sort", "uniq", "cut", "tr", "diff", "cmp", "jq",
        "type", "hostname", "sw_vers", "nl", "column", "fd", "readlink", "md5", "shasum",
    ]
    private static let deleting: Set<String> = ["rm", "rmdir", "unlink", "shred", "srm", "dd", "mkfs", "diskutil", "truncate"]
    private static let networked: Set<String> = [
        "curl", "wget", "http", "https", "xh", "ssh", "scp", "sftp", "ftp", "nc", "ncat", "telnet", "rsync", "aws", "gcloud", "az",
        "kubectl", "terraform", "heroku", "vercel", "netlify", "fly", "flyctl",
    ]
    private static let installers: Set<String> = ["npm", "pnpm", "yarn", "bun", "pip", "pip3", "uv", "poetry", "gem", "cargo", "go", "brew", "pod", "swift"]

    private static func part(_ words: [String]) -> PermissionRisk {
        var words = words
        // Leading variable assignments and wrappers do not change what runs.
        func isAssignment(_ word: String) -> Bool { word.contains("=") && !word.hasPrefix("-") && word.first != "=" }
        while let first = words.first, isAssignment(first) || ["sudo", "time", "nohup", "nice", "exec", "xargs", "command", "env"].contains(first) {
            words.removeFirst()
        }
        guard let first = words.first else { return .read }
        let name = (first as NSString).lastPathComponent
        let args = Array(words.dropFirst())

        var tier: PermissionRisk
        if let target = redirectTarget(words) {
            tier = sensitivePath(target) ? .destructive : .edit
        } else {
            tier = .read
        }

        if deleting.contains(name) { return .destructive }
        if networked.contains(name) {
            if ["curl", "wget", "http", "https", "xh"].contains(name), args.allSatisfy(isLocal) { return max(tier, .run) }
            return .network
        }
        switch name {
        case "git": return max(tier, git(args))
        case "gh": return max(tier, gh(args))
        case "find":
            if args.contains("-delete") { return .destructive }
            if args.contains("-exec") || args.contains("-execdir") { return max(tier, .run) }
            return tier
        case "sed", "perl":
            return max(tier, args.contains(where: { $0.hasPrefix("-i") }) ? .edit : (name == "sed" ? .read : .run))
        case "docker", "podman":
            return ["push", "pull", "login", "run"].contains(args.first ?? "") ? .network : .run
        case "sh", "bash", "zsh", "eval":
            // `bash -c "…"` is checked by what it runs; a script file is unknown, so at least run.
            if let index = args.firstIndex(of: "-c"), index + 1 < args.count { return max(.run, command(args[index + 1])) }
            return .run
        case "chmod", "chown":
            return max(tier, args.contains(where: { $0.hasPrefix("-") && $0.contains("R") }) ? .destructive : .edit)
        case "mv", "cp", "mkdir", "touch", "ln":
            return max(tier, words.dropFirst().contains(where: sensitivePath) ? .destructive : .edit)
        default:
            break
        }
        if installers.contains(name) {
            let sub = args.first ?? ""
            let fetching: Set<String> = ["install", "i", "add", "publish", "update", "upgrade", "ci", "get", "fetch", "login", "deploy", "sync"]
            if fetching.contains(sub) || (name == "go" && sub == "get") { return .network }
            if name == "npm" && sub == "unpublish" { return .network }
            return max(tier, .run)
        }
        if readOnly.contains(name) { return tier }
        return max(tier, .run)
    }

    private static func redirectTarget(_ words: [String]) -> String? {
        guard let index = words.lastIndex(of: ">"), index + 1 < words.count else { return nil }
        let target = words[index + 1]
        return target == "/dev/null" || target.hasPrefix("&") ? nil : target
    }

    private static func isLocal(_ argument: String) -> Bool {
        guard argument.contains("://") || argument.contains(".") && !argument.hasPrefix("-") else { return true }
        guard argument.contains("://") else { return argument.hasPrefix("localhost") || argument.hasPrefix("127.0.0.1") }
        let host = URLComponents(string: argument)?.host ?? ""
        return host == "localhost" || host == "127.0.0.1" || host == "::1" || host.hasSuffix(".localhost") || host.hasSuffix(".test")
    }

    private static func git(_ args: [String]) -> PermissionRisk {
        // Skip global options such as -C <dir> or -c key=value.
        var args = args
        while let first = args.first, first.hasPrefix("-") {
            args.removeFirst()
            if first == "-C" || first == "-c", !args.isEmpty { args.removeFirst() }
        }
        guard let sub = args.first else { return .read }
        let rest = Array(args.dropFirst())
        switch sub {
        case "status", "log", "diff", "show", "blame", "rev-parse", "ls-files", "shortlog", "describe", "grep", "reflog", "cat-file", "merge-base", "remote":
            return sub == "remote" && rest.contains(where: { ["add", "remove", "rm", "set-url"].contains($0) }) ? .edit : .read
        case "branch":
            if rest.contains(where: { $0 == "-D" || $0 == "--delete" && rest.contains("--force") }) { return .destructive }
            return rest.contains(where: { $0 == "-d" || $0 == "-m" || $0 == "-M" }) ? .edit : .read
        case "push":
            return rest.contains(where: { $0 == "-f" || $0 == "--force" || $0.hasPrefix("--force-with-lease") || $0 == "--delete" || $0.hasPrefix("+") }) ? .destructive : .network
        case "fetch", "pull", "clone", "ls-remote", "submodule":
            return .network
        case "clean":
            return .destructive
        case "reset":
            return rest.contains("--hard") || rest.contains("--merge") ? .destructive : .edit
        case "restore":
            return .destructive
        case "checkout":
            return rest.contains("--") || rest.contains(".") || rest.contains("-f") || rest.contains("--force") ? .destructive : .edit
        case "stash":
            return rest.first == "drop" || rest.first == "clear" ? .destructive : .edit
        case "switch":
            return rest.contains("--discard-changes") || rest.contains("-f") || rest.contains("--force") ? .destructive : .edit
        default:
            return .edit // add, commit, merge, rebase, tag, cherry-pick, …: they change the repo, and git keeps the history
        }
    }

    private static func gh(_ args: [String]) -> PermissionRisk {
        guard let area = args.first else { return .read }
        let action = args.count > 1 ? args[1] : ""
        let looking: Set<String> = ["view", "list", "status", "diff", "checks", "browse"]
        if ["auth", "help", "version", "--version"].contains(area) { return .read }
        if action == "delete" || (area == "repo" && action == "delete") { return .destructive }
        if area == "api" {
            let writes = args.contains(where: { ["-X", "--method"].contains($0) }) || args.contains(where: { $0.hasPrefix("-f") || $0.hasPrefix("-F") || $0 == "--field" || $0 == "--raw-field" })
            return writes ? .network : .read
        }
        return looking.contains(action) ? .read : .network
    }
}
