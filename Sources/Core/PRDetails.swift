import CryptoKit
import Foundation

/// One pull request in full, as `gh pr view --json` reports it: what the details page of the Pull Requests tool
/// window shows. Read on demand for one PR at a time; until it arrives, the page shows what the list already knew
/// (`init(summary:)`).
struct PRDetails: Equatable {
    struct Commit: Equatable {
        let oid: String
        let headline: String
        let body: String
        let author: String
        let date: Date?

        var short: String { String(oid.prefix(7)) }
    }

    struct Check: Equatable {
        let name: String
        let state: PullRequest.Checks
        /// The workflow a check run belongs to ("CI"), when GitHub says.
        var workflow: String?
        var url: URL?
    }

    /// Someone asked to review, or who did: their latest word, else that they were asked.
    struct Reviewer: Equatable {
        enum State: Equatable { case requested, approved, changesRequested, commented, dismissed }

        let name: String
        var isTeam = false
        let state: State

        var stateText: String {
            switch state {
            case .requested: return "review requested"
            case .approved: return "approved"
            case .changesRequested: return "changes requested"
            case .commented: return "commented"
            case .dismissed: return "review dismissed"
            }
        }
    }

    /// One entry of the conversation: a comment, or a review that said something or decided something.
    struct Entry: Equatable {
        enum Kind: Equatable { case comment, approved, changesRequested, reviewed, dismissed }

        let kind: Kind
        let author: String
        let date: Date?
        let body: String

        /// "commented", "approved", "requested changes".
        var verb: String {
            switch kind {
            case .comment: return "commented"
            case .approved: return "approved"
            case .changesRequested: return "requested changes"
            case .reviewed: return "reviewed"
            case .dismissed: return "had a review dismissed"
            }
        }
    }

    let number: Int
    let title: String
    let url: URL
    /// `owner/name`.
    let repo: String
    let state: PullRequest.State
    let isDraft: Bool
    let author: String
    let body: String
    let base: String
    let head: String
    /// The commits GitHub has for each side; empty when only the list's facts are known.
    var baseOid = ""
    var headOid = ""
    var crossRepository = false
    /// Whose repository the head branch is in: the fork's owner for a PR from a fork.
    var headOwner = ""
    let createdAt: Date
    let updatedAt: Date
    var mergedAt: Date?
    var closedAt: Date?
    let additions: Int
    let deletions: Int
    let changedFiles: Int
    let files: [PullRequest.File]
    var commits: [Commit] = []
    let checks: [Check]
    let reviewers: [Reviewer]
    var conversation: [Entry] = []
    var labels: [String] = []
    let reviewDecision: PullRequest.ReviewDecision?
    let mergeable: PullRequest.Mergeable
    /// False until `gh pr view` answered: commits, the conversation and the exact commits are not known yet.
    var complete = true

    var id: String { "\(repo)#\(number)" }
    var repoName: String { repo.split(separator: "/").last.map(String.init) ?? repo }

    // MARK: Words

    /// "Open", "Draft", "Merged", "Closed".
    var stateText: String {
        switch state {
        case .open: return isDraft ? "Draft" : "Open"
        case .merged: return "Merged"
        case .closed: return "Closed"
        }
    }

    /// Where the changes go and where they come from, JetBrains' way round: "main ← chore/ci-cache". A fork's
    /// branch is named with its owner, as GitHub writes it.
    var branches: String {
        let from = crossRepository && !headOwner.isEmpty ? "\(headOwner):\(head)" : head
        return "\(base) ← \(from)"
    }

    /// "3 checks passed", "1 of 3 checks failed", "2 of 3 checks running", "No checks".
    var checksText: String {
        guard !checks.isEmpty else { return "No checks" }
        let failed = checks.filter { $0.state == .failed }.count
        let running = checks.filter { $0.state == .running }.count
        let total = checks.count
        if failed > 0 { return total == 1 ? "1 check failed" : "\(failed) of \(total) checks failed" }
        if running > 0 { return total == 1 ? "1 check running" : "\(running) of \(total) checks running" }
        return total == 1 ? "1 check passed" : "\(total) checks passed"
    }

    var overallChecks: PullRequest.Checks {
        if checks.isEmpty { return .none }
        if checks.contains(where: { $0.state == .failed }) { return .failed }
        if checks.contains(where: { $0.state == .running }) { return .running }
        return .passed
    }

    /// "aiko opened this 3 days ago", or "merged 2 days ago" once it is in.
    func opened(now: Date) -> String {
        if state == .merged, let mergedAt { return "\(author) · merged \(PRAge.long(from: mergedAt, to: now)) ago" }
        if state == .closed, let closedAt { return "\(author) · closed \(PRAge.long(from: closedAt, to: now)) ago" }
        return "\(author) opened this \(PRAge.long(from: createdAt, to: now)) ago"
    }

    /// The file's diff on GitHub: the Files tab, at the file's anchor (`diff-` and the SHA-256 of its path).
    func gitHubURL(for path: String) -> URL {
        let anchor = SHA256.hash(data: Data(path.utf8)).map { String(format: "%02x", $0) }.joined()
        return URL(string: url.absoluteString + "/files#diff-" + anchor) ?? url
    }

    /// The conversation as a markdown page for the editor: the description first, then each comment and review in
    /// the order they were written. Bodies are other people's markdown and are shown as written.
    func conversationPage(now: Date) -> String {
        var parts = ["# \(title) #\(number)", "\(opened(now: now)) · `\(branches)` · [Open on GitHub](\(url.absoluteString))"]
        let description = body.trimmingCharacters(in: .whitespacesAndNewlines)
        parts.append(description.isEmpty ? "*No description.*" : description)
        for entry in conversation {
            let when = entry.date.map { " · \(PRAge.long(from: $0, to: now)) ago" } ?? ""
            parts.append("---")
            parts.append("### \(entry.author) \(entry.verb)\(when)")
            let text = entry.body.trimmingCharacters(in: .whitespacesAndNewlines)
            if !text.isEmpty { parts.append(text) }
        }
        if conversation.isEmpty { parts.append("---\n\n*No comments yet.*") }
        return parts.joined(separator: "\n\n") + "\n"
    }
}

// MARK: - From the list

extension PRDetails {
    /// What the list already knows, shown at once while `gh pr view` is asked for the rest.
    init(summary request: PullRequest) {
        var reviewers = request.requested.map { Reviewer(name: $0.name, isTeam: $0.isTeam, state: .requested) }
        for review in request.reviews where !reviewers.contains(where: { $0.name.caseInsensitiveCompare(review.author) == .orderedSame }) {
            reviewers.append(Reviewer(name: review.author, state: review.decision == .approved ? .approved : .changesRequested))
        }
        self.init(
            number: request.number, title: request.title, url: request.url, repo: request.repo, state: request.state,
            isDraft: request.isDraft, author: request.author, body: request.body, base: request.baseRef, head: request.headRef,
            crossRepository: request.crossRepository, createdAt: request.createdAt, updatedAt: request.updatedAt,
            additions: request.additions, deletions: request.deletions, changedFiles: request.changedFiles, files: request.files,
            checks: request.checkList.map { Check(name: $0.name, state: $0.state) },
            reviewers: reviewers, reviewDecision: request.reviewDecision, mergeable: request.mergeable, complete: false
        )
    }
}

// MARK: - Asking gh

/// `gh pr view --json`: the fields the details page uses, checked against `gh pr view --json` (gh 2.103, Nov 2026).
enum PRDetailsQuery {
    static let fields = [
        "number", "title", "url", "state", "isDraft", "author", "body", "baseRefName", "headRefName", "baseRefOid",
        "headRefOid", "isCrossRepository", "headRepositoryOwner", "createdAt", "updatedAt", "mergedAt", "closedAt",
        "additions", "deletions", "changedFiles", "files", "commits", "statusCheckRollup", "reviewRequests",
        "latestReviews", "reviews", "comments", "labels", "reviewDecision", "mergeable",
    ]

    static func arguments(number: Int, repo: String) -> [String] {
        ["pr", "view", String(number), "--repo", repo, "--json", fields.joined(separator: ",")]
    }
}

extension PRDetails {
    /// Reads what `gh pr view --json` prints (and fixture files in the same shape). `repo` is `owner/name`: gh's
    /// answer does not repeat it.
    static func decode(_ data: Data, repo: String) -> PRDetails? {
        let decoder = JSONDecoder()
        let plain = ISO8601DateFormatter()
        let fractional = ISO8601DateFormatter()
        fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        decoder.dateDecodingStrategy = .custom { decoder in
            let text = try decoder.singleValueContainer().decode(String.self)
            guard let date = plain.date(from: text) ?? fractional.date(from: text) else {
                throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "not a date: \(text)"))
            }
            return date
        }
        /// gh writes Go's zero time ("0001-01-01T00:00:00Z") for a moment that has not happened.
        func real(_ date: Date?) -> Date? { date.flatMap { $0.timeIntervalSince1970 > 0 ? $0 : nil } }
        guard let view = try? decoder.decode(ViewAnswer.self, from: data), let number = view.number, let title = view.title,
              let url = view.url.flatMap(URL.init(string:))
        else { return nil }
        let author = view.author?.login ?? "ghost"

        // Reviewers: the latest word of everyone who reviewed, then everyone still asked. The author's own
        // comments on their PR are not a review of it.
        var reviewers: [Reviewer] = []
        for review in view.latestReviews ?? [] {
            guard let name = review.author?.login, name.caseInsensitiveCompare(author) != .orderedSame,
                  !reviewers.contains(where: { $0.name.caseInsensitiveCompare(name) == .orderedSame })
            else { continue }
            reviewers.append(Reviewer(name: name, state: reviewState(review.state)))
        }
        for request in view.reviewRequests ?? [] {
            let team = request.typename == "Team"
            guard let name = team ? (request.slug ?? request.name) : request.login else { continue }
            // Asked again after reviewing: the new request is what waits.
            reviewers.removeAll { !$0.isTeam && $0.name.caseInsensitiveCompare(name) == .orderedSame }
            reviewers.append(Reviewer(name: name, isTeam: team, state: .requested))
        }

        var conversation: [Entry] = (view.comments ?? []).compactMap { comment in
            guard let body = comment.body else { return nil }
            return Entry(kind: .comment, author: comment.author?.login ?? "ghost", date: comment.createdAt, body: body)
        }
        for review in view.reviews ?? [] {
            let body = review.body ?? ""
            let kind: Entry.Kind
            switch review.state {
            case "APPROVED": kind = .approved
            case "CHANGES_REQUESTED": kind = .changesRequested
            case "DISMISSED": kind = .dismissed
            default: kind = .reviewed
            }
            // A plain review without words only holds comments on lines, which this page does not show.
            if kind == .reviewed, body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { continue }
            conversation.append(Entry(kind: kind, author: review.author?.login ?? "ghost", date: review.submittedAt, body: body))
        }
        conversation.sort { ($0.date ?? .distantPast) < ($1.date ?? .distantPast) }

        return PRDetails(
            number: number, title: title, url: url, repo: repo,
            state: view.state.flatMap(PullRequest.State.init) ?? .open, isDraft: view.isDraft ?? false,
            author: author, body: view.body ?? "", base: view.baseRefName ?? "", head: view.headRefName ?? "",
            baseOid: view.baseRefOid ?? "", headOid: view.headRefOid ?? "", crossRepository: view.isCrossRepository ?? false,
            headOwner: view.headRepositoryOwner?.login ?? "",
            createdAt: view.createdAt ?? .distantPast, updatedAt: view.updatedAt ?? view.createdAt ?? .distantPast,
            mergedAt: real(view.mergedAt), closedAt: real(view.closedAt),
            additions: view.additions ?? 0, deletions: view.deletions ?? 0,
            changedFiles: view.changedFiles ?? view.files?.count ?? 0,
            files: (view.files ?? []).compactMap { file in
                guard let path = file.path else { return nil }
                return PullRequest.File(path: path, change: file.changeType.flatMap(PullRequest.File.Change.init) ?? .modified,
                                        additions: file.additions ?? 0, deletions: file.deletions ?? 0)
            },
            commits: (view.commits ?? []).compactMap { commit in
                guard let oid = commit.oid else { return nil }
                let who = commit.authors?.first.flatMap { $0.login?.isEmpty == false ? $0.login : $0.name } ?? "unknown"
                return Commit(oid: oid, headline: commit.messageHeadline ?? "", body: commit.messageBody ?? "", author: who, date: commit.committedDate)
            },
            checks: (view.statusCheckRollup ?? []).compactMap(\.check),
            reviewers: reviewers, conversation: conversation, labels: (view.labels ?? []).compactMap(\.name),
            reviewDecision: view.reviewDecision.flatMap(PullRequest.ReviewDecision.init),
            mergeable: view.mergeable.flatMap(PullRequest.Mergeable.init) ?? .unknown
        )
    }

    private static func reviewState(_ state: String?) -> Reviewer.State {
        switch state {
        case "APPROVED": return .approved
        case "CHANGES_REQUESTED": return .changesRequested
        case "DISMISSED": return .dismissed
        default: return .commented
        }
    }
}

/// `gh pr view --json` as gh prints it. Everything is optional: GitHub leaves out what a token may not see.
private struct ViewAnswer: Decodable {
    struct Login: Decodable {
        let login: String?
        let name: String?
    }

    struct File: Decodable {
        let path: String?
        let changeType: String?
        let additions: Int?
        let deletions: Int?
    }

    struct Commit: Decodable {
        let oid: String?
        let messageHeadline: String?
        let messageBody: String?
        let committedDate: Date?
        let authors: [Login]?
    }

    /// A check run (`name`, `status`, `conclusion`) or a commit status (`context`, `state`).
    struct Check: Decodable {
        let typename: String?
        let name: String?
        let status: String?
        let conclusion: String?
        let workflowName: String?
        let detailsUrl: String?
        let context: String?
        let state: String?
        let targetUrl: String?

        enum CodingKeys: String, CodingKey { case typename = "__typename", name, status, conclusion, workflowName, detailsUrl, context, state, targetUrl }

        var check: PRDetails.Check? {
            if let name, typename != "StatusContext" {
                let state: PullRequest.Checks = status != "COMPLETED" ? .running : PRChecks.passing.contains(conclusion ?? "") ? .passed : .failed
                return .init(name: name, state: state, workflow: workflowName.flatMap { $0.isEmpty ? nil : $0 }, url: detailsUrl.flatMap(URL.init(string:)))
            }
            guard let context else { return nil }
            return .init(name: context, state: PRChecks.state(rollup: state), url: targetUrl.flatMap(URL.init(string:)))
        }
    }

    struct Requested: Decodable {
        let typename: String?
        let login: String?
        let name: String?
        let slug: String?

        enum CodingKeys: String, CodingKey { case typename = "__typename", login, name, slug }
    }

    struct Review: Decodable {
        let author: Login?
        let state: String?
        let body: String?
        let submittedAt: Date?
    }

    struct Comment: Decodable {
        let author: Login?
        let body: String?
        let createdAt: Date?
    }

    struct Label: Decodable { let name: String? }

    let number: Int?
    let title: String?
    let url: String?
    let state: String?
    let isDraft: Bool?
    let author: Login?
    let body: String?
    let baseRefName: String?
    let headRefName: String?
    let baseRefOid: String?
    let headRefOid: String?
    let isCrossRepository: Bool?
    let headRepositoryOwner: Login?
    let createdAt: Date?
    let updatedAt: Date?
    let mergedAt: Date?
    let closedAt: Date?
    let additions: Int?
    let deletions: Int?
    let changedFiles: Int?
    let files: [File]?
    let commits: [Commit]?
    let statusCheckRollup: [Check]?
    let reviewRequests: [Requested]?
    let latestReviews: [Review]?
    let reviews: [Review]?
    let comments: [Comment]?
    let labels: [Label]?
    let reviewDecision: String?
    let mergeable: String?
}
