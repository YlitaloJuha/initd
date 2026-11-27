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
        case "D": return Color.themeRemoved
        default: return Self.modified
        }
    }

    /// The status in words, for VoiceOver and tooltips.
    var statusName: String {
        switch status {
        case "U": return "new"
        case "A": return "added"
        case "D": return "deleted"
        case "R": return "renamed"
        default: return "modified"
        }
    }

    static let added = Color.themeAdded
    static let modified = Color.themeModified
}

/// What the file list needs to know beyond the tree itself: uncommitted changes and which file is open.
final class FilesModel: ObservableObject {
    @Published private(set) var changes: [Change] = []
    @Published var openPath: String?
    /// Commits on this branch that are not on the remote yet.
    @Published private(set) var unpushed = 0
    /// False when the branch has never been pushed.
    @Published private(set) var hasUpstream = true
    /// What this branch did, in its commits' own words: its commits beyond the base branch, or, on the base branch
    /// itself, the last few (`commitsAreRecent`).
    @Published private(set) var commits: [BranchCommit] = []
    @Published private(set) var commitsAreRecent = false
    /// How many commits the list shows at most.
    static let commitLimit = 20
    static let recentLimit = 5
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
        await loadCommits(repo)
    }

    /// The branch's own commits beyond the base branch; on the base branch, the last few.
    @MainActor
    private func loadCommits(_ repo: Repo) async {
        let base = await BranchController.baseBranch(of: repo)
        let onBase = repo.branch.map { base == $0 || base.hasSuffix("/" + $0) } ?? false
        let range = onBase ? ["-\(Self.recentLimit)"] : ["-\(Self.commitLimit)", "\(base)..HEAD"]
        let log = await Shell.run("git", ["log", BranchCommits.format] + range, in: repo.url)
        guard repo.id == self.repo?.id else { return }
        commits = log.ok ? BranchCommits.parse(log.output) : []
        commitsAreRecent = onBase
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

/// What sits above the file tree: what this branch did, in its commits' words, then the uncommitted work as one
/// line (its files fold out), then commits waiting to be pushed.
struct ChangesList: View {
    @ObservedObject var files: FilesModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            BranchCommitList(files: files)
            ChangedFiles(files: files)
            UnpushedRow(files: files)
        }
    }
}

/// The branch's commits as summaries: the subject, then the message's plain words underneath. Files are left to
/// the diff, which is what the commit-summaries rule asks of the messages.
private struct BranchCommitList: View {
    @ObservedObject var files: FilesModel
    @AppStorage("showBranchCommits") private var expanded = true
    @State private var showAll = false
    /// Commits shown before "Show all", so the tree stays in view.
    private static let shown = 6

    var body: some View {
        if !files.commits.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                SectionHeader(files.commitsAreRecent ? "Recent commits" : "On this branch", count: files.commits.count, isExpanded: $expanded)
                if expanded {
                    ForEach(showAll ? files.commits : Array(files.commits.prefix(Self.shown))) { commit in
                        VStack(alignment: .leading, spacing: Space.xxs) {
                            Text(commit.subject).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(2)
                            if !commit.body.isEmpty {
                                Text(commit.body).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(3)
                            }
                        }
                        .padding(.horizontal, Metric.sidebarInset)
                        .padding(.vertical, Space.xs)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .tip(commit.hash)
                        .accessibilityElement(children: .combine)
                    }
                    if files.commits.count > Self.shown {
                        Button(showAll ? "Show fewer" : "Show all \(files.commits.count)") { showAll.toggle() }
                            .buttonStyle(.flat(.ghost, .compact))
                            .padding(.leading, Metric.sidebarInset - Metric.buttonPadCompact)
                    }
                }
                Hairline().padding(.top, Space.xs)
            }
        }
    }
}

/// Pushing and pull requests are the user's call: they happen from these two buttons, never on Claude's own initiative.
/// Push runs git directly, in code; Open PR asks Claude, who writes the title and description (hence its Claude mark).
private struct UnpushedRow: View {
    @ObservedObject var files: FilesModel

    var body: some View {
        if files.unpushed > 0 {
            VStack(spacing: 0) {
                HStack(spacing: Metric.iconGap) {
                    // The arrow sits in the icon column, so the count lines up with the file names above.
                    Image(systemName: "arrow.up")
                        .font(.system(size: IconSize.small, weight: .semibold))
                        .foregroundStyle(Color.themeMuted)
                        .frame(width: IconSize.box)
                        .accessibilityHidden(true)
                    // In a narrow sidebar the words give way to the bare count; the buttons never do.
                    ViewThatFits(in: .horizontal) {
                        count("\(files.unpushed) to push")
                        count("\(files.unpushed)")
                    }
                    .tip(files.hasUpstream ? "Commits on this branch that are not on the remote yet" : "This branch has never been pushed")
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(files.unpushed == 1 ? "1 commit to push" : "\(files.unpushed) commits to push")
                    Spacer(minLength: Space.xs)
                    HStack(spacing: Space.xxs) {
                        if let controller = MainWindowController.owning(files) {
                            PushButton(repo: files.repo, activity: controller.activity, state: .shared) { controller.pushBranch(nil) }
                        }
                        Button {
                            NotificationCenter.default.post(name: .askClaude, object: GitPolicy.pullRequest, userInfo: ["remote": true])
                        } label: {
                            HStack(spacing: Space.xs) {
                                ClaudeMark()
                                Text("Open PR")
                            }
                        }
                        .buttonStyle(.flat(.ghost, .compact))
                        .fixedSize()
                        .tip("Claude pushes and opens a pull request", action: #selector(MainWindowController.openPullRequest(_:)))
                        .accessibilityLabel("Open PR")
                    }
                }
                .padding(.leading, Metric.sidebarInset)
                // A ghost button's title sits its padding in from its edge: this puts the last title on the letter column.
                .padding(.trailing, Metric.sidebarInset - Metric.buttonPadCompact)
                .frame(height: Metric.row)
                Hairline()
            }
        }
    }

    private func count(_ text: String) -> some View {
        Text(text).monospacedDigit().textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(1).fixedSize()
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
            .buttonStyle(.flat(.ghost, .compact))
            .disabled(working || pushing)
            .fixedSize()
            .tip(working ? "Claude is working in this repo" : "Push this branch now, with git", action: #selector(MainWindowController.pushBranch(_:)))
            .accessibilityLabel("Push")
    }
}

private struct ChangedFiles: View {
    @ObservedObject var files: FilesModel
    @State private var toDiscard: Change?
    /// The file list folds out on request; folded, uncommitted work is one line with its count.
    @AppStorage("showUncommittedFiles") private var showFiles = false
    /// Rows shown before the list scrolls, so a large change set never pushes the tree out of the sidebar.
    private static let visibleRows: CGFloat = 8

    var body: some View {
        if !files.changes.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 0) {
                    // Uncommitted work is one line until you want its files; the commits above say what was done.
                    SectionHeader("Changes", count: files.changes.count, isExpanded: $showFiles)
                        .padding(.trailing, -Metric.sidebarInset) // the Commit button brings its own inset
                    // Committing is Claude's job: one click hands it over, no form to fill in.
                    Button { NotificationCenter.default.post(name: .askClaude, object: GitPolicy.commit) } label: {
                        HStack(spacing: Space.xs) {
                            ClaudeMark()
                            Text("Commit")
                        }
                    }
                    .buttonStyle(.flat(.ghost, .compact))
                    .fixedSize()
                    .tip("Claude reviews the diff, writes the messages and commits. Nothing is pushed.", action: #selector(MainWindowController.commitChanges(_:)))
                    .accessibilityLabel("Commit")
                    .padding(.trailing, Metric.sidebarInset - Metric.buttonPadCompact)
                }
                .frame(height: Metric.sectionHeader)
                if showFiles {
                    ScrollView {
                        VStack(spacing: 0) {
                            ForEach(files.changes) { change in
                                ChangeRow(change: change, repo: files.repo, selected: files.openPath == "diff:" + change.path) { toDiscard = change }
                            }
                        }
                    }
                    .frame(maxHeight: min(CGFloat(files.changes.count), Self.visibleRows) * Metric.rowDense)
                }
                Hairline().padding(.top, Space.xs)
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

/// One changed file, with the same anatomy as a tree row: the file's icon, its name in the status colour, its folder,
/// and the git letter in the trailing column, 12 pt from the edge like the tree's letters. A click shows the diff.
private struct ChangeRow: View {
    let change: Change
    let repo: Repo?
    let selected: Bool
    var discard: () -> Void

    var body: some View {
        Button { NotificationCenter.default.post(name: .openDiff, object: change.path) } label: {
            HStack(spacing: Metric.iconGap) {
                FileIconView(kind: FileKind.of(path: change.path, isDirectory: false))
                Text(change.name)
                    .textStyle(TextStyle.body)
                    .foregroundStyle(change.color)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .layoutPriority(1)
                if !change.folder.isEmpty {
                    // Secondary text steps up a tier on the selected row.
                    Text(change.folder)
                        .textStyle(TextStyle.caption)
                        .foregroundStyle(selected ? Color.themeText : Color.themeMuted)
                        .lineLimit(1)
                        .truncationMode(.head)
                }
                Spacer(minLength: Space.xs)
                Text(change.status)
                    .textStyle(TextStyle.monoStrong)
                    .foregroundStyle(change.color)
                    .tip(change.statusName.capitalized)
            }
            .padding(.horizontal, Metric.sidebarInset)
            .frame(height: Metric.rowDense)
            .flatRow(selected: selected)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(change.folder.isEmpty ? "\(change.name), \(change.statusName)" : "\(change.name), \(change.statusName), in \(change.folder)")
        .accessibilityHint("Shows what changed")
        .contextMenu {
            Section {
                Button("Show Changes") { NotificationCenter.default.post(name: .openDiff, object: change.path) }
                if let url, change.status != "D" {
                    Button("Open File") { NotificationCenter.default.post(name: .openFile, object: url) }
                    Button("Reveal in Finder") { NSWorkspace.shared.activateFileViewerSelecting([url]) }
                }
            }
            Section {
                if let url { Button("Copy Path") { copy(url.path) } }
                Button("Copy Relative Path") { copy(change.path) }
            }
            Section {
                Button(change.status == "U" ? "Move to Trash…" : "Discard Changes…", role: .destructive, action: discard)
            }
        }
    }

    private var url: URL? { repo?.url.appendingPathComponent(change.path) }

    private func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
}
