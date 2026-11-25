import Foundation

/// Catch-up as triage: what needs you, why, and one action each; then what is moving and what is done. Pure rules
/// over facts the app already has (conversation states, the PR desk, local git, the health alarm), in a fixed order
/// so the same facts always give the same screen.
enum Triage {
    /// The kinds of thing that need you, in the order they are listed.
    enum Kind: Int, Comparable {
        /// Claude waits for an answer, a permission or a plan approval.
        case claudeWaiting
        /// A turn failed and nobody has looked.
        case claudeFailed
        /// Someone asked you to review their pull request.
        case reviewRequested
        /// Your pull request has failed checks, changes requested or conflicts.
        case pullRequestBlocked
        /// A secret may be committed (the one health problem that is shown outside Health).
        case secret
        /// Your branch is behind its base while you have work on it.
        case behindBase
        /// Your pull request is approved and green: merge it on GitHub.
        case pullRequestReady

        static func < (a: Kind, b: Kind) -> Bool { a.rawValue < b.rawValue }
    }

    /// The one thing a row's button does.
    enum Action: Equatable {
        case answer(conversation: String)
        case openConversation(String)
        case review(pullRequest: String)
        case openPullRequest(String)
        case openOnGitHub(URL)
        case rebase(repo: String)
        case health(repo: String)
        case openRepo(String)

        var label: String {
            switch self {
            case .answer: return "Answer"
            case .review: return "Review"
            case .rebase: return "Rebase"
            case .health: return "Health"
            case .openOnGitHub: return "Open on GitHub"
            case .openConversation, .openPullRequest, .openRepo: return "Open"
            }
        }
    }

    struct Item: Equatable, Identifiable {
        let id: String
        let kind: Kind?
        /// One strong line: what.
        let title: String
        /// One muted line: why.
        let why: String
        let action: Action?
        /// For the order inside a kind: oldest first. Nil sorts after dated items, then by title.
        let since: Date?
    }

    // MARK: Inputs

    struct Conversation: Equatable {
        let id: String
        let title: String
        let state: NeedsYou.State
        let since: Date
    }

    struct Repo: Equatable {
        let id: String
        let name: String
        var branch: String?
        var base: String = ""
        var hasCommits = true
        var newOnBase = 0
        var subjects: [String] = []
        var behind = 0
        var ahead = 0
        var uncommitted = 0

        var onBase: Bool { branch.map { base.hasSuffix($0) } ?? false }
        var needsRebase: Bool { behind > 0 && !onBase && branch != nil }
    }

    struct Alarm: Equatable {
        let repoID: String
        let repoName: String
        /// Where the secret may be: "tools/upload.py:3".
        let place: String
    }

    struct Input {
        var conversations: [Conversation] = []
        var repos: [Repo] = []
        var pullRequests: [PRDesk.Row] = []
        var viewer = ""
        var alarms: [Alarm] = []
        var now = Date()
    }

    // MARK: Output

    struct Screen: Equatable {
        /// Every item that needs you, in order. The screen shows `shown` of them and "{n} more" for the rest.
        let needsYou: [Item]
        let moving: [Item]
        let done: [Item]
        /// Repos with nothing to say, by name.
        let quiet: [String]
        /// Repos with no commits yet, by name.
        let empty: [String]

        static let cap = 9

        var shown: [Item] { Array(needsYou.prefix(Self.cap)) }
        var more: Int { max(0, needsYou.count - Self.cap) }

        /// Counts only what needs you.
        var headline: String { Triage.headline(needsYou.count) }

        var quietLine: String? {
            guard !quiet.isEmpty else { return nil }
            return quiet.count == 1 ? "1 repo up to date" : "\(quiet.count) repos up to date"
        }
    }

    static func headline(_ count: Int) -> String {
        switch count {
        case 0: return "All quiet. Nothing needs you."
        case 1: return "One thing needs you."
        default: return "\(count) things need you."
        }
    }

    // MARK: Rules

    static func screen(_ input: Input) -> Screen {
        var needs: [Item] = []
        var moving: [Item] = []
        var done: [Item] = []
        var busy: Set<String> = [] // repo names with something to say

        for conversation in input.conversations {
            switch conversation.state {
            case .waiting(_, let line):
                needs.append(Item(id: "c:" + conversation.id, kind: .claudeWaiting, title: "\(conversation.title): Claude is waiting for you",
                                  why: line, action: .answer(conversation: conversation.id), since: conversation.since))
            case .failed(let message):
                // The title already says it stopped, so the reason is the error alone.
                needs.append(Item(id: "c:" + conversation.id, kind: .claudeFailed, title: "\(conversation.title): Claude stopped",
                                  why: message.isEmpty ? "With an error" : message, action: .openConversation(conversation.id), since: conversation.since))
            case .working:
                moving.append(Item(id: "c:" + conversation.id, kind: nil, title: "\(conversation.title): Claude is working",
                                   why: conversation.state.line, action: .openConversation(conversation.id), since: conversation.since))
            case .ready(let summary):
                done.append(Item(id: "c:" + conversation.id, kind: nil, title: "\(conversation.title): Claude finished",
                                 why: summary, action: .openConversation(conversation.id), since: conversation.since))
            case .idle, .stopped:
                continue
            }
            busy.insert(conversation.title.components(separatedBy: " · ").first ?? conversation.title)
        }

        for row in input.pullRequests {
            let request = row.request
            let mine = request.isMine(input.viewer)
            let label = "#\(request.number) \(request.title)"
            switch row.place.section {
            case .waitingOnYou where !mine:
                let asked = row.place.waitingSince.map { " \(PRAge.short(from: $0, to: input.now)) ago" } ?? ""
                needs.append(Item(id: "pr:" + request.id, kind: .reviewRequested, title: "Review \(label)",
                                  why: "\(request.author) asked\(asked) · \(row.size) · \(row.depth.tier.rawValue.lowercased())",
                                  action: .review(pullRequest: request.id), since: row.place.waitingSince))
            case .waitingOnYou:
                let blockers = PRDesk.blockers(request)
                if blockers.isEmpty {
                    needs.append(Item(id: "pr:" + request.id, kind: .pullRequestBlocked, title: "\(label): no reviewer asked",
                                      why: "A review is required. Ask someone on GitHub.", action: .openPullRequest(request.id), since: row.place.waitingSince))
                } else {
                    needs.append(Item(id: "pr:" + request.id, kind: .pullRequestBlocked, title: "\(label): \(blockers[0])",
                                      why: blockedWhy(request), action: .openPullRequest(request.id), since: row.place.waitingSince))
                }
            case .ready where mine:
                needs.append(Item(id: "pr:" + request.id, kind: .pullRequestReady, title: "#\(request.number) is approved and green",
                                  why: "\(request.title) · merge it on GitHub when you're ready.", action: .openOnGitHub(request.url), since: request.updatedAt))
            case .waitingOnOthers where mine:
                let waiting = row.facts.first { $0.text.hasPrefix("waiting on") || $0.text.hasPrefix("checks running") }?.text ?? "waiting on others"
                moving.append(Item(id: "pr:" + request.id, kind: nil, title: label, why: "\(request.repoName) · \(waiting)",
                                   action: .openPullRequest(request.id), since: row.place.waitingSince))
            default:
                continue
            }
            busy.insert(request.repoName)
        }

        for alarm in input.alarms {
            needs.append(Item(id: "secret:" + alarm.repoID, kind: .secret, title: "\(alarm.repoName): a secret may be committed",
                              why: "Found at \(alarm.place). Check it before you push.", action: .health(repo: alarm.repoID), since: nil))
            busy.insert(alarm.repoName)
        }

        var quiet: [String] = []
        var empty: [String] = []
        for repo in input.repos {
            guard repo.hasCommits else {
                empty.append(repo.name)
                continue
            }
            var said = false
            if repo.needsRebase, let branch = repo.branch {
                var why = repo.newOnBase > 0 ? "\(repo.newOnBase) new on \(repo.base)" : "\(repo.base) moved on"
                if let first = repo.subjects.first { why += ": \(first)" }
                if repo.uncommitted > 0 { why += " · \(repo.uncommitted) uncommitted" }
                needs.append(Item(id: "rebase:" + repo.id, kind: .behindBase, title: "\(branch) in \(repo.name) is \(repo.behind) behind \(repo.base)",
                                  why: why, action: .rebase(repo: repo.id), since: nil))
                said = true
            } else if repo.newOnBase > 0 {
                let subjects = repo.subjects.prefix(2).joined(separator: " · ")
                moving.append(Item(id: "news:" + repo.id, kind: nil, title: "\(repo.newOnBase) new on \(repo.base) in \(repo.name)",
                                   why: subjects.isEmpty ? "Pulled in the background" : subjects, action: .openRepo(repo.id), since: nil))
                said = true
            }
            if !said && !busy.contains(repo.name) { quiet.append(repo.name) }
        }

        return Screen(needsYou: needs.sorted(by: inOrder), moving: moving.sorted(by: inOrder), done: done.sorted(by: inOrder),
                      quiet: quiet.sorted { $0.lowercased() < $1.lowercased() }, empty: empty.sorted { $0.lowercased() < $1.lowercased() })
    }

    /// Kind first; inside a kind the oldest first, undated after dated, then by title.
    static func inOrder(_ a: Item, _ b: Item) -> Bool {
        let ka = a.kind?.rawValue ?? Int.max, kb = b.kind?.rawValue ?? Int.max
        if ka != kb { return ka < kb }
        switch (a.since, b.since) {
        case let (x?, y?) where x != y: return x < y
        case (_?, nil): return true
        case (nil, _?): return false
        default: return (a.title.lowercased(), a.id) < (b.title.lowercased(), b.id)
        }
    }

    /// The first two failing checks, else who asked for changes, else the conflict.
    static func blockedWhy(_ request: PullRequest) -> String {
        let failing = request.checkList.filter { $0.state == .failed }.map(\.name)
        if request.checks == .failed, !failing.isEmpty { return failing.prefix(2).joined(separator: ", ") + (failing.count > 2 ? " and \(failing.count - 2) more" : "") }
        if request.reviewDecision == .changesRequested {
            let who = request.reviews.filter { $0.decision == .changesRequested }.map(\.author)
            if !who.isEmpty { return "Changes requested by " + PRPaths.list(who) }
        }
        if request.mergeable == .conflicting { return "Conflicts with \(request.baseRef)" }
        return PRDesk.blockers(request).joined(separator: " · ")
    }
}
