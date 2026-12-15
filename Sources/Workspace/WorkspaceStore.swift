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
    /// The Git target only. Changing it never changes the folder or conversation.
    @Published var selectedID: Repo.ID?
    private var scanTask: Task<Void, Never>?
    private var probes = Set<String>()
    private var generation = 0

    /// A plain folder can host editor state and Claude sessions using their existing
    /// path-based storage. Only entries in repos can be selected as Git targets.
    var folder: Repo? {
        guard let root else { return nil }
        return repos.first { $0.url.path == root.path } ?? Repo(url: root, branch: nil)
    }

    var editorFolder: Repo? { sessionWorkingCopy ?? folder }

    /// Keep older per-repository conversations accessible alongside the folder's.
    var sessionLocations: [Repo] {
        guard let folder else { return [] }
        return [folder] + repos.filter { $0.id != folder.id }
    }

    func owner(of path: String) -> Repo? {
        if let copy = sessionWorkingCopy, ReaderPaths.contains(copy.id, path) { return copy }
        guard let id = ReaderPaths.owner(of: path, among: repos.map(\.id)) else { return nil }
        return repos.first { $0.id == id }
    }

    /// The file tree opens on the session folder.
    @Published var mode: SidebarMode = .files
    /// The worktree of the session in front, when it has one of its own (`MainWindowController.followWorkingCopy`).
    @Published var sessionWorkingCopy: Repo?
    /// Where files are read and git runs for what is in front: the session's own worktree, else the repo's folder.
    /// The session tabs, the repo widget and the Problems checks stay with the repo (`activeRepo`).
    var activeWorkingCopy: Repo? { sessionWorkingCopy ?? activeRepo }

    /// True once the chosen folder has been scanned, so "no repos" is never said while still looking.
    @Published private(set) var scanned = false

    var state: WorkspaceState { WorkspaceState.of(root: root, scanned: scanned, repoCount: repos.count) }

    /// The left tool window's content.
    enum SidebarMode: Hashable {
        case sessions, files, changes, branches, pullRequests
        case findInFiles
    }

    private static let rootKey = "workspaceRoot"

    var selected: Repo? { repos.first { $0.id == selectedID } }
    var activeRepo: Repo? { selected }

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
        let url = url.standardizedFileURL
        let changed = root?.path != url.path
        scanTask?.cancel()
        generation += 1
        let current = generation
        probes.removeAll()
        if changed {
            scanned = false
            selectedID = nil
            sessionWorkingCopy = nil
            repos = []
            root = url
            mode = .files
        }
        if remember { UserDefaults.standard.set(url.path, forKey: Self.rootKey) }
        let previous = repos.map(\.url)
        scanTask = Task.detached(priority: .userInitiated) { [weak self] in
            var found = RepoScan.scan(url)
            guard !Task.isCancelled else { return }
            // Refresh repositories discovered outside the initial budget, too.
            let known = Set(found.map { $0.url.path })
            for repo in previous where !known.contains(repo.path) && RepoScan.isRepo(repo) {
                found.append(.init(url: repo, branch: RepoScan.branch(of: repo)))
            }
            let result = found
            await MainActor.run { [weak self] in
                guard let self, self.generation == current else { return }
                self.merge(result, replacing: Set(previous.map(\.path)))
                self.scanned = true
                if changed, self.selectedID == nil {
                    let wanted = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)["repo"] as? String
                    self.selectedID = self.repos.first { $0.name == wanted }?.id ?? self.repos.first { $0.id == url.path }?.id
                }
            }
        }
    }

    /// Discovery continues on demand, even in a tree larger than the scan budget.
    func discover(_ directory: URL) {
        guard let root, ReaderPaths.contains(root.path, directory.path),
              probes.insert(directory.path).inserted else { return }
        let current = generation
        Task.detached(priority: .utility) { [weak self] in
            let found = RepoScan.along(directory, under: root)
            await MainActor.run { [weak self] in
                guard let self, self.generation == current else { return }
                self.merge(found)
            }
        }
    }

    /// FSEvents reports changed directories. Read their markers without
    /// traversing the entire folder again when a branch changes or Git is initialised.
    func recheck(_ paths: Set<String>) {
        guard let root, !paths.isEmpty else { return }
        let current = generation
        let paths = paths.filter { ReaderPaths.contains(root.path, $0) }
        Task.detached(priority: .utility) { [weak self] in
            let found = paths.compactMap { path -> RepoScan.Found? in
                let url = URL(fileURLWithPath: path, isDirectory: true)
                guard RepoScan.isRepo(url), ReaderPaths.contains(root.resolvingSymlinksInPath().path, url.resolvingSymlinksInPath().path),
                      (try? url.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink) == false else { return nil }
                return RepoScan.Found(url: url, branch: RepoScan.branch(of: url))
            }
            await MainActor.run { [weak self] in
                guard let self, self.generation == current else { return }
                self.merge(found, replacing: Set(paths))
            }
        }
    }

    @MainActor private func merge(_ found: [RepoScan.Found], replacing old: Set<String> = []) {
        var byPath = Dictionary(uniqueKeysWithValues: repos.filter { !old.contains($0.id) }.map { ($0.id, $0) })
        for item in found {
            byPath[item.url.path] = Repo(url: item.url, branch: item.branch)
        }
        let next = byPath.values.sorted { $0.id.localizedStandardCompare($1.id) == .orderedAscending }
        if next != repos || !scanned { repos = next }
        if let selectedID, byPath[selectedID] == nil { self.selectedID = nil }
    }
}
