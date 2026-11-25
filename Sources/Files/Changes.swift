import SwiftUI

extension Notification.Name {
    /// Posted with a repo-relative path as the object: show what changed in that file.
    static let openDiff = Notification.Name("initd.openDiff")
    /// Posted with a prompt as the object: send it to Claude in the active repo.
    static let askClaude = Notification.Name("initd.askClaude")
}

/// One file that differs from the last commit.
struct Change: Identifiable, Hashable {
    let path: String // relative to the repo
    let status: String // M modified, A added, D deleted, R renamed, U untracked

    var id: String { path }
    var name: String { (path as NSString).lastPathComponent }
    var folder: String { (path as NSString).deletingLastPathComponent }

    var color: Color {
        switch status {
        case "U", "A": return Self.added
        case "D": return Color(nsColor: Theme.removed)
        default: return Self.modified
        }
    }

    static let added = Color(nsColor: Theme.added)
    static let modified = Color(nsColor: Theme.modified)
}

/// What the file list needs to know beyond the tree itself: uncommitted changes and which file is open.
final class FilesModel: ObservableObject {
    @Published private(set) var changes: [Change] = []
    @Published var openPath: String?
    /// Commits on this branch that are not on the remote yet.
    @Published private(set) var unpushed = 0
    /// False when the branch has never been pushed.
    @Published private(set) var hasUpstream = true
    private(set) var repo: Repo?
    private var byPath: [String: Change] = [:]
    private var changedFolders = Set<String>()

    func status(of path: String) -> Change? { byPath[path] }
    func folderHasChanges(_ path: String) -> Bool { changedFolders.contains(path) }

    @MainActor
    func refresh(_ repo: Repo?) async {
        guard let repo else {
            self.repo = nil
            changes = []
            byPath = [:]
            changedFolders = []
            unpushed = 0
            return
        }
        if repo.id != self.repo?.id { openPath = nil }
        self.repo = repo
        let result = await Shell.run("git", ["status", "--porcelain", "--untracked-files=all"], in: repo.url)
        guard repo.id == self.repo?.id else { return }
        let found: [Change] = result.output.split(separator: "\n").compactMap { line in
            guard line.count > 3 else { return nil }
            let index = line[line.startIndex], tree = line[line.index(after: line.startIndex)]
            var path = String(line.dropFirst(3))
            if let arrow = path.range(of: " -> ") { path = String(path[arrow.upperBound...]) } // renames: keep the new name
            path = path.trimmingCharacters(in: CharacterSet(charactersIn: "\""))
            let status = index == "?" ? "U" : String(index != " " ? index : tree)
            return Change(path: path, status: status)
        }
        byPath = Dictionary(found.map { ($0.path, $0) }, uniquingKeysWith: { first, _ in first })
        var folders = Set<String>()
        for change in found {
            var folder = change.folder
            while !folder.isEmpty {
                folders.insert(folder)
                folder = (folder as NSString).deletingLastPathComponent
            }
        }
        changedFolders = folders
        changes = Array(found.prefix(200))

        let ahead = await Shell.run("git", ["rev-list", "--count", "@{upstream}..HEAD"], in: repo.url)
        if ahead.ok {
            hasUpstream = true
            unpushed = Int(ahead.output.trimmingCharacters(in: .whitespacesAndNewlines)) ?? 0
        } else {
            // Never pushed: count what the branch has beyond the base branch.
            let base = await BranchController.baseBranch(of: repo)
            let beyond = await Shell.run("git", ["rev-list", "--count", "\(base)..HEAD"], in: repo.url)
            guard repo.id == self.repo?.id else { return }
            hasUpstream = false
            unpushed = Int(beyond.output.trimmingCharacters(in: .whitespacesAndNewlines)) ?? 0
        }
    }

    // MARK: Actions (plain git commands)

    /// Throws away the uncommitted changes to one file. Untracked files are deleted.
    @MainActor
    func discard(_ change: Change) async {
        guard let repo else { return }
        if change.status == "U" {
            try? FileManager.default.trashItem(at: repo.url.appendingPathComponent(change.path), resultingItemURL: nil) // to the Trash, so it can be recovered
        } else {
            _ = await Shell.run("git", ["restore", "--staged", "--worktree", "--source=HEAD", "--", change.path], in: repo.url)
        }
        await refresh(repo)
    }
}

/// What sits above the file tree: uncommitted changes, then commits waiting to be pushed.
struct ChangesList: View {
    @ObservedObject var files: FilesModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ChangedFiles(files: files)
            UnpushedRow(files: files)
        }
    }
}

/// Pushing and pull requests are the user's call: they happen from these two buttons, never on Claude's own initiative.
/// Push runs git directly; Open PR asks Claude, who writes the title and description.
private struct UnpushedRow: View {
    @ObservedObject var files: FilesModel

    var body: some View {
        if files.unpushed > 0 {
            VStack(spacing: 0) {
                HStack(spacing: 10) {
                    Text("↑ \(files.unpushed) unpushed")
                        .help(files.hasUpstream ? "Commits on this branch that are not on the remote yet" : "This branch has never been pushed")
                        .font(.system(size: 11.5))
                        .foregroundStyle(Color.themeMuted)
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    if let controller = MainWindowController.owning(files) {
                        PushButton(repo: files.repo, activity: controller.activity, state: .shared) { controller.pushBranch(nil) }
                    }
                    action("Open PR", GitPolicy.pullRequest, help: "Claude pushes and opens a pull request")
                }
                .padding(.horizontal, 14)
                .frame(height: 28)
                Rectangle().fill(Color.themeBorder).frame(height: 1)
            }
        }
    }

    private func action(_ title: String, _ prompt: String, help: String) -> some View {
        Button(title) { NotificationCenter.default.post(name: .askClaude, object: prompt, userInfo: ["remote": true]) }
            .buttonStyle(.plain)
            .font(.system(size: 11, weight: .medium))
            .foregroundStyle(Color.themeAccent)
            .fixedSize()
            .help(help)
    }
}

/// Runs `git push` at once. It waits while Claude works in the repo and while a push is running.
private struct PushButton: View {
    let repo: Repo?
    @ObservedObject var activity: ActivityModel
    @ObservedObject var state: PushState
    let push: () -> Void

    private var working: Bool { repo.map { activity.repos[$0.id] != nil } ?? true }
    private var pushing: Bool { repo.map { state.pushing.contains($0.id) } ?? false }

    var body: some View {
        Button(pushing ? "Pushing…" : "Push", action: push)
            .buttonStyle(.plain)
            .font(.system(size: 11, weight: .medium))
            .foregroundStyle(working || pushing ? Color.themeFaint : Color.themeAccent)
            .disabled(working || pushing)
            .fixedSize()
            .help(working ? "Claude is working in this repo" : "Push this branch now, with git")
            .accessibilityLabel("Push")
    }
}

private struct ChangedFiles: View {
    @ObservedObject var files: FilesModel
    @State private var toDiscard: Change?

    var body: some View {
        if !files.changes.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 0) {
                    SidebarHeader("Changes  \(files.changes.count)")
                    // Committing is Claude's job: one click hands it over, no form to fill in.
                    Button("Commit") { NotificationCenter.default.post(name: .askClaude, object: GitPolicy.commit) }
                        .buttonStyle(.plain)
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(Color.themeAccent)
                        .padding(.trailing, 12)
                        .help("Claude reviews the diff, writes the messages and commits. Nothing is pushed.")
                }
                ScrollView {
                    VStack(spacing: 0) {
                        ForEach(files.changes) { change in
                            SidebarRow(selected: files.openPath == "diff:" + change.path) {
                                NotificationCenter.default.post(name: .openDiff, object: change.path)
                            } content: {
                                Text(change.name).lineLimit(1).foregroundStyle(change.color)
                                Text(change.folder)
                                    .font(.system(size: 11))
                                    .foregroundStyle(Color.themeFaint)
                                    .lineLimit(1)
                                    .truncationMode(.head)
                                Spacer(minLength: 4)
                                Text(change.status)
                                    .font(.system(size: 11, weight: .medium, design: .monospaced))
                                    .foregroundStyle(change.color)
                            }
                            .contextMenu {
                                Button("Show Changes") { NotificationCenter.default.post(name: .openDiff, object: change.path) }
                                if let repo = files.repo, change.status != "D" {
                                    Button("Open File") { NotificationCenter.default.post(name: .openFile, object: repo.url.appendingPathComponent(change.path)) }
                                }
                                Divider()
                                Button(change.status == "U" ? "Move to Trash…" : "Discard Changes…", role: .destructive) { toDiscard = change }
                            }
                        }
                    }
                }
                .frame(maxHeight: min(CGFloat(files.changes.count) * 24, 168))
                Rectangle().fill(Color.themeBorder).frame(height: 1).padding(.top, 6)
            }
            .confirmationDialog(
                toDiscard.map { $0.status == "U" ? "Move \($0.name) to the Trash?" : "Discard changes to \($0.name)?" } ?? "",
                isPresented: Binding(get: { toDiscard != nil }, set: { if !$0 { toDiscard = nil } })
            ) {
                Button(toDiscard?.status == "U" ? "Move to Trash" : "Discard Changes", role: .destructive) {
                    if let change = toDiscard { Task { await files.discard(change) } }
                }
            } message: {
                Text(toDiscard?.status == "U" ? "The file is new, so git has no copy of it." : "This puts the file back to the last commit. It cannot be undone.")
            }
        }
    }
}
