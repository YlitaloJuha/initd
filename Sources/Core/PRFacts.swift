import Foundation

/// A pull request as GitHub reports it. Only facts: nothing here was written by a model.
struct PullRequest: Identifiable, Equatable {
    /// The combined state of a PR's checks (GitHub's status check rollup).
    enum Checks: Equatable {
        case none, passed, running, failed
    }

    /// GitHub's `PullRequestState`. A closed PR that was merged is `merged`, never `closed`.
    enum State: String, CaseIterable, Codable {
        case open = "OPEN", merged = "MERGED", closed = "CLOSED"
    }

    enum ReviewDecision: String {
        case approved = "APPROVED", changesRequested = "CHANGES_REQUESTED", reviewRequired = "REVIEW_REQUIRED"
    }

    enum Mergeable: String {
        case mergeable = "MERGEABLE", conflicting = "CONFLICTING", unknown = "UNKNOWN"
    }

    struct File: Equatable {
        enum Change: String { case added = "ADDED", deleted = "DELETED", renamed = "RENAMED", copied = "COPIED", modified = "MODIFIED", changed = "CHANGED" }

        let path: String
        let change: Change
        var additions = 0
        var deletions = 0
    }

    /// One check run or commit status on the head commit.
    struct Check: Equatable {
        let name: String
        let state: Checks
    }

    /// A user or a team. Teams are written `org/slug`-free, as their slug.
    struct Reviewer: Hashable {
        let name: String
        var isTeam = false
    }

    /// The latest review from one person that approved or asked for changes.
    struct Review: Equatable {
        let author: String
        let decision: ReviewDecision
        let submittedAt: Date?
    }

    /// When someone was asked to review.
    struct RequestEvent: Equatable {
        let reviewer: Reviewer
        let at: Date
    }

    let number: Int
    let title: String
    let url: URL
    /// `owner/name`.
    let repo: String
    let author: String
    let body: String
    let isDraft: Bool
    let createdAt: Date
    let updatedAt: Date
    let baseRef: String
    let additions: Int
    let deletions: Int
    /// How many files the PR changes; `files` lists at most the first 100 of them.
    let changedFiles: Int
    let files: [File]
    let reviewDecision: ReviewDecision?
    let mergeable: Mergeable
    let checks: Checks
    /// The individual checks behind `checks`, as far as they were listed, and how many there are in all.
    let checkList: [Check]
    let checkCount: Int
    /// Review requests nobody has answered yet.
    let requested: [Reviewer]
    let reviews: [Review]
    let requestEvents: [RequestEvent]
    /// GitHub asks the viewer for a review, directly or through one of their teams (`review-requested:@me`).
    var requestedFromViewer = false
    /// The branch the changes are on. A fork's branch keeps its own name: `crossRepository` says it lives elsewhere.
    var headRef = ""
    var state: State = .open
    var crossRepository = false

    var id: String { "\(repo)#\(number)" }
    var repoName: String { repo.split(separator: "/").last.map(String.init) ?? repo }
    var lines: Int { additions + deletions }
    /// Every changed file is listed, so a rule that needs all of them can be applied.
    var filesComplete: Bool { files.count >= changedFiles }

    func isMine(_ viewer: String) -> Bool { !viewer.isEmpty && author.caseInsensitiveCompare(viewer) == .orderedSame }
}

/// One read of the desk: who is looking, and the pull requests that involve them.
struct PRPage: Equatable {
    let viewer: String
    let requests: [PullRequest]
    /// More matched than were fetched.
    let truncated: Bool
    /// GitHub answered with data and also reported a problem (for example one organisation that needs SSO).
    let warnings: [String]
    /// A fixed "now" for fixture files, so their ages do not drift from one day to the next.
    let now: Date?
}

/// The one `gh` call behind the desk: a GraphQL query with two searches, the PRs that involve you and the PRs whose
/// review is requested from you (`involves:` does not include review requests). Field names were checked against the
/// schema with `gh api graphql` introspection (gh 2.103, Nov 2026).
enum PRQuery {
    static let fragment = """
    fragment pr on PullRequest {
      number title url isDraft createdAt updatedAt body state
      author { login }
      repository { nameWithOwner }
      baseRefName headRefName isCrossRepository
      additions deletions changedFiles
      reviewDecision mergeable
      statusCheckRollup {
        state
        contexts(first: 50) {
          totalCount
          nodes { __typename ... on CheckRun { name status conclusion } ... on StatusContext { context state } }
        }
      }
      reviewRequests(first: 10) {
        nodes { requestedReviewer { __typename ... on User { login } ... on Bot { login } ... on Mannequin { login } ... on Team { slug } } }
      }
      latestOpinionatedReviews(first: 10) { nodes { author { login } state submittedAt } }
      timelineItems(itemTypes: [REVIEW_REQUESTED_EVENT], last: 10) {
        nodes { ... on ReviewRequestedEvent { createdAt requestedReviewer { __typename ... on User { login } ... on Team { slug } } } }
      }
      files(first: 100) { totalCount nodes { path changeType additions deletions } }
    }
    """

    static let query = """
    query($involved: String!, $requested: String!, $first: Int!) {
      viewer { login }
      involved: search(query: $involved, type: ISSUE, first: $first) { issueCount nodes { ...pr } }
      requested: search(query: $requested, type: ISSUE, first: $first) { issueCount nodes { ...pr } }
    }
    """ + "\n" + fragment

    /// The search words for a state. GitHub's `is:closed` includes merged PRs; the Closed filter means closed without
    /// merging, as JetBrains has it.
    static func qualifier(_ state: PullRequest.State) -> String {
        switch state {
        case .open: return "is:open"
        case .merged: return "is:merged"
        case .closed: return "is:closed is:unmerged"
        }
    }

    /// How many of each search to read: the open ones are what you work on; merged and closed ones are looked up.
    static func first(_ state: PullRequest.State) -> Int { state == .open ? 40 : 25 }

    /// Arguments for `gh`: one call for the pull requests in `state` that involve you or ask for your review.
    static func arguments(state: PullRequest.State = .open) -> [String] {
        let qualifier = qualifier(state)
        return [
            "api", "graphql",
            "-f", "query=\(query)",
            "-f", "involved=is:pr \(qualifier) involves:@me archived:false sort:updated-desc",
            "-f", "requested=is:pr \(qualifier) review-requested:@me archived:false sort:updated-desc",
            "-F", "first=\(first(state))",
        ]
    }
}

// MARK: - Reading the answer

extension PRPage {
    enum ReadError: Error, Equatable {
        case unreadable
        /// GitHub answered without data; its first error message.
        case noData(String)
    }

    /// Reads the JSON that `gh api graphql` prints (and fixture files in the same shape).
    static func decode(_ data: Data) -> Result<PRPage, ReadError> {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        guard let response = try? decoder.decode(Response.self, from: data) else { return .failure(.unreadable) }
        let messages = (response.errors ?? []).compactMap(\.message)
        guard let found = response.data else { return .failure(.noData(messages.first ?? "GitHub returned no data.")) }

        let requestedIDs = Set((found.requested?.nodes ?? []).compactMap { $0?.url })
        var seen = Set<String>()
        var requests: [PullRequest] = []
        for node in (found.involved?.nodes ?? []) + (found.requested?.nodes ?? []) {
            guard let node, var request = node.pullRequest, seen.insert(request.url.absoluteString).inserted else { continue }
            request.requestedFromViewer = requestedIDs.contains(request.url.absoluteString)
            requests.append(request)
        }
        let truncated = [found.involved, found.requested].contains { search in
            guard let search, let total = search.issueCount else { return false }
            return total > search.nodes.count
        }
        return .success(PRPage(viewer: found.viewer?.login ?? "", requests: requests, truncated: truncated, warnings: messages, now: response.fixtureNow))
    }
}

/// The JSON, as GitHub sends it. Everything is optional: a node that is not a PR comes back as `{}`, and GitHub
/// leaves out what a token may not see.
private struct Response: Decodable {
    struct Message: Decodable { let message: String? }
    struct Login: Decodable { let login: String? }
    struct Name: Decodable { let nameWithOwner: String? }
    struct Search: Decodable {
        let issueCount: Int?
        let nodes: [Node?]
    }

    struct Found: Decodable {
        let viewer: Login?
        let involved: Search?
        let requested: Search?
    }

    struct Actor: Decodable {
        let typename: String?
        let login: String?
        let slug: String?

        enum CodingKeys: String, CodingKey { case typename = "__typename", login, slug }

        var reviewer: PullRequest.Reviewer? {
            if let slug { return .init(name: slug, isTeam: true) }
            return login.map { .init(name: $0) }
        }
    }

    struct Context: Decodable {
        let typename: String?
        let name: String?
        let status: String?
        let conclusion: String?
        let context: String?
        let state: String?

        enum CodingKeys: String, CodingKey { case typename = "__typename", name, status, conclusion, context, state }

        var check: PullRequest.Check? {
            if let name { // a check run
                let state: PullRequest.Checks = status != "COMPLETED" ? .running : PRChecks.passing.contains(conclusion ?? "") ? .passed : .failed
                return .init(name: name, state: state)
            }
            guard let context else { return nil } // a commit status
            return .init(name: context, state: PRChecks.state(rollup: state))
        }
    }

    struct Rollup: Decodable {
        struct Contexts: Decodable {
            let totalCount: Int?
            let nodes: [Context?]?
        }

        let state: String?
        let contexts: Contexts?
    }

    struct Connection<Item: Decodable>: Decodable {
        let totalCount: Int?
        let nodes: [Item?]?
        var items: [Item] { (nodes ?? []).compactMap { $0 } }
    }

    struct Requested: Decodable { let requestedReviewer: Actor? }
    struct ReviewNode: Decodable {
        let author: Login?
        let state: String?
        let submittedAt: Date?
    }

    struct Event: Decodable {
        let createdAt: Date?
        let requestedReviewer: Actor?
    }

    struct FileNode: Decodable {
        let path: String?
        let changeType: String?
        let additions: Int?
        let deletions: Int?
    }

    struct Node: Decodable {
        let number: Int?
        let title: String?
        let url: String?
        let isDraft: Bool?
        let createdAt: Date?
        let updatedAt: Date?
        let body: String?
        let state: String?
        let author: Login?
        let repository: Name?
        let baseRefName: String?
        let headRefName: String?
        let isCrossRepository: Bool?
        let additions: Int?
        let deletions: Int?
        let changedFiles: Int?
        let reviewDecision: String?
        let mergeable: String?
        let statusCheckRollup: Rollup?
        let reviewRequests: Connection<Requested>?
        let latestOpinionatedReviews: Connection<ReviewNode>?
        let timelineItems: Connection<Event>?
        let files: Connection<FileNode>?

        var pullRequest: PullRequest? {
            guard let number, let title, let url = url.flatMap(URL.init(string:)), let repo = repository?.nameWithOwner else { return nil }
            let checks = (statusCheckRollup?.contexts?.nodes ?? []).compactMap { $0?.check }
            var request = PullRequest(
                number: number, title: title, url: url, repo: repo,
                author: author?.login ?? "ghost", body: body ?? "", isDraft: isDraft ?? false,
                createdAt: createdAt ?? .distantPast, updatedAt: updatedAt ?? createdAt ?? .distantPast,
                baseRef: baseRefName ?? "the base branch",
                additions: additions ?? 0, deletions: deletions ?? 0,
                changedFiles: changedFiles ?? files?.totalCount ?? files?.items.count ?? 0,
                files: (files?.items ?? []).compactMap { file in
                    guard let path = file.path else { return nil }
                    return .init(path: path, change: file.changeType.flatMap(PullRequest.File.Change.init) ?? .modified,
                                 additions: file.additions ?? 0, deletions: file.deletions ?? 0)
                },
                reviewDecision: reviewDecision.flatMap(PullRequest.ReviewDecision.init),
                mergeable: mergeable.flatMap(PullRequest.Mergeable.init) ?? .unknown,
                checks: statusCheckRollup.map { PRChecks.state(rollup: $0.state) } ?? PullRequest.Checks.none,
                checkList: checks,
                checkCount: statusCheckRollup?.contexts?.totalCount ?? checks.count,
                requested: (reviewRequests?.items ?? []).compactMap { $0.requestedReviewer?.reviewer },
                reviews: (latestOpinionatedReviews?.items ?? []).compactMap { review in
                    guard let login = review.author?.login, let decision = review.state.flatMap(PullRequest.ReviewDecision.init) else { return nil }
                    return .init(author: login, decision: decision, submittedAt: review.submittedAt)
                },
                requestEvents: (timelineItems?.items ?? []).compactMap { event in
                    guard let at = event.createdAt, let reviewer = event.requestedReviewer?.reviewer else { return nil }
                    return .init(reviewer: reviewer, at: at)
                }
            )
            request.headRef = headRefName ?? ""
            request.state = state.flatMap(PullRequest.State.init) ?? .open
            request.crossRepository = isCrossRepository ?? false
            return request
        }
    }

    let data: Found?
    let errors: [Message]?
    /// Not GitHub's: fixture files may carry the moment they describe.
    let fixtureNow: Date?
}

/// How GitHub's check states map to the four the desk shows.
enum PRChecks {
    /// Conclusions of a finished check run that do not block a merge.
    static let passing: Set<String> = ["SUCCESS", "NEUTRAL", "SKIPPED"]

    /// `StatusState`: SUCCESS, FAILURE, ERROR, PENDING, EXPECTED (introspected Nov 2026).
    static func state(rollup: String?) -> PullRequest.Checks {
        switch rollup {
        case "SUCCESS": return .passed
        case "FAILURE", "ERROR": return .failed
        case "PENDING", "EXPECTED": return .running
        default: return .none
        }
    }
}
