import Foundation
import Combine

struct Repo: Identifiable, Hashable {
    let url: URL
    var branch: String?

    var id: String { url.path }
    var name: String { url.lastPathComponent }
}

/// Every repo under one workspace folder. Scanning reads `.git/HEAD` directly, so it never spawns a process.
final class WorkspaceStore: ObservableObject {
    @Published private(set) var root: URL?
    @Published private(set) var repos: [Repo] = []
    @Published var selectedID: Repo.ID? {
        didSet { if selected != nil { lastRepoID = selectedID } }
    }
    @Published var mode: SidebarMode = .repos
    /// Path of the home repo; an empty string means "none", nil means "pick the repo called home".
    @Published private(set) var homeID: Repo.ID? = UserDefaults.standard.string(forKey: "homeRepo")

    var home: Repo? {
        if homeID == "" { return nil }
        return repos.first { $0.id == homeID } ?? repos.first { $0.name == "home" }
    }

    func toggleHome(_ repo: Repo) {
        homeID = home?.id == repo.id ? "" : repo.id
        UserDefaults.standard.set(homeID, forKey: "homeRepo")
    }
    private(set) var lastRepoID: Repo.ID?

    enum SidebarMode: Hashable { case repos, files }

    /// A sidebar row that is not a repo: the pull request desk.
    static let pullRequestsID = "initd.pull-requests"
    /// The home screen: what changed while you were away.
    static let catchUpID = "initd.catch-up"
    var showingCatchUp: Bool { selectedID == Self.catchUpID }
    /// Overview screens that are not repos.
    static let homeScreenID = "initd.home"
    static let teamID = "initd.team"
    private static let rootKey = "workspaceRoot"

    var selected: Repo? { repos.first { $0.id == selectedID } }
    var showingPullRequests: Bool { selectedID == Self.pullRequestsID }
    /// The repo the Files list and ⌘K act on, even while the pull request desk is showing.
    var activeRepo: Repo? { selected ?? repos.first { $0.id == lastRepoID } }

    /// Re-reads branches after a switch.
    func refresh() {
        if let root { setRoot(root, remember: false) }
    }

    /// Uses the last workspace, or `-workspaceRoot <path>` when given on the command line.
    func restore() {
        guard let path = UserDefaults.standard.string(forKey: Self.rootKey) else { return }
        setRoot(URL(fileURLWithPath: path), remember: false)
    }

    func setRoot(_ url: URL, remember: Bool = true) {
        root = url
        if remember { UserDefaults.standard.set(url.path, forKey: Self.rootKey) }
        Task.detached(priority: .userInitiated) {
            let found = Self.scan(url)
            await MainActor.run {
                self.repos = found
                // `-repo <name>` picks a repo on launch.
                let wanted = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)["repo"] as? String
                if self.selectedID == nil {
                    // Open on the catch-up, unless a repo was asked for.
                    self.selectedID = wanted.flatMap { name in found.first { $0.name == name }?.id } ?? Self.catchUpID
                }
            }
        }
    }

    private static func scan(_ root: URL) -> [Repo] {
        let fm = FileManager.default
        var candidates = (try? fm.contentsOfDirectory(at: root, includingPropertiesForKeys: [.isDirectoryKey], options: [.skipsHiddenFiles])) ?? []
        candidates.append(root)
        return candidates
            .filter { fm.fileExists(atPath: $0.appendingPathComponent(".git").path) }
            .map { Repo(url: $0, branch: branch(of: $0)) }
            .sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
    }

    private static func branch(of repo: URL) -> String? {
        let head = repo.appendingPathComponent(".git/HEAD")
        guard let text = try? String(contentsOf: head, encoding: .utf8) else { return nil }
        let line = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let prefix = "ref: refs/heads/"
        return line.hasPrefix(prefix) ? String(line.dropFirst(prefix.count)) : String(line.prefix(7))
    }
}
