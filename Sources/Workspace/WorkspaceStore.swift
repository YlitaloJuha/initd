import Foundation
import Combine

struct Repo: Identifiable, Hashable {
    let url: URL
    var branch: String?
    /// A worktree is named for its repo, not for its folder.
    var nameOverride: String?

    var id: String { url.path }
    var name: String { nameOverride ?? url.lastPathComponent }
}

/// Every repo under one workspace folder. Scanning reads `.git/HEAD` directly, so it never spawns a process.
final class WorkspaceStore: ObservableObject {
    @Published private(set) var root: URL?
    @Published private(set) var repos: [Repo] = []
    @Published var selectedID: Repo.ID? {
        didSet { if selected != nil { lastRepoID = selectedID } }
    }
    /// The left tool window opens on the sessions, as JetBrains Air does: the conversation is the centre.
    @Published var mode: SidebarMode = .repos
    /// A session to show the next time the selected repo is shown (a session row in another repo was clicked).
    var pendingSessionID: String?
    /// The worktree of the session in front, when it has one of its own (`MainWindowController.followWorkingCopy`).
    @Published var sessionWorkingCopy: Repo?
    /// Where files are read and git runs for what is in front: the session's own worktree, else the repo's folder.
    /// The session list, the repo picker and Health stay with the repo (`activeRepo`).
    var activeWorkingCopy: Repo? { sessionWorkingCopy ?? activeRepo }
    /// Path of the home repo; an empty string means "none", nil means "pick the repo called home".
    @Published private(set) var homeID: Repo.ID? = UserDefaults.standard.string(forKey: "homeRepo")

    /// True once the chosen folder has been scanned, so "no repos" is never said while still looking.
    @Published private(set) var scanned = false

    var state: WorkspaceState { WorkspaceState.of(root: root, scanned: scanned, repoCount: repos.count) }

    /// `-noHome YES`: behave as if there were no home repo (for screenshots of the set-up).
    private static let noHome = UserDefaults.standard.bool(forKey: "noHome")

    var home: Repo? {
        if homeID == "" || Self.noHome { return nil }
        return repos.first { $0.id == homeID } ?? repos.first { $0.name == "home" }
    }

    /// Home ▸ Use an existing repo…
    func useAsHome(_ repo: Repo) {
        homeID = repo.id
        UserDefaults.standard.set(homeID, forKey: "homeRepo")
    }

    /// After Home ▸ Create home repo: list the new repo and make it home.
    func adoptHome(at url: URL) {
        homeID = url.standardizedFileURL.path
        UserDefaults.standard.set(homeID, forKey: "homeRepo")
        refresh()
    }

    func toggleHome(_ repo: Repo) {
        homeID = home?.id == repo.id ? "" : repo.id
        UserDefaults.standard.set(homeID, forKey: "homeRepo")
    }
    /// The repo picked last, kept between launches, so the picker and the session list have a repo before one is
    /// picked again.
    private(set) var lastRepoID: Repo.ID? = UserDefaults.standard.string(forKey: "lastRepo") {
        didSet { UserDefaults.standard.set(lastRepoID, forKey: "lastRepo") }
    }

    /// The left tool window's content: Sessions, Project (files) or Commit (changes).
    enum SidebarMode: Hashable { case repos, files, changes }

    /// A sidebar row that is not a repo: the pull request desk.
    static let pullRequestsID = "initd.pull-requests"
    /// The home screen: what changed while you were away.
    static let catchUpID = "initd.catch-up"
    var showingCatchUp: Bool { selectedID == Self.catchUpID }
    /// Overview screens that are not repos.
    static let homeScreenID = "initd.home"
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
    /// `-noWorkspace YES` ignores the stored folder, to show first launch without touching saved settings.
    func restore() {
        guard !UserDefaults.standard.bool(forKey: "noWorkspace"),
              let path = UserDefaults.standard.string(forKey: Self.rootKey) else { return }
        setRoot(URL(fileURLWithPath: path), remember: false)
    }

    func setRoot(_ url: URL, remember: Bool = true) {
        if url != root { scanned = false }
        root = url
        if remember { UserDefaults.standard.set(url.path, forKey: Self.rootKey) }
        Task.detached(priority: .userInitiated) {
            let found = RepoScan.scan(url).map { Repo(url: $0.url, branch: $0.branch) }
            await MainActor.run {
                guard self.root == url else { return } // another folder was chosen meanwhile
                self.repos = found
                self.scanned = true
                // `-repo <name>` picks a repo on launch.
                let wanted = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)["repo"] as? String
                if self.selectedID == nil {
                    // Open on the catch-up, unless a repo was asked for.
                    self.selectedID = wanted.flatMap { name in found.first { $0.name == name }?.id } ?? Self.catchUpID
                }
            }
        }
    }
}
