import Foundation

/// What initd needs on this Mac (Claude Code, the GitHub CLI, git), read from free local commands: `claude
/// --version`, `claude auth status`, `gh auth status`, `git --version`. Never a model call.
enum Requirements {
    enum Tool: String, CaseIterable { case claude, github, git }

    enum State: Equatable {
        case checking
        /// Ready; the detail is a version or "signed in as …" when known.
        case ready(String?)
        case missing
        case signedOut
        /// Installed, but its answer couldn't be read (an old CLI, a timeout): shown as installed, not as a failure.
        case unclear(String?)

        var isReady: Bool {
            switch self {
            case .ready, .unclear: return true
            case .checking, .missing, .signedOut: return false
            }
        }
    }

    /// One command's result: its exit status and what it printed.
    struct Output: Equatable {
        var status: Int32
        var output: String
        var error: String = ""
    }

    /// `/usr/bin/env` exits 127 when the tool isn't on the path; a missing `-claudeExecutable` fails to start (-1).
    static func notFound(_ result: Output) -> Bool { result.status == 127 || result.status == -1 }

    // MARK: Claude Code

    /// "2.1.332 (Claude Code)" -> "2.1.332".
    static func claudeVersion(_ output: String) -> String? {
        let word = output.split(whereSeparator: { $0 == " " || $0.isNewline }).first.map(String.init)
        guard let word, word.first?.isNumber == true else { return nil }
        return word
    }

    /// From `claude --version` and `claude auth status --json` (which exits 0 when signed in and 1 when not).
    static func claude(version: Output, auth: Output?) -> State {
        if notFound(version) { return .missing }
        let number = version.status == 0 ? claudeVersion(version.output) : nil
        guard let auth else { return .unclear(number) }
        if let data = auth.output.data(using: .utf8),
           let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let loggedIn = object["loggedIn"] as? Bool {
            return loggedIn ? .ready(number) : .signedOut
        }
        // An older CLI without `auth status` says nothing useful: don't claim either way.
        return .unclear(number)
    }

    // MARK: GitHub CLI

    /// The login in `gh auth status` output: "Logged in to github.com account tess (keyring)" in current versions,
    /// "Logged in to github.com as tess (…)" in older ones.
    static func githubLogin(_ text: String) -> String? {
        for marker in [" account ", " as "] {
            for line in text.split(whereSeparator: \.isNewline) where line.contains("Logged in to") {
                guard let range = line.range(of: marker) else { continue }
                let rest = line[range.upperBound...]
                if let login = rest.split(separator: " ").first { return String(login) }
            }
        }
        return nil
    }

    /// From `gh auth status`: exit 0 signed in, 1 (or "gh auth login" in its answer) signed out.
    static func github(_ result: Output) -> State {
        if notFound(result) { return .missing }
        if result.status == 0 { return .ready(githubLogin(result.output + "\n" + result.error)) }
        if result.status == 1 || result.status == 4 || (result.output + result.error).contains("gh auth login") { return .signedOut }
        return .unclear(nil)
    }

    // MARK: git

    /// "git version 2.39.5 (Apple Git-154)" -> "2.39.5".
    static func git(_ result: Output) -> State {
        if notFound(result) || result.status != 0 { return .missing }
        let words = result.output.split(separator: " ")
        return .ready(words.count >= 3 ? String(words[2]).trimmingCharacters(in: .whitespacesAndNewlines) : nil)
    }

    // MARK: Words

    /// The requirement's line on the first-launch screen.
    static func line(_ tool: Tool, _ state: State) -> String {
        switch (tool, state) {
        case (.claude, .checking): return "Claude Code: checking…"
        case (.claude, .ready(let version)), (.claude, .unclear(let version)): return version.map { "Claude Code \($0)" } ?? "Claude Code"
        case (.claude, .missing): return "Claude Code isn't installed, or isn't where initd looks. Install it, then press Check again."
        case (.claude, .signedOut): return "Claude Code isn't signed in. In Terminal: claude auth login"
        case (.github, .checking): return "GitHub CLI: checking…"
        case (.github, .ready(let login)): return login.map { "GitHub CLI, signed in as \($0)" } ?? "GitHub CLI, signed in"
        case (.github, .unclear): return "GitHub CLI"
        case (.github, .missing): return "GitHub CLI isn't installed. Pull requests won't show. In Terminal: brew install gh"
        case (.github, .signedOut): return "GitHub CLI isn't signed in. Pull requests won't show. In Terminal: gh auth login"
        case (.git, .checking): return "git: checking…"
        case (.git, .ready(let version)), (.git, .unclear(let version)): return version.map { "git \($0)" } ?? "git"
        case (.git, .missing), (.git, .signedOut): return "git isn't installed. In Terminal: xcode-select --install"
        }
    }

    /// The command to copy when something is missing, or nil when nothing needs doing.
    static func command(_ tool: Tool, _ state: State) -> String? {
        switch (tool, state) {
        case (.claude, .missing): return "curl -fsSL https://claude.ai/install.sh | bash"
        case (.claude, .signedOut): return "claude auth login"
        case (.github, .missing): return "brew install gh && gh auth login"
        case (.github, .signedOut): return "gh auth login"
        case (.git, .missing): return "xcode-select --install"
        default: return nil
        }
    }

    /// `-ghStatus missing|signedOut` and `-claudeStatus missing|signedOut` stand in for the real answers in
    /// screenshots; anything else means "ask the tool".
    static func faked(_ value: String?) -> State? {
        switch value {
        case "missing": return .missing
        case "signedOut": return .signedOut
        default: return nil
        }
    }
}

/// Which empty case the workspace is in, so each screen says the one thing that is missing.
enum WorkspaceState: Equatable {
    /// No folder chosen yet: first launch.
    case noWorkspace
    /// A folder is chosen and still being scanned.
    case scanning
    /// A folder with no git repos in it.
    case noRepos(folder: String)
    case ready

    static func of(root: URL?, scanned: Bool, repoCount: Int) -> WorkspaceState {
        guard let root else { return .noWorkspace }
        guard scanned else { return .scanning }
        return repoCount == 0 ? .noRepos(folder: root.lastPathComponent) : .ready
    }
}
