import AppKit

/// What a conversation is about: a repo, or one read-only branch of it that belongs to someone else.
struct ChatTarget {
    let repo: Repo
    var readOnlyRef: String?
    var author: String?
    /// The user's home repo, when there is one: its house rules are given to the session.
    var home: URL?

    var id: String { repo.id + "@" + (readOnlyRef ?? "") }
    var isReadOnly: Bool { readOnlyRef != nil }
    var title: String { readOnlyRef ?? repo.name }
}

/// One conversation per target. Each owns its text storage and its `claude` process, so a session
/// keeps streaming while you look elsewhere and is simply there when you come back.
final class Conversation {
    let target: ChatTarget
    let storage = NSTextStorage()
    let session: ClaudeSession
    var isRunning = false
    var pending: ClaudeSession.Permission?
    var alwaysAllow = Set<String>()
    var textBlockStart: Int?
    /// The folded line that stands for a run of consecutive steps.
    var stepRange: NSRange?
    var stepCount = 0
    /// True for one turn started by the Push or Pull Request button: pushing is allowed without a prompt.
    var remoteGranted = false
    /// File name of the house rules this session was started with, if any.
    private(set) var houseRules: String?

    init(target: ChatTarget) {
        self.target = target
        var arguments: [String] = []
        var system: [String] = []
        if let home = target.home {
            if home != target.repo.url { arguments += ["--add-dir", home.path] }
            if let rules = HouseRules.load(from: home) {
                houseRules = rules.name
                system.append("These are the user's house rules, from their home repo at \(home.path). Follow them in every repo:\n\n\(rules.text)")
            }
            system += HomeRepo.sessionInstructions(home: home, repo: target.repo.name)
        }
        if let ref = target.readOnlyRef {
            arguments += ["--disallowedTools", "Edit", "Write", "NotebookEdit"]
            system.append(
                "The user is viewing the branch \(ref) read-only; it belongs to \(target.author ?? "a colleague"). "
                    + "Inspect it with git commands that take a ref (git log, git show, git diff main...\(ref)). "
                    + "Never check it out, modify files, commit or push."
            )
        }
        if !target.isReadOnly { system.append(GitPolicy.instruction) }
        if !system.isEmpty { arguments += ["--append-system-prompt", system.joined(separator: "\n\n")] }
        session = ClaudeSession(directory: target.repo.url, extraArguments: arguments)
    }
}
