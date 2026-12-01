import SwiftUI

extension Notification.Name {
    /// Posted with a repo-relative path as the object: show what changed in that file.
    static let openDiff = Notification.Name("initd.openDiff")
    /// Posted with a prompt as the object: send it to Claude in the active repo.
    static let askClaude = Notification.Name("initd.askClaude")
    /// Posted with a repo-relative path as the object: open that conflicted file in the merge view.
    static let resolveConflicts = Notification.Name("initd.resolveConflicts")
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
        case "D", "!": return Color.themeRemoved
        default: return Self.modified
        }
    }

    /// The status in words, for VoiceOver and tooltips.
    var statusName: String {
        switch status {
        case "!": return "conflicted"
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

    // The Commit tool window (`CommitPlan`): which files are ticked, the message being written, Amend.
    @Published var ticked: Set<String> = []
    /// Every path seen changed in this repo, so a refresh can tell a new file (default tick) from one the user unticked.
    private var known: Set<String> = []
    @Published var message = "" { didSet { if let id = repo?.id { drafts[id] = message } } }
    /// Each repo's unfinished message, kept while you look at another repo.
    private var drafts: [Repo.ID: String] = [:]
    @Published var amend = false
    @Published private(set) var committing = false
    /// What the last commit did ("Committed 3 files"), or why it failed.
    @Published private(set) var commitNote: (text: String, failed: Bool)?
    /// Files git could not merge (the Merge conflicts section), and what git is in the middle of. Conflicted files
    /// are kept out of `changes`, so a commit never takes their conflict markers; the tree marks them with `!`.
    @Published private(set) var conflicts: [ConflictedFile] = []
    @Published private(set) var operation: MergeOperation?
    /// What the last resolve did ("All conflicts resolved. Commit to finish the merge."), or why it failed.
    @Published var conflictNote: (text: String, failed: Bool)?
    /// The repo's git folder, for what git is in the middle of; asked once per repo.
    private var gitFolder: (repo: Repo.ID, url: URL)?
    /// The operation whose message was put in the commit box, so it is not put back after the user cleared it.
    private var messageFrom: MergeOperation?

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
            conflicts = []
            operation = nil
            return
        }
        if repo.id != self.repo?.id {
            openPath = nil
            ticked = []
            known = []
            amend = false
            commitNote = nil
            conflictNote = nil
            messageFrom = nil
            self.repo = repo
            message = drafts[repo.id] ?? ""
        }
        self.repo = repo
        let result = await Shell.run("git", ["status", "--porcelain", "--untracked-files=all"], in: repo.url)
        guard repo.id == self.repo?.id else { return }
        var unmerged: [ConflictedFile] = []
        let found: [Change] = result.output.split(separator: "\n").compactMap { line in
            guard line.count > 3 else { return nil }
            let index = line[line.startIndex], tree = line[line.index(after: line.startIndex)]
            var path = String(line.dropFirst(3))
            if let arrow = path.range(of: " -> ") { path = String(path[arrow.upperBound...]) } // renames: keep the new name
            path = path.trimmingCharacters(in: CharacterSet(charactersIn: "\""))
            if let kind = ConflictedFile.kind(index: index, tree: tree) {
                unmerged.append(ConflictedFile(path: path, kind: kind))
                return Change(path: path, status: "!")
            }
            let status = index == "?" ? "U" : String(index != " " ? index : tree)
            return Change(path: path, status: status)
        }
        await readOperation(repo, conflicts: unmerged)
        guard repo.id == self.repo?.id else { return }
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
        changes = Array(found.filter { $0.status != "!" }.prefix(200))
        let plan = changes.map(\.plan)
        ticked = CommitPlan.update(ticked: ticked, known: known, files: plan)
        known.formUnion(plan.map(\.path))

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

    // MARK: Merge conflicts

    /// What git is in the middle of, from its folder (`MergeOperation.detect`); a merge's own message goes into an
    /// empty commit box, as `git commit` would offer it.
    @MainActor
    private func readOperation(_ repo: Repo, conflicts found: [ConflictedFile]) async {
        if gitFolder?.repo != repo.id {
            let folder = await Shell.run("git", ["rev-parse", "--absolute-git-dir"], in: repo.url)
            guard folder.ok else { return }
            gitFolder = (repo.id, URL(fileURLWithPath: folder.output.trimmingCharacters(in: .whitespacesAndNewlines)))
        }
        guard let folder = gitFolder?.url, repo.id == self.repo?.id else { return }
        let now = MergeOperation.detect { FileManager.default.fileExists(atPath: folder.appendingPathComponent($0).path) }
        if conflicts != found { conflicts = found }
        if operation != now { operation = now }
        if now == nil { messageFrom = nil }
        if let now, now != .rebase, messageFrom != now, message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
           let text = try? String(contentsOf: folder.appendingPathComponent("MERGE_MSG"), encoding: .utf8) {
            messageFrom = now
            message = text.split(separator: "\n", omittingEmptySubsequences: false).filter { !$0.hasPrefix("#") }
                .joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        }
    }

    /// The branch or commit being brought in, for the merge view's header ("fix/cart-tax").
    @MainActor
    func incomingName() async -> String? {
        guard let repo, let operation, let folder = gitFolder?.url else { return nil }
        if operation == .merge, let text = try? String(contentsOf: folder.appendingPathComponent("MERGE_MSG"), encoding: .utf8),
           let name = MergeOperation.mergedName(fromMessage: text) {
            return name
        }
        let log = await Shell.run("git", ["log", "-1", "--format=%h %s", operation.head], in: repo.url)
        return log.ok ? OneShot.line(log.output, limit: 60) : nil
    }

    /// Accept Yours or Accept Theirs on a whole file: that side's version (or its deletion), staged.
    @MainActor
    func accept(_ side: MergeChoice, for file: ConflictedFile) async {
        guard let repo else { return }
        for arguments in file.acceptCommands(side) {
            let result = await Shell.run("git", arguments, in: repo.url)
            guard result.ok else {
                conflictNote = ("Couldn't take \(side == .yours ? "yours" : "theirs"): " + result.error.trimmingCharacters(in: .whitespacesAndNewlines), true)
                await refresh(repo)
                return
            }
        }
        await refresh(repo)
        conflictNote = (MergeConflicts.progress(operation, conflictsLeft: conflicts.count), false)
    }

    /// Marks a file resolved (`git add`, nothing else), then says what is left. Returns false when git refused.
    @MainActor
    @discardableResult
    func markResolved(_ path: String) async -> Bool {
        guard let repo else { return false }
        let result = await Shell.run("git", MergeConflicts.markResolved(path), in: repo.url)
        await refresh(repo)
        conflictNote = result.ok
            ? (MergeConflicts.progress(operation, conflictsLeft: conflicts.count), false)
            : ("Couldn't mark it resolved: " + result.error.trimmingCharacters(in: .whitespacesAndNewlines), true)
        return result.ok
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

    /// Rollback: the ticked files back to the last commit (new files to the Trash), as JetBrains' Rollback does.
    @MainActor
    func rollback(_ paths: Set<String>) async {
        for change in changes where paths.contains(change.path) { await discard(change) }
    }

    /// Commits the ticked files with the message (`CommitPlan.commands`), then pushes when asked. Runs git itself,
    /// on the user's click.
    @MainActor
    func commit(andPush: Bool, push: @escaping () -> Void) async {
        guard let repo, !committing, conflicts.isEmpty,
              let commands = CommitPlan.commands(message: message, files: changes.map(\.plan), ticked: ticked, amend: amend, finishing: operation != nil)
        else { return }
        committing = true
        defer { committing = false }
        let count = changes.filter { ticked.contains($0.path) }.count
        for arguments in commands {
            let result = await Shell.run("git", arguments, in: repo.url)
            guard result.ok else {
                let reason = result.output.trimmingCharacters(in: .whitespacesAndNewlines).components(separatedBy: "\n").last ?? ""
                commitNote = ("Couldn't commit" + (reason.isEmpty ? "" : ": " + reason), true)
                await IntentFeedback.failed(andPush ? .commitAndPush : .commit)
                await refresh(repo)
                return
            }
        }
        commitNote = (operation?.committed ?? CommitPlan.done(files: count, amend: amend), false)
        conflictNote = nil
        message = ""
        amend = false
        await refresh(repo)
        if andPush { push() }
    }

    /// The last commit's message, for Amend.
    @MainActor
    func lastCommitMessage() async -> String? {
        guard let repo else { return nil }
        let result = await Shell.run("git", ["log", "-1", "--format=%B"], in: repo.url)
        return result.ok ? result.output.trimmingCharacters(in: .whitespacesAndNewlines) : nil
    }
}

extension Change {
    /// The file as the commit rules see it.
    var plan: CommitPlan.File { CommitPlan.File(path: path, status: status) }
}

/// The Commit tool window, as JetBrains lays it out: a toolbar (refresh, rollback, Claude's commit), the changed
/// files with ticks in two groups (Changes, Unversioned Files), then the message, Amend, and Commit or Commit and
/// Push for the ticked files at the foot. The branch's commits and what waits to be pushed sit under the files.
struct ChangesList: View {
    @ObservedObject var files: FilesModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            CommitToolbar(files: files)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    MergeConflictsSection(files: files)
                    ChangedFiles(files: files)
                    UnpushedRow(files: files)
                    BranchCommitList(files: files)
                }
            }
            Hairline()
            CommitBox(files: files)
        }
    }
}

/// Above the files: refresh, rollback of the ticked files, and Claude's own commit (it reviews the diff, writes the
/// messages and commits; nothing is pushed).
private struct CommitToolbar: View {
    @ObservedObject var files: FilesModel
    @State private var confirmRollback = false

    var body: some View {
        HStack(spacing: Space.xxs) {
            HeaderAction(symbol: "arrow.clockwise", label: "Refresh") { Task { await files.refresh(files.repo) } }
            HeaderAction(symbol: "arrow.uturn.backward", label: "Rollback the ticked files") { confirmRollback = true }
                .disabled(files.ticked.isEmpty)
            Spacer(minLength: Space.xs)
            Button { NotificationCenter.default.post(name: .askClaude, object: GitPolicy.commit) } label: {
                HStack(spacing: Space.xs) {
                    ClaudeMark()
                    Text("Commit with Claude")
                }
            }
            .buttonStyle(.flat(.ghost, .compact))
            .fixedSize()
            .disabled(files.changes.isEmpty)
            .tip("Claude reviews the diff, writes the messages and commits. Nothing is pushed.", action: #selector(MainWindowController.commitChanges(_:)))
            .accessibilityLabel("Commit with Claude")
        }
        .padding(.leading, Metric.sidebarInset - (Metric.headerAction - IconSize.glyph) / 2)
        .padding(.trailing, Metric.sidebarInset - Metric.buttonPadCompact)
        .frame(height: Metric.sectionHeader)
        .confirmationDialog(rollbackTitle, isPresented: $confirmRollback) {
            Button("Rollback", role: .destructive) { Task { await files.rollback(files.ticked) } }
        } message: {
            Text("The ticked files go back to the last commit; new files go to the Trash. This cannot be undone.")
        }
    }

    private var rollbackTitle: String {
        files.ticked.count == 1 ? "Rollback 1 file?" : "Rollback \(files.ticked.count) files?"
    }
}

/// The foot of the Commit tool window: Amend, the message, and the two commit buttons. Committing here is plain git
/// on your click (`CommitPlan`); while Claude works in the repo the buttons wait, so a half-done edit is never committed.
private struct CommitBox: View {
    @ObservedObject var files: FilesModel
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: Space.s) {
            HStack(spacing: Metric.iconGap) {
                TickBox(state: files.amend ? .all : .none, label: "Amend") { toggleAmend() }
                Text("Amend").textStyle(TextStyle.callout).foregroundStyle(Color.themeText)
                    .onTapGesture { toggleAmend() }
                Spacer(minLength: Space.xs)
                Text(tickedSummary).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1)
            }
            ZStack(alignment: .topLeading) {
                TextEditor(text: $files.message)
                    .font(.token(TextStyle.body))
                    .foregroundStyle(Color.themeText)
                    .scrollContentBackground(.hidden)
                    .focused($focused)
                    .padding(.horizontal, Space.xs)
                    .padding(.vertical, Space.s)
                    .accessibilityLabel("Commit message")
                if files.message.isEmpty {
                    Text("Commit message")
                        .textStyle(TextStyle.body)
                        .foregroundStyle(Color.themeFaint)
                        .padding(.horizontal, Space.s + Space.xxs)
                        .padding(.vertical, Space.s)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
            .frame(minHeight: Metric.commitMessageMin, maxHeight: Metric.commitMessageMax)
            .fixedSize(horizontal: false, vertical: true)
            .background(RoundedRectangle(cornerRadius: Radius.m).fill(Color.themeRaised))
            .overlay(RoundedRectangle(cornerRadius: Radius.m).strokeBorder(focused ? Color.themeInputBorderFocused : Color.themeInputBorder, lineWidth: Stroke.hairline))
            if let controller = MainWindowController.owning(files) {
                CommitButtons(files: files, activity: controller.activity) { controller.pushBranch(nil) }
            }
            if let note = files.commitNote {
                Text(note.text)
                    .textStyle(TextStyle.caption)
                    .foregroundStyle(note.failed ? Color.themeRemoved : Color.themeMuted)
                    .lineLimit(3)
                    .textSelection(.enabled)
            }
        }
        .padding(Metric.sidebarInset)
    }

    private var tickedSummary: String {
        let ticked = files.changes.filter { files.ticked.contains($0.path) }.count
        return ticked == files.changes.count ? "\(ticked) \(ticked == 1 ? "file" : "files")" : "\(ticked) of \(files.changes.count) files"
    }

    /// Ticking Amend brings back the last commit's message to edit, when there is none yet.
    private func toggleAmend() {
        files.amend.toggle()
        guard files.amend, files.message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        Task { if let last = await files.lastCommitMessage() { files.message = last } }
    }
}

private struct CommitButtons: View {
    @ObservedObject var files: FilesModel
    @ObservedObject var activity: ActivityModel
    let push: () -> Void

    private var working: Bool { files.repo.map { activity.repos[$0.id] != nil } ?? true }
    private var ready: Bool {
        !working && !files.committing && files.conflicts.isEmpty
            && CommitPlan.commands(message: files.message, files: files.changes.map(\.plan), ticked: files.ticked, amend: files.amend,
                                   finishing: files.operation != nil) != nil
    }
    private var why: String {
        if working { return "Claude is working in this repo" }
        if !files.conflicts.isEmpty { return "Resolve the merge conflicts first" }
        return files.operation.map { "Commits everything staged, with the ticked files, to finish the \($0.noun)" }
            ?? "Commits the ticked files with this message, with git"
    }

    var body: some View {
        HStack(spacing: Space.s) {
            Button(files.committing ? "Committing…" : files.amend ? "Amend Commit" : "Commit") {
                Task { await files.commit(andPush: false, push: push) }
            }
            .buttonStyle(.flat(.secondary, .compact))
            .disabled(!ready)
            .fixedSize()
            .tip(why)
            .intentMotion(.commit)
            Button(files.amend ? "Amend and Push" : "Commit and Push") {
                Task { await files.commit(andPush: true, push: push) }
            }
            .buttonStyle(.flat(.ghost, .compact))
            .disabled(!ready)
            .fixedSize()
            .tip("Commits, then pushes this branch")
            .intentMotion(.commitAndPush)
            Spacer(minLength: 0)
        }
    }
}

/// A tick box in the theme's own colours, never the system accent: empty, ticked, or a dash for a partly ticked group.
private struct TickBox: View {
    let state: CommitPlan.Tick
    let label: String
    let toggle: () -> Void

    var body: some View {
        Button(action: toggle) {
            ZStack {
                RoundedRectangle(cornerRadius: Radius.xs).fill(state == .none ? Color.clear : Color.themeControl)
                RoundedRectangle(cornerRadius: Radius.xs).strokeBorder(Color.themeInputBorder, lineWidth: Stroke.hairline)
                switch state {
                case .all:
                    Image(systemName: "checkmark").font(.system(size: Metric.tickGlyph, weight: .bold)).foregroundStyle(Color.themeStrong)
                case .some:
                    Capsule().fill(Color.themeStrong).frame(width: Metric.tickDash, height: Stroke.indicator)
                case .none:
                    EmptyView()
                }
            }
            .frame(width: Metric.tickBox, height: Metric.tickBox)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityValue(state == .all ? "ticked" : state == .some ? "partly ticked" : "not ticked")
    }
}

/// The branch's commits as summaries: the subject, then the message's plain words underneath. Files are left to
/// the diff, which is what the commit-summaries rule asks of the messages.
private struct BranchCommitList: View {
    @ObservedObject var files: FilesModel
    /// Folded at first: the Commit tool window is about what to commit next; the branch's history is underneath.
    @AppStorage("showBranchCommitsInCommit") private var expanded = false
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
                        .tip(TipDetail(commit.subject, lines: [String(commit.hash.prefix(12))] + commit.body.components(separatedBy: "\n").prefix(4)))
                        .contextMenu {
                            Button("Copy Commit Hash") {
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(commit.hash, forType: .string)
                            }
                            CommitWebItems(folder: files.repo?.url, hash: commit.hash, subject: commit.subject, body_: commit.body)
                        }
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
                    .tip(TipText.sync(ahead: files.unpushed, behind: 0, hasUpstream: files.hasUpstream, branch: nil),
                         load: files.repo.map { TipLoads.sync(repo: $0.url, ahead: files.unpushed, behind: 0, hasUpstream: files.hasUpstream, branch: nil) })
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
                        .intentMotion(.createPullRequest)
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
            .intentMotion(.push)
            .accessibilityLabel("Push")
    }
}

/// The changed files in JetBrains' two groups, each with a box that ticks or unticks the whole group: Changes
/// (tracked files, ticked when they first appear) and Unversioned Files (new to git, unticked).
private struct ChangedFiles: View {
    @ObservedObject var files: FilesModel
    @State private var toDiscard: Change?
    @State private var folded: Set<CommitPlan.Group> = []

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if files.changes.isEmpty {
                Text("No changes since the last commit.")
                    .textStyle(TextStyle.callout)
                    .foregroundStyle(Color.themeFaint)
                    .padding(.horizontal, Metric.sidebarInset)
                    .padding(.vertical, Space.s)
            }
            ForEach(CommitPlan.Group.allCases, id: \.self) { group in
                let members = files.changes.filter { CommitPlan.Group.of($0.status) == group }
                if !members.isEmpty {
                    groupHeader(group, members: members)
                    if !folded.contains(group) {
                        ForEach(members) { change in
                            ChangeRow(change: change, repo: files.repo, selected: files.openPath == "diff:" + change.path,
                                      ticked: files.ticked.contains(change.path), tick: { toggle(change) }) { toDiscard = change }
                        }
                    }
                }
            }
            if !files.changes.isEmpty { Hairline().padding(.top, Space.xs) }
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

    /// A group's row: fold, its box (ticks or unticks every file in it), its name and how many files.
    private func groupHeader(_ group: CommitPlan.Group, members: [Change]) -> some View {
        let state = CommitPlan.tick(of: members.map(\.plan), ticked: files.ticked)
        let isOpen = Binding(get: { !folded.contains(group) }, set: { open in
            if open { folded.remove(group) } else { folded.insert(group) }
        })
        return HStack(spacing: Space.s) {
            Image(systemName: "chevron.right")
                .font(.system(size: IconSize.small, weight: .semibold))
                .foregroundStyle(Color.themeMuted)
                .rotationEffect(.degrees(isOpen.wrappedValue ? 90 : 0))
                .animation(.token(Motion.easeOut, Motion.disclosure), value: isOpen.wrappedValue)
                .frame(width: IconSize.small)
                .accessibilityHidden(true)
            TickBox(state: state, label: group.title) {
                let paths = Set(members.map(\.path))
                if state == .all { files.ticked.subtract(paths) } else { files.ticked.formUnion(paths) }
            }
            Text(group.title).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1)
            Text(members.count == 1 ? "1 file" : "\(members.count) files").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
        .contentShape(Rectangle())
        .onTapGesture { isOpen.wrappedValue.toggle() }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isHeader)
    }

    private func toggle(_ change: Change) {
        if files.ticked.contains(change.path) { files.ticked.remove(change.path) } else { files.ticked.insert(change.path) }
    }
}

/// One changed file, with the same anatomy as a tree row after its tick box: the file's icon, its name in the status
/// colour, its folder, and the git letter in the trailing column. A click shows the diff; the box ticks it for commit.
private struct ChangeRow: View {
    let change: Change
    let repo: Repo?
    let selected: Bool
    let ticked: Bool
    let tick: () -> Void
    var discard: () -> Void

    var body: some View {
        Button { NotificationCenter.default.post(name: .openDiff, object: change.path) } label: {
            HStack(spacing: Metric.iconGap) {
                // Indented under its group's chevron, the box lines up with the group's box.
                TickBox(state: ticked ? .all : .none, label: "Commit \(change.name)", toggle: tick)
                    .padding(.leading, IconSize.small + Space.s)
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
                    .tip(TipText.fileStatus(change.status), load: repo.map { TipLoads.fileStatus(repo: $0.url, path: change.path, letter: change.status) })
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
