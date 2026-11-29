import AppKit

/// The Pull Requests tool window's data and where it stands: the pull requests GitHub gave for each state, those
/// read in full, the page in front (the list or the create form), the pull request open in the editor, and the
/// list's filters. It lives as long as the window, so the tool window opens where it was left. Facts come from `gh`
/// (or fixture files); the rules that read and narrow them are in Sources/Core (`PRPage`, `PRList`, `PRDetails`,
/// `PRPublish`).
final class PullRequestStore: ObservableObject {
    enum Page: Equatable {
        case list
        case create
    }

    /// What the last action said, under the actions of the page it was pressed on.
    struct Note: Equatable {
        let text: String
        var failed = false
        /// Still going: "Fetching the pull request…".
        var working = false
    }

    @Published var page: Page = .list
    /// The pull request last opened in the editor, by id (`owner/repo#12`): its row stays marked in the list.
    @Published var selected: String?
    @Published var filter = PRList.Filter()
    @Published private(set) var pages: [PullRequest.State: PRPage] = [:]
    @Published private(set) var loading: Set<PullRequest.State> = []
    @Published private(set) var problem: GitHubProblem?
    @Published private(set) var details: [String: PRDetails] = [:]
    @Published private(set) var detailsLoading: Set<String> = []
    @Published private(set) var detailsProblem: [String: String] = [:]
    @Published var note: Note?
    /// What you are writing in each pull request's review box, by id.
    @Published var reviewText: [String: String] = [:]
    @Published var form = PRCreate.Form()
    /// The branches the form offers: yours (head) and the remote's (base); and whether the head is on the remote.
    @Published var heads: [String] = []
    @Published var bases: [String] = []
    @Published var headPushed = true
    @Published var drafting = false
    /// A review or a new pull request on its way to GitHub.
    @Published var publishing = false
    /// The commits each pull request's diffs run between, by id and head commit, once fetched.
    var ranges: [String: (base: String, head: String)] = [:]
    /// A part of the details page to bring into view once (`reviewBox`).
    @Published var scrollTarget: String?
    static let reviewBox = "review"

    /// Who is looking, as GitHub said.
    var viewer: String { pages[.open]?.viewer ?? pages.values.first?.viewer ?? "" }
    /// Fixture files carry the moment they describe, so ages in pictures do not drift.
    var now: Date { pages[filter.state]?.now ?? pages.values.compactMap(\.now).first ?? Date() }
    var loaded: Bool { pages[filter.state] != nil }
    var isLoading: Bool { loading.contains(filter.state) }

    func requests(_ state: PullRequest.State) -> [PullRequest] { pages[state]?.requests ?? [] }

    /// `home`: the repo in front, whose pull requests are numbered without its name.
    func rows(home: String?) -> [PRList.Row] {
        PRList.rows(requests(filter.state), filter: filter, viewer: viewer, now: now, home: home)
    }

    func request(id: String) -> PullRequest? {
        for state in PullRequest.State.allCases { if let found = pages[state]?.requests.first(where: { $0.id == id }) { return found } }
        return nil
    }

    /// The pull request in full when `gh pr view` answered, else what the list knew.
    func shown(id: String) -> PRDetails? {
        details[id] ?? request(id: id).map(PRDetails.init(summary:))
    }

    /// What GitHub left out, in words.
    var notes: [String] {
        guard let page = pages[filter.state] else { return [] }
        return (page.truncated ? ["Only the most recently updated pull requests are shown."] : [])
            + page.warnings.prefix(2).map { "GitHub left some out: \($0)" }
    }

    // MARK: Reading

    /// Reads one state's list. Without `force`, a list read already stays as it is. A read under way is waited
    /// for, not started again.
    @MainActor
    func load(_ state: PullRequest.State, force: Bool = false) async {
        if let running = reading[state] {
            await running.value
            if !force { return }
        }
        guard force || pages[state] == nil else { return }
        let task = Task { @MainActor in
            self.loading.insert(state)
            // `nil` only for the fixture's loading state, which stays loading so it can be pictured.
            guard let result = await Self.read(state) else { return }
            self.loading.remove(state)
            switch result {
            case .failure(let problem):
                self.problem = problem
            case .success(let page):
                self.problem = nil
                self.pages[state] = page
            }
        }
        reading[state] = task
        await task.value
        reading[state] = nil
    }

    private var reading: [PullRequest.State: Task<Void, Never>] = [:]

    /// Reads one pull request in full. Its page shows the list's facts until this answers.
    @MainActor
    func loadDetails(id: String, force: Bool = false) async {
        guard let request = request(id: id), !detailsLoading.contains(id), force || details[id] == nil else { return }
        detailsLoading.insert(id)
        let result = await Self.readDetails(request)
        detailsLoading.remove(id)
        switch result {
        case .success(let found):
            details[id] = found
            detailsProblem[id] = nil
        case .failure(let problem):
            detailsProblem[id] = problem.text
        }
    }

    /// The list's refresh button: the list in front again.
    @MainActor
    func refresh() async {
        await load(filter.state, force: true)
    }

    /// A pull request's own refresh button: its list and the pull request read again.
    @MainActor
    func refresh(id: String) async {
        await load(request(id: id)?.state ?? filter.state, force: true)
        await loadDetails(id: id, force: true)
    }

    // MARK: Where the facts come from

    /// `-prFixture YES` reads files written by scripts/fixture.sh and never calls `gh`: `<workspaceRoot>/prs.json` for
    /// the open list, `pull-requests/merged.json` and `closed.json`, `pull-requests/<owner>-<repo>-<n>.json` for one
    /// pull request in full. `-prFixture loading|empty|signedOut|missing|error` shows that state instead.
    enum Source {
        case github, files(URL), state(String)

        static var current: Source {
            // `-ghStatus missing|signedOut` fakes the GitHub CLI everywhere, this tool window included.
            if let faked = UserDefaults.standard.string(forKey: "ghStatus"), Requirements.faked(faked) != nil { return .state(faked) }
            guard let value = UserDefaults.standard.string(forKey: "prFixture"), !["no", "false", "0"].contains(value.lowercased()) else { return .github }
            guard ["yes", "true", "1"].contains(value.lowercased()) else { return .state(value) }
            return .files(URL(fileURLWithPath: UserDefaults.standard.string(forKey: "workspaceRoot") ?? ""))
        }

        /// True for anything but GitHub itself: nothing is ever published from fixture data.
        static var isFake: Bool {
            if case .github = current { return false }
            return true
        }
    }

    private static func read(_ state: PullRequest.State) async -> Result<PRPage, GitHubProblem>? {
        switch Source.current {
        case .state(let name):
            switch name {
            case "loading": return nil
            case "empty": return .success(PRPage(viewer: "tess", requests: [], truncated: false, warnings: [], now: nil))
            case "signedOut": return .failure(.signedOut)
            case "missing": return .failure(.missing)
            default: return .failure(.failed("error connecting to api.github.com"))
            }
        case .files(let root):
            let name = state == .open ? "prs.json" : "pull-requests/\(state.title.lowercased()).json"
            let url = root.appendingPathComponent(name)
            guard let data = try? Data(contentsOf: url) else { return .failure(.failed("No fixture file at \(url.path).")) }
            return PRPage.decode(data).mapError { _ in .failed("The fixture file is not a GitHub answer.") }
        case .github:
            let result = await Shell.run("gh", PRQuery.arguments(state: state), timeout: 30)
            // gh exits non-zero when GitHub reports an error, but still prints whatever data came with it.
            switch PRPage.decode(Data(result.output.utf8)) {
            case .success(let page): return .success(page)
            case .failure(.noData(let message)) where result.ok: return .failure(.failed(message))
            case .failure(.noData(let message)): return .failure(GitHubProblem.classify(status: result.status, error: result.error.isEmpty ? message : result.error))
            case .failure(.unreadable): return .failure(GitHubProblem.classify(status: result.status, error: result.error))
            }
        }
    }

    /// Why one pull request could not be read, in words.
    private struct Unread: Error {
        let text: String
        init(_ text: String) { self.text = text }
    }

    private static func readDetails(_ request: PullRequest) async -> Result<PRDetails, Unread> {
        switch Source.current {
        case .state:
            var summary = PRDetails(summary: request)
            summary.complete = true
            return .success(summary)
        case .files(let root):
            let name = request.repo.replacingOccurrences(of: "/", with: "-") + "-\(request.number).json"
            guard let data = try? Data(contentsOf: root.appendingPathComponent("pull-requests/" + name)) else {
                // A fixture pull request without a file of its own: the list's facts are all there is.
                var summary = PRDetails(summary: request)
                summary.complete = true
                return .success(summary)
            }
            return PRDetails.decode(data, repo: request.repo).map { .success($0) } ?? .failure(Unread("The fixture file is not a gh answer."))
        case .github:
            let result = await Shell.run("gh", PRDetailsQuery.arguments(number: request.number, repo: request.repo), timeout: 30)
            if let found = PRDetails.decode(Data(result.output.utf8), repo: request.repo) { return .success(found) }
            let problem = GitHubProblem.classify(status: result.status, error: result.error)
            switch problem {
            case .missing: return .failure(Unread("The GitHub CLI is not installed."))
            case .signedOut: return .failure(Unread("Sign in to GitHub with gh auth login."))
            case .failed(let line): return .failure(Unread("The GitHub CLI said: \(line)"))
            }
        }
    }
}
