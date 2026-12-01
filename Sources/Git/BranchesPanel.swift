import SwiftUI

/// The Branches tool window, JetBrains style: a search field and a toolbar (refresh, new branch, fetch) over three
/// groups. Local marks the current branch and says how far each branch is from its upstream; Remote lists each
/// remote's branches, foldable; Worktrees gives each working copy's folder, its branch and the session that works
/// there. A branch's menu checks out, makes, renames, deletes, pushes and updates with plain git, on the user's click;
/// double-click checks out. Show Commits and Compare with Current fold the branch's commits or differing files out
/// under its row; a commit folds out its own files, and a file opens its diff in the editor. While Claude works in the repo, checkout, update, delete and push wait, and the row says why.
struct BranchesPanel: View {
    @ObservedObject var store: WorkspaceStore

    var body: some View {
        if let controller = MainWindowController.owning(workspace: store) {
            BranchesView(model: .of(store), store: store, activity: controller.activity, sessions: controller.chat.sessions, pushes: .shared)
        } else {
            Color.clear
        }
    }
}

private struct BranchesView: View {
    @ObservedObject var model: BranchesModel
    @ObservedObject var store: WorkspaceStore
    @ObservedObject var activity: ActivityModel
    @ObservedObject var sessions: SessionIndex
    @ObservedObject var pushes: PushState

    var body: some View {
        let context = model.context(activity: activity, pushes: pushes)
        let groups = BranchList.groups(model.refs, worktrees: model.worktrees, remotes: model.remotes, filter: model.filter)
        VStack(alignment: .leading, spacing: 0) {
            BranchesToolbar(model: model)
            if store.activeWorkingCopy == nil {
                quiet("Choose a repo first.")
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        if filtering, groups.isEmpty {
                            quiet("Nothing matches “\(model.filter.trimmingCharacters(in: .whitespaces))”.")
                        }
                        if !filtering || !groups.local.isEmpty { local(groups.local, context) }
                        if !filtering || !groups.remotes.isEmpty { remote(groups, context) }
                        if !filtering || !groups.worktrees.isEmpty { worktrees(groups.worktrees) }
                    }
                    .padding(.bottom, Space.m)
                }
            }
            BranchesFoot(model: model)
        }
        .task(id: placeKey) { await model.reload() }
        // A finished turn may have made or moved branches; a new session may have made a worktree.
        .onChange(of: context.claudeWorking) { _, working in if !working { Task { await model.reload() } } }
        .onChange(of: sessions.records.count) { _, _ in Task { await model.reload() } }
    }

    /// The working copy and its branch: when either changes, from here or elsewhere, the lists are read again.
    private var placeKey: String { store.activeWorkingCopy.map { $0.id + "|" + ($0.branch ?? "") } ?? "" }
    private var filtering: Bool { !model.filter.trimmingCharacters(in: .whitespaces).isEmpty }

    /// Folds are kept while searching, but every match shows.
    private func isOpen(_ key: String) -> Bool { filtering || !model.folded.contains(key) }

    private func toggle(_ key: String) {
        if model.folded.contains(key) { model.folded.remove(key) } else { model.folded.insert(key) }
    }

    @ViewBuilder private func local(_ branches: [BranchRef], _ context: BranchContext) -> some View {
        GroupRow(title: "Local", count: branches.count, level: 0, isOpen: isOpen("local")) { toggle("local") }
        if isOpen("local") {
            ForEach(branches) { ref in
                BranchRow(model: model, ref: ref, level: 1, context: context, repoPath: store.activeRepo?.url.path ?? "")
                BranchDetailRows(model: model, ref: ref, level: 2)
            }
            if branches.isEmpty, model.loaded { quiet("No branches yet: the repo has no commits.", level: 1) }
        }
    }

    @ViewBuilder private func remote(_ groups: BranchList.Groups, _ context: BranchContext) -> some View {
        GroupRow(title: "Remote", count: groups.remoteCount, level: 0, isOpen: isOpen("remote")) { toggle("remote") }
        if isOpen("remote") {
            ForEach(groups.remotes, id: \.name) { remote in
                let key = "remote:" + remote.name
                GroupRow(title: remote.name, count: remote.branches.count, level: 1, icon: "globe", isOpen: isOpen(key)) { toggle(key) }
                if isOpen(key) {
                    ForEach(remote.branches) { ref in
                        BranchRow(model: model, ref: ref, level: 2, context: context, repoPath: store.activeRepo?.url.path ?? "")
                        BranchDetailRows(model: model, ref: ref, level: 3)
                    }
                }
            }
            if groups.remotes.isEmpty, model.loaded {
                quiet(model.remotes.isEmpty ? "This repo has no remotes." : "No remote branches yet: fetch to see them.", level: 1)
            }
        }
    }

    @ViewBuilder private func worktrees(_ trees: [Worktree]) -> some View {
        GroupRow(title: "Worktrees", count: trees.count, level: 0, isOpen: isOpen("worktrees")) { toggle("worktrees") }
        if isOpen("worktrees") {
            ForEach(trees) { tree in
                WorktreeRow(model: model, tree: tree, repoPath: store.activeRepo?.url.path ?? "",
                            isPlace: ReaderPaths.normal(tree.path) == ReaderPaths.normal(store.activeWorkingCopy?.url.path ?? ""),
                            sessions: BranchList.sessions(in: tree.path, among: sessions.records)) { record in
                    MainWindowController.owning(workspace: store)?.openSession(record)
                }
            }
        }
    }

    private func quiet(_ text: String, level: Int = 0) -> some View {
        BranchTreeRow(level: level) {
            Text(text).textStyle(TextStyle.callout).foregroundStyle(Color.themeFaint).lineLimit(2)
        }
    }
}

// MARK: - Toolbar and foot

/// The search field, then Refresh, New branch… and Fetch.
private struct BranchesToolbar: View {
    @ObservedObject var model: BranchesModel
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: Space.xs) {
            HStack(spacing: Space.xs) {
                Icon("magnifyingglass").foregroundStyle(Color.themeMuted).accessibilityHidden(true)
                TextField("", text: $model.filter, prompt: Text("Search branches").foregroundStyle(Color.themeFaint))
                    .textFieldStyle(.plain)
                    .textStyle(TextStyle.callout)
                    .foregroundStyle(Color.themeText)
                    .focused($focused)
                    .onExitCommand { model.filter = "" }
                    .accessibilityLabel("Search branches")
                if !model.filter.isEmpty {
                    Button { model.filter = "" } label: {
                        Icon("xmark", size: IconSize.status).foregroundStyle(Color.themeMuted).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .tip("Clear the search")
                    .accessibilityLabel("Clear search")
                }
            }
            .padding(.horizontal, Space.s)
            .frame(height: Metric.field)
            .background(RoundedRectangle(cornerRadius: Radius.s).fill(Color.themeBackground))
            .overlay(RoundedRectangle(cornerRadius: Radius.s)
                .strokeBorder(focused ? Color.themeInputBorderFocused : Color.themeInputBorder, lineWidth: Stroke.hairline))
            HeaderAction(symbol: "arrow.clockwise", label: "Refresh") { Task { await model.reload() } }
            HeaderAction(symbol: "plus", label: "New branch…") { model.askNewBranch(from: nil) }
                .disabled(!model.loaded)
            HeaderAction(symbol: "arrow.down.to.line", label: "Fetch") { Task { await model.fetch() } }
                .intentMotion(.fetch)
                .disabled(model.running != nil)
        }
        .padding(.leading, Metric.sidebarInset)
        // The last glyph sits on the pane's text column, as in the Commit tool window's toolbar.
        .padding(.trailing, Metric.sidebarInset - (Metric.headerAction - IconSize.glyph) / 2)
        .padding(.bottom, Space.s)
    }
}

/// What runs, or how the last action went: git's own words when it refused, selectable so they can be copied.
private struct BranchesFoot: View {
    @ObservedObject var model: BranchesModel

    var body: some View {
        if let running = model.running {
            VStack(alignment: .leading, spacing: 0) {
                Hairline()
                Text(running).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(1)
                    .padding(.horizontal, Metric.sidebarInset)
                    .padding(.vertical, Space.s)
            }
        } else if let note = model.note {
            VStack(alignment: .leading, spacing: 0) {
                Hairline()
                HStack(alignment: .top, spacing: Space.s) {
                    Text(note.text)
                        .textStyle(TextStyle.callout)
                        .foregroundStyle(note.failed ? Color.themeRemoved : Color.themeMuted)
                        .lineLimit(10)
                        .fixedSize(horizontal: false, vertical: true)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button { model.note = nil } label: {
                        Icon("xmark", size: IconSize.status).foregroundStyle(Color.themeMuted).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .tip("Dismiss")
                    .accessibilityLabel("Dismiss")
                }
                .padding(.horizontal, Metric.sidebarInset)
                .padding(.vertical, Space.s)
            }
        }
    }
}

// MARK: - Rows

/// A row of the tree: `level` steps in, the disclosure column (a chevron when the row folds), then its content.
struct BranchTreeRow<Content: View>: View {
    let level: Int
    /// nil: nothing folds here; otherwise whether it is unfolded.
    var chevron: Bool?
    /// Makes the chevron a button of its own (a branch's row, whose click selects it).
    var onChevron: (() -> Void)?
    var height: CGFloat = Metric.rowDense
    @ViewBuilder var content: Content

    var body: some View {
        HStack(spacing: 0) {
            Color.clear.frame(width: CGFloat(level) * Metric.twistie, height: 0)
            Group {
                if let open = chevron {
                    let mark = Image(systemName: "chevron.right")
                        .font(.system(size: IconSize.small, weight: .semibold))
                        .foregroundStyle(Color.themeMuted)
                        .rotationEffect(.degrees(open ? 90 : 0))
                        .animation(.token(Motion.easeOut, Motion.disclosure), value: open)
                    if let onChevron {
                        Button(action: onChevron) { mark.frame(width: Metric.twistie, height: height).contentShape(Rectangle()) }
                            .buttonStyle(.plain)
                            .accessibilityLabel(open ? "Fold" : "Unfold")
                    } else {
                        mark.accessibilityHidden(true)
                    }
                }
            }
            .frame(width: Metric.twistie, alignment: .leading)
            HStack(spacing: Metric.iconGap) { content }
        }
        .padding(.horizontal, Metric.sidebarInset)
        // At least the row height; a message git wrote over several lines makes its row taller.
        .frame(maxWidth: .infinity, minHeight: height, alignment: .leading)
    }
}

/// Local, Remote, Worktrees, or one remote: its name and how many it holds. A click folds or unfolds it.
private struct GroupRow: View {
    let title: String
    let count: Int
    let level: Int
    var icon: String?
    let isOpen: Bool
    let toggle: () -> Void

    var body: some View {
        BranchTreeRow(level: level, chevron: isOpen) {
            if let icon { Icon(icon).foregroundStyle(Color.themeMuted).accessibilityHidden(true) }
            Text(title).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1)
            Text("\(count)").textStyle(TextStyle.caption).monospacedDigit().foregroundStyle(Color.themeMuted)
            Spacer(minLength: 0)
        }
        .contentShape(Rectangle())
        .onTapGesture(perform: toggle)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(title), \(count)")
        .accessibilityValue(isOpen ? "unfolded" : "folded")
        .accessibilityAddTraits([.isHeader, .isButton])
        .accessibilityAction { toggle() }
    }
}

/// One branch: the current one marked, its name, and how far it is from its upstream. Its menu holds the actions;
/// double-click checks out.
private struct BranchRow: View {
    @ObservedObject var model: BranchesModel
    let ref: BranchRef
    let level: Int
    let context: BranchContext
    let repoPath: String

    var body: some View {
        let selected = model.selection == ref.id
        let counts = BranchList.aheadBehind(ref)
        BranchTreeRow(level: level, chevron: model.details[ref.id] == nil ? nil : true, onChevron: { model.fold(ref) }) {
            Icon(ref.isCurrent ? "tag" : "arrow.triangle.branch")
                .foregroundStyle(ref.isCurrent ? Color.themeText : Color.themeMuted)
                .accessibilityHidden(true)
            Text(ref.isRemote ? ref.shortName : ref.name)
                .textStyle(ref.isCurrent ? TextStyle.body.weight(.semibold) : TextStyle.body)
                .foregroundStyle(ref.isCurrent ? Color.themeStrong : Color.themeText)
                .lineLimit(1)
                .truncationMode(.middle)
                .layoutPriority(1)
            Spacer(minLength: Space.xs)
            if let elsewhere {
                Icon("folder").foregroundStyle(Color.themeMuted).tip("Checked out in \(elsewhere)")
            }
            if ref.upstreamGone {
                Text("gone").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
            } else if !counts.isEmpty {
                Text(counts).textStyle(TextStyle.caption).monospacedDigit().foregroundStyle(selected ? Color.themeText : Color.themeMuted)
            }
        }
        .flatRow(selected: selected)
        .onTapGesture(count: 2) { model.run(.checkout, on: ref) }
        .simultaneousGesture(TapGesture().onEnded { model.selection = ref.id })
        .tip(tip, load: ref.upstream == nil || (ref.ahead == 0 && ref.behind == 0) ? nil
             : TipLoads.branchSync(repo: URL(fileURLWithPath: repoPath), branch: ref.name, upstream: ref.upstream ?? "", base: tip))
        .contextMenu { menu }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityText)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityHint("Double-click to check out")
        .accessibilityAction { model.run(.checkout, on: ref) }
        .accessibilityActions {
            ForEach(BranchCommand.actions(for: ref), id: \.self) { action in
                Button(action.title) { model.run(action, on: ref) }
            }
        }
    }

    /// The folder of another worktree that has this branch checked out, as the list shows it.
    private var elsewhere: String? {
        guard let tree = ref.worktree, ReaderPaths.normal(tree) != ReaderPaths.normal(context.place) else { return nil }
        return BranchList.displayPath(tree, repo: repoPath)
    }

    /// The branch, how it stands with its upstream, its last commit; the commits either side load on hover.
    private var tip: TipDetail {
        let sync = ref.isRemote ? nil : ref.upstreamGone ? TipDetail("Upstream gone", lines: ["\(ref.upstream ?? "Its branch") was deleted on the remote"])
            : TipText.branchSync(branch: ref.name, ahead: ref.ahead, behind: ref.behind, upstream: ref.upstream)
        var lines = [sync?.title ?? BranchList.upstreamSentence(ref)].compactMap { $0 } + (sync?.lines ?? [])
        lines.append("Last commit: \(ref.subject) · \(ref.age)")
        if let elsewhere { lines.append("Checked out in \(elsewhere)") }
        return TipDetail(ref.isRemote ? ref.shortName : ref.name, lines: lines,
                         note: context.claudeWorking ? "Checkout, update, delete and push wait while Claude works in this repo" : "Double-click to check out")
    }

    private var accessibilityText: String {
        [ref.name, ref.isCurrent ? "current branch" : nil, BranchList.upstreamSentence(ref), elsewhere.map { "checked out in \($0)" }]
            .compactMap { $0 }.joined(separator: ", ")
    }

    @ViewBuilder private var menu: some View {
        if context.claudeWorking {
            Text("Claude is working here: checkout, update, delete and push wait")
        }
        let actions = BranchCommand.actions(for: ref)
        Section { item(.checkout); item(.newBranch) }
        Section { item(.showCommits); item(.compare) }
        Section {
            if actions.contains(.update) { item(.update) }
            if actions.contains(.push) { item(.push) }
        }
        if actions.contains(.rename) {
            Section { item(.rename); item(.delete) }
        }
    }

    private func item(_ action: BranchAction) -> some View {
        Button(menuTitle(action)) { model.run(action, on: ref) }
            .disabled(BranchCommand.reason(action, for: ref, in: context) != nil)
    }

    /// Show Commits and Compare with Current fold away again from the same item.
    private func menuTitle(_ action: BranchAction) -> String {
        switch (action, model.details[ref.id]?.kind) {
        case (.showCommits, .commits): return "Hide Commits"
        case (.compare, .files): return "Hide Comparison"
        default: return action.title
        }
    }
}

/// What is folded out under a branch: a line saying what the list is, then its commits or files. A commit's click
/// folds its changed files out under it; a file's click opens its diff in the editor (against the commit's parent,
/// or the branch against the current one), as JetBrains does.
private struct BranchDetailRows: View {
    @ObservedObject var model: BranchesModel
    let ref: BranchRef
    let level: Int

    var body: some View {
        switch model.details[ref.id] {
        case .loading?:
            line("Loading…", colour: Color.themeFaint)
        case .failed(_, let text)?:
            line(text, colour: Color.themeRemoved, wraps: true)
        case .commits(let commits, let more)?:
            line(BranchCommand.commitsHeading(commits.count, more: more), colour: Color.themeMuted,
                 help: BranchCommand.commitsDetail(commits.count, more: more, current: model.currentName))
            ForEach(commits) { commit in
                commitRow(commit)
                if model.showsFiles(of: commit) { commitFiles(commit) }
            }
        case .files(let files)?:
            line(BranchCommand.filesHeading(files.count), colour: Color.themeMuted, help: BranchCommand.filesDetail(files.count, current: model.currentName))
            ForEach(files) { file in
                DiffFileRow(file: file, level: level, selected: model.selection == "compare:\(ref.id):\(file.path)") {
                    model.openDiff(file, comparing: ref)
                }
            }
        case nil:
            EmptyView()
        }
    }

    private func commitRow(_ commit: BranchCommit) -> some View {
        let open = model.showsFiles(of: commit)
        let toggle = { Task { await model.toggleFiles(of: commit) } }
        return BranchTreeRow(level: level, chevron: open, onChevron: { _ = toggle() }) {
            Icon("smallcircle.filled.circle").foregroundStyle(Color.themeMuted).accessibilityHidden(true)
            // The subject has the row to itself, three levels in; its hash and body are in the tooltip.
            Text(commit.subject).textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                .lineLimit(1)
                .truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .flatRow()
        .onTapGesture { _ = toggle() }
        .tip(TipDetail(commit.subject, lines: [String(commit.hash.prefix(12))] + commit.body.components(separatedBy: "\n").prefix(6)))
        .contextMenu {
            Button("Copy Commit Hash") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(commit.hash, forType: .string)
            }
            CommitWebItems(folder: model.repo?.url, hash: commit.hash, subject: commit.subject, body_: commit.body)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Commit \(commit.hash), \(commit.subject)")
        .accessibilityValue(open ? "unfolded" : "folded")
        .accessibilityAddTraits(.isButton)
        .accessibilityHint("Shows the files it changed")
        .accessibilityAction { _ = toggle() }
    }

    @ViewBuilder private func commitFiles(_ commit: BranchCommit) -> some View {
        switch model.commitFiles[commit.hash] {
        case .loading?:
            line("Loading…", colour: Color.themeFaint, level: level + 1)
        case .failed(let text)?:
            line(text, colour: Color.themeRemoved, wraps: true, level: level + 1)
        case .files(let files)?:
            if files.isEmpty { line("No files changed", colour: Color.themeFaint, level: level + 1) }
            ForEach(files) { file in
                DiffFileRow(file: file, level: level + 1, selected: model.selection == "commit:\(commit.hash):\(file.path)") {
                    model.openDiff(file, in: commit)
                }
            }
        case nil:
            EmptyView()
        }
    }

    /// The heading on one line, cut in the middle; git's refusal in full, over as many lines as it takes.
    /// `help`: the line in full, as its tooltip.
    @ViewBuilder private func line(_ text: String, colour: Color, wraps: Bool = false, level: Int? = nil, help: String? = nil) -> some View {
        let row = BranchTreeRow(level: level ?? self.level) {
            Text(text).textStyle(TextStyle.caption).foregroundStyle(colour)
                .lineLimit(wraps ? 6 : 1)
                .truncationMode(.tail)
                .fixedSize(horizontal: false, vertical: wraps)
                .padding(.vertical, wraps ? Space.xxs : 0)
        }
        if let help { row.tip(help).accessibilityLabel(help) } else { row }
    }
}

/// A changed file under a commit or a comparison: its name in the colour of its change, its folder, its letter.
/// A click opens its diff in the editor.
private struct DiffFileRow: View {
    let file: FileDifference
    let level: Int
    let selected: Bool
    let open: () -> Void

    var body: some View {
        BranchTreeRow(level: level) {
            FileIconView(kind: FileKind.of(path: file.path, isDirectory: false))
            Text(file.name).textStyle(TextStyle.body).foregroundStyle(colour).lineLimit(1).truncationMode(.middle).layoutPriority(1)
            if !file.folder.isEmpty {
                Text(file.folder).textStyle(TextStyle.caption).foregroundStyle(selected ? Color.themeText : Color.themeMuted)
                    .lineLimit(1).truncationMode(.head)
            }
            Spacer(minLength: Space.xs)
            Text(file.status).textStyle(TextStyle.monoStrong).foregroundStyle(colour).fixedSize()
        }
        .flatRow(selected: selected)
        .onTapGesture(perform: open)
        .tip(file.oldPath.map { "Renamed from \($0)" } ?? file.path)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(file.path), \(statusName)")
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityHint("Opens its diff")
        .accessibilityAction { open() }
    }

    private var colour: Color {
        switch file.status {
        case "A", "C": return Color.themeAdded
        case "D": return Color.themeRemoved
        default: return Color.themeModified
        }
    }

    private var statusName: String {
        switch file.status {
        case "A": return "added"
        case "C": return "copied"
        case "D": return "deleted"
        case "R": return "renamed"
        default: return "modified"
        }
    }
}

/// A working copy: its folder's name and where it is, then its branch and the session that works there.
/// Double-click opens that session.
private struct WorktreeRow: View {
    @ObservedObject var model: BranchesModel
    let tree: Worktree
    let repoPath: String
    /// The working copy the window acts in now.
    let isPlace: Bool
    let sessions: [SessionRecord]
    let open: (SessionRecord) -> Void

    var body: some View {
        let selected = model.selection == tree.id
        let label = BranchList.folderLabel(tree.path, repo: repoPath)
        BranchTreeRow(level: 1, height: Metric.rowTwoLine) {
            Icon("folder").foregroundStyle(isPlace ? Color.themeText : Color.themeMuted).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 0) {
                // As a file row: the name, then its folder in a quieter tier, cut from the front when narrow.
                HStack(spacing: Metric.iconGap) {
                    Text(label.name)
                        .textStyle(isPlace ? TextStyle.body.weight(.semibold) : TextStyle.body)
                        .foregroundStyle(isPlace ? Color.themeStrong : Color.themeText)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .layoutPriority(1)
                    Text(tree.isMain ? "Repo folder" : label.location)
                        .textStyle(TextStyle.caption)
                        .foregroundStyle(selected ? Color.themeText : Color.themeMuted)
                        .lineLimit(1)
                        .truncationMode(.head)
                }
                HStack(spacing: Space.xs) {
                    Text(tree.branch ?? "detached")
                        .textStyle(TextStyle.mono)
                        .foregroundStyle(selected ? Color.themeText : Color.themeMuted)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .layoutPriority(1)
                    Text("·").textStyle(TextStyle.caption).foregroundStyle(Color.themeFaint).accessibilityHidden(true)
                    Text(detail)
                        .textStyle(TextStyle.caption)
                        .foregroundStyle(sessions.isEmpty ? Color.themeFaint : selected ? Color.themeText : Color.themeMuted)
                        .lineLimit(1)
                }
            }
        }
        .flatRow(selected: selected)
        .onTapGesture(count: 2) { if let first = sessions.first { open(first) } }
        .simultaneousGesture(TapGesture().onEnded { model.selection = tree.id })
        .tip(tip)
        .contextMenu {
            Button("Open Session") { if let first = sessions.first { open(first) } }
                .disabled(sessions.isEmpty)
            Section {
                Button("Reveal in Finder") { reveal() }
                Button("Copy Path") { copy() }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(BranchList.displayPath(tree.path, repo: repoPath)), on \(tree.branch ?? "a detached commit"), \(detail)")
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { if let first = sessions.first { open(first) } else { reveal() } }
        .accessibilityAction(named: "Reveal in Finder") { reveal() }
        .accessibilityAction(named: "Copy Path") { copy() }
    }

    /// Who works here: the session's title, "Fix totals and 2 more", or "No session".
    private var detail: String {
        if tree.isPrunable { return "Its folder is gone" }
        return [BranchList.occupants(sessions) ?? "No session", tree.isLocked ? "locked" : nil].compactMap { $0 }.joined(separator: " · ")
    }

    private var tip: String {
        ([tree.path] + sessions.prefix(4).map { "Session: \($0.displayTitle)" }).joined(separator: "\n")
    }

    private func reveal() {
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: tree.path)])
    }

    private func copy() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(tree.path, forType: .string)
    }
}
