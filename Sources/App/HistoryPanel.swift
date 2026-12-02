import SwiftUI

/// The History tool window's state. A file's history: its commits (`FileLog`) and its local versions
/// (`LocalHistory`) as one timeline, newest first, with its uncommitted changes on top when it has any. A click opens
/// that commit's change to the file, or a local version against the file as it is now; ⌘-click a second row and the
/// two are compared. Recent changes: the latest local versions across the repo, by change.
final class HistoryModel: ObservableObject {
    /// A row: the file's uncommitted changes, a commit, or a local version.
    enum Row: Equatable, Identifiable {
        case uncommitted
        case commit(FileLog.Revision)
        case local(LocalVersion)
        var id: String {
            switch self {
            case .uncommitted: return "now"
            case .commit(let revision): return revision.hash
            case .local(let version): return "local-" + version.id
            }
        }
    }

    /// One file's history, or the repo's recent changes.
    enum Mode: Hashable { case file, recent }

    @Published var mode: Mode = .file
    /// The file, inside its repo, as it is named today.
    @Published private(set) var path: String?
    /// The repo the file belongs to (the window controller sets it with the file).
    var repo: Repo?
    @Published private(set) var loading = false
    @Published private(set) var failed = false
    @Published private(set) var rows: [Row] = []
    @Published private(set) var truncated = false
    /// The row last opened, and the one ⌘-clicked to compare with it.
    @Published private(set) var picked: String?
    @Published private(set) var comparing: String?
    /// The file's local versions, newest first.
    @Published private(set) var local: [LocalVersion] = []
    private var commits: [FileLog.Revision] = []
    private var uncommitted = false

    /// Recent changes: the repo they are of, and its changes, newest first.
    var recentRepo: Repo?
    @Published private(set) var recent: [LocalChangeGroup] = []
    @Published private(set) var recentLoading = false

    /// Opens a diff in the editor (the window controller's).
    var open: ((DiffSubject) -> Void)?
    /// The header's Refresh.
    var reload: (() -> Void)?
    /// Puts a local version back (the window controller's, through the editor's save rules).
    var revert: ((LocalVersion) -> Void)?
    /// The mode was switched from the header.
    var modeChanged: ((Mode) -> Void)?
    /// A recent change's file, shown as its own history.
    var showFile: ((String) -> Void)?

    var revisions: [FileLog.Revision] { commits }

    func begin(_ path: String) {
        if path != self.path {
            rows = []
            local = []
            commits = []
            uncommitted = false
            picked = nil
            comparing = nil
        }
        self.path = path
        mode = .file
        loading = true
        failed = false
    }

    func finish(_ revisions: [FileLog.Revision]?, uncommitted: Bool) {
        loading = false
        failed = revisions == nil
        commits = revisions ?? []
        self.uncommitted = uncommitted
        truncated = commits.count >= FileLog.limit
        rebuild()
    }

    /// The file's local versions arrived (or changed).
    func finishLocal(_ versions: [LocalVersion], for path: String) {
        guard path == self.path else { return }
        local = versions
        rebuild()
    }

    private func rebuild() {
        let timeline = LocalHistory.timeline(local: local, commits: commits).map { entry -> Row in
            switch entry {
            case .local(let version): return .local(version)
            case .commit(let revision): return .commit(revision)
            }
        }
        rows = (uncommitted ? [.uncommitted] : []) + timeline
        if let picked, !rows.contains(where: { $0.id == picked }), !Self.isRecent(picked) { self.picked = nil }
        if let comparing, !rows.contains(where: { $0.id == comparing }) { self.comparing = nil }
    }

    /// A click: the row's own change, or a local version against the file as it is now.
    func pick(_ row: Row) {
        guard let path else { return }
        picked = row.id
        comparing = nil
        switch row {
        case .uncommitted: open?(DiffSubject(.workingTree, file: path))
        case .commit(let revision): open?(FileLog.change(revision))
        case .local(let version): open?(Self.againstNow(version, file: path))
        }
    }

    /// ⌘-click: this row against the one picked before it. With nothing picked yet it is just a click; a local version
    /// and a commit are not compared (one is not in git), so that too is a click.
    func compare(with row: Row) {
        guard let path, let picked, picked != row.id, let first = rows.first(where: { $0.id == picked }) else {
            pick(row)
            return
        }
        switch (first, row) {
        case (.commit(let a), .commit(let b)): open?(FileLog.compare(a, b, in: revisions))
        case (.commit(let a), .uncommitted), (.uncommitted, .commit(let a)): open?(FileLog.compareWithCurrent(a, currentPath: path))
        case (.local(let a), .local(let b)):
            let (older, newer) = a.date <= b.date ? (a, b) : (b, a)
            open?(DiffSubject(.local(from: older.blob ?? "", to: newer.blob ?? "",
                                     title: LocalHistory.clock(older.date) + " … " + LocalHistory.clock(newer.date)), file: path))
        case (.local(let a), .uncommitted), (.uncommitted, .local(let a)): open?(Self.againstNow(a, file: path))
        default: return pick(row)
        }
        comparing = row.id
    }

    /// The row's menu: a commit against the file as it is now.
    func compareWithCurrent(_ revision: FileLog.Revision) {
        guard let path else { return }
        picked = revision.hash
        comparing = "now"
        open?(FileLog.compareWithCurrent(revision, currentPath: path))
    }

    /// A local version's own change: against the version before it.
    func showChange(_ version: LocalVersion) {
        guard let path else { return }
        picked = Row.local(version).id
        comparing = nil
        let before = local.drop { $0.id != version.id }.dropFirst().first
        open?(Self.change(from: before, to: version, file: path))
    }

    /// Up and down from the keyboard, as a list does.
    func step(_ by: Int) {
        guard !rows.isEmpty else { return }
        let at = picked.flatMap { id in rows.firstIndex { $0.id == id } }
        let next = at.map { $0 + by } ?? (by > 0 ? 0 : rows.count - 1)
        guard rows.indices.contains(next) else { return }
        pick(rows[next])
    }

    static func againstNow(_ version: LocalVersion, file: String) -> DiffSubject {
        DiffSubject(.local(from: version.blob ?? "", to: nil, title: version.title + ", " + LocalHistory.clock(version.date)), file: file)
    }

    static func change(from before: LocalVersion?, to version: LocalVersion, file: String) -> DiffSubject {
        DiffSubject(.local(from: before?.blob ?? "", to: version.blob ?? "", title: version.title + ", " + LocalHistory.clock(version.date)), file: file)
    }

    // MARK: Recent changes

    func beginRecent(_ repo: Repo) {
        if repo.id != recentRepo?.id { recent = [] }
        recentRepo = repo
        mode = .recent
        recentLoading = true
    }

    func finishRecent(_ groups: [LocalChangeGroup]) {
        recentLoading = false
        recent = groups
    }

    static func recentID(_ group: LocalChangeGroup, _ file: LocalChangeGroup.File) -> String { "recent-\(group.id)-\(file.id)" }
    private static func isRecent(_ id: String) -> Bool { id.hasPrefix("recent-") }

    /// The files of recent changes in the order listed.
    var recentFiles: [(group: LocalChangeGroup, file: LocalChangeGroup.File)] {
        recent.flatMap { group in group.files.map { (group, $0) } }
    }

    /// A recent change's file: what the change did to it, from before it to after.
    func pickRecent(_ group: LocalChangeGroup, _ file: LocalChangeGroup.File) {
        picked = Self.recentID(group, file)
        comparing = nil
        open?(Self.change(from: file.previous, to: file.version, file: file.version.path))
    }

    /// The file as it is now against how it was before the change.
    func recentAgainstNow(_ group: LocalChangeGroup, _ file: LocalChangeGroup.File) {
        guard let before = file.previous else { return }
        picked = Self.recentID(group, file)
        open?(Self.againstNow(before, file: file.version.path))
    }

    /// The list as text, for launch actions: one line a row, › on the picked one and + on the compared one.
    func reportText() -> String {
        if mode == .recent {
            var out = ["recent changes in \(recentRepo?.name ?? "nothing"): \(recent.count) changes" + (recentLoading ? " (loading)" : "")]
            for group in recent {
                out.append("\(group.title) · \(group.files.count == 1 ? "1 file" : "\(group.files.count) files")")
                for file in group.files {
                    let mark = Self.recentID(group, file) == picked ? "› " : "  "
                    out.append(mark + "  \(file.version.path)" + (file.version.caption.map { " [\($0)]" } ?? "")
                               + " \(file.previous?.blob.map { String($0.prefix(8)) } ?? "none")→\(file.version.blob.map { String($0.prefix(8)) } ?? "none")")
                }
            }
            return out.joined(separator: "\n") + "\n"
        }
        guard let path else { return "nothing\n" }
        var out = ["history of \(path): \(revisions.count) commits, \(local.count) local versions" + (rows.first == .uncommitted ? ", uncommitted changes" : "")
                   + (loading ? " (loading)" : "") + (failed ? " (failed)" : "")]
        for row in rows {
            let mark = row.id == picked ? "› " : row.id == comparing ? "+ " : "  "
            switch row {
            case .uncommitted: out.append(mark + "uncommitted changes")
            case .commit(let r):
                out.append(mark + "\(r.short) \(r.author): \(r.subject)" + (r.oldPath.map { " (renamed from \($0))" } ?? "")
                           + (r.path != path && r.oldPath == nil ? " [as \(r.path)]" : ""))
            case .local(let version): out.append(mark + LocalHistory.reportLine(version))
            }
        }
        return out.joined(separator: "\n") + "\n"
    }
}

/// History, below the conversation. A file's history, JetBrains' Show History: its commits and its local versions
/// in one timeline, newest first; the file's uncommitted changes on top. A commit has its subject, author, age and
/// hash; a local version its time, a mark for who made it (you, Claude in the accent, a change from outside) and what
/// made it. Interleaved rather than a section of their own: a version saved before a commit reads where it happened,
/// and "how was it before that commit" is one look. A click shows a commit's change, or a version against the file
/// as it is now; ⌘-click a second row to compare the two. Recent changes, JetBrains' Recent Changes: what changed
/// across the repo lately, a change at a time (a turn of Claude's, a replace, a save), with its files.
struct HistoryPanel: View {
    @ObservedObject var model: HistoryModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ToolHeader(title: "History") {
                TextTabs(selection: Binding(get: { model.mode }, set: { mode in model.modeChanged?(mode) }),
                         items: [(HistoryModel.Mode.file, "File"), (.recent, "Recent changes")])
                    .padding(.trailing, Space.s)
                if model.mode == .recent || model.path != nil {
                    HeaderAction(symbol: "arrow.clockwise", label: "Refresh the history") { model.reload?() }
                }
            }
            if model.mode == .recent { recentContent } else { content }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color.themeSide)
    }

    // MARK: A file

    @ViewBuilder private var content: some View {
        if let path = model.path {
            summary(path)
            if model.failed, model.local.isEmpty {
                line("exclamationmark.triangle", "git couldn't read this file's history.")
            } else if model.rows.isEmpty {
                line("clock", model.loading ? "Reading the history…" : "No commits or local versions of this file yet.")
            } else {
                list
            }
        } else {
            line("clock.arrow.circlepath", "Right-click a file and choose Show History to see its commits and local versions.")
        }
    }

    private func summary(_ path: String) -> some View {
        let name = (path as NSString).lastPathComponent
        let folder = (path as NSString).deletingLastPathComponent
        return HStack(spacing: Metric.iconGap) {
            FileIconView(url: URL(fileURLWithPath: path), isDirectory: false)
            Text(name).textStyle(TextStyle.body.weight(.semibold)).foregroundStyle(Color.themeText).lineLimit(1).fixedSize()
            if !folder.isEmpty {
                Text(folder).textStyle(TextStyle.mono).foregroundStyle(Color.themeMuted).lineLimit(1).truncationMode(.head)
            }
            Text(Self.counted(model)).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(1).fixedSize()
            Spacer(minLength: 0)
            // The hint gives way first in a narrow panel.
            Text("⌘-click a second row to compare").textStyle(TextStyle.caption).foregroundStyle(Color.themeFaint).lineLimit(1)
                .layoutPriority(-1)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
        .accessibilityElement(children: .combine)
    }

    static func counted(_ model: HistoryModel) -> String {
        let count = model.revisions.count
        var commits = count == 1 ? "1 commit" : "\(count.formatted()) commits"
        if model.truncated { commits = "the last \(commits)" }
        let local = model.local.count
        return local == 0 ? commits : commits + " · " + (local == 1 ? "1 local version" : "\(local.formatted()) local versions")
    }

    private var list: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(model.rows) { row in
                        rowView(row).id(row.id)
                    }
                }
                .padding(.bottom, Space.s)
            }
            .scrollIndicators(.automatic)
            .onChange(of: model.picked) { _, picked in
                if let picked { proxy.scrollTo(picked) }
            }
        }
    }

    @ViewBuilder private func rowView(_ row: HistoryModel.Row) -> some View {
        let selected = row.id == model.picked || row.id == model.comparing
        Button {
            if NSEvent.modifierFlags.contains(.command) { model.compare(with: row) } else { model.pick(row) }
        } label: {
            HStack(spacing: Space.m) {
                switch row {
                case .uncommitted:
                    Circle().fill(Color.themeModified).frame(width: IconSize.stateDot, height: IconSize.stateDot)
                        .frame(width: Metric.lineNumberColumn, alignment: .center)
                    Text("Uncommitted changes").textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1)
                    Spacer(minLength: 0)
                case .commit(let revision):
                    Text(revision.short).textStyle(TextStyle.mono).foregroundStyle(Color.themeFaint)
                        .frame(width: Self.firstColumn, alignment: .leading)
                    // In a narrow panel the caption gives way first, then the author, then the subject; the age
                    // stays whole, and nothing runs past the edge.
                    Text(revision.subject).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1).truncationMode(.tail)
                        .layoutPriority(1)
                    if let old = revision.oldPath {
                        Text("renamed from \((old as NSString).lastPathComponent)").textStyle(TextStyle.caption)
                            .foregroundStyle(Color.themeMuted).lineLimit(1).layoutPriority(-1)
                    } else if revision.change == "A" {
                        Text("added").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1).layoutPriority(-1)
                    } else if revision.change == "D" {
                        Text("deleted").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1).layoutPriority(-1)
                    }
                    Spacer(minLength: Space.m)
                    Text(revision.author).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(1)
                    Text(SessionTree.age(revision.date)).textStyle(TextStyle.callout).monospacedDigit().foregroundStyle(Color.themeFaint)
                        .lineLimit(1).fixedSize()
                case .local(let version):
                    localLabel(version, selected: selected)
                }
            }
            .padding(.horizontal, Metric.sidebarInset)
            .frame(height: Metric.rowDense)
            .flatRow(selected: selected)
        }
        .buttonStyle(.plain)
        .contextMenu { menu(row) }
        .accessibilityLabel(Self.label(row))
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(named: "Compare with the selected row") { model.compare(with: row) }
        .modifier(RevertAction(version: { if case .local(let v) = row, v.canRevert { return v } else { return nil } }(), revert: model.revert))
    }

    /// Where a commit has its hash, a local version has its mark and its time; then what made it, and who.
    @ViewBuilder private func localLabel(_ version: LocalVersion, selected: Bool) -> some View {
        HStack(spacing: Space.xs) {
            LocalMark(version: version)
            Text(LocalHistory.clock(version.date)).textStyle(TextStyle.mono).monospacedDigit()
                .foregroundStyle(selected ? Color.themeMuted : .themeFaint).lineLimit(1).fixedSize()
        }
        .frame(width: Self.firstColumn, alignment: .leading)
        Text(version.title).textStyle(TextStyle.body).foregroundStyle(version.before ? Color.themeMuted : .themeText)
            .lineLimit(1).truncationMode(.tail).layoutPriority(1)
        if let caption = version.caption {
            Text(caption).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1).layoutPriority(-1)
        }
        Spacer(minLength: Space.m)
        Text(version.who).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(1)
        Text(SessionTree.age(version.date)).textStyle(TextStyle.callout).monospacedDigit().foregroundStyle(Color.themeFaint)
            .lineLimit(1).fixedSize()
    }

    /// The commit hash's column: wide enough for a mark and a time ("30 Nov 14:02" is cut, the age says the day).
    static let firstColumn = Metric.lineNumberColumn + Space.xl + Space.x3

    @ViewBuilder private func menu(_ row: HistoryModel.Row) -> some View {
        switch row {
        case .uncommitted:
            Button("Show Changes") { model.pick(row) }
        case .commit(let revision):
            Button("Show Changes") { model.pick(row) }
            Button("Compare with Current File") { model.compareWithCurrent(revision) }
            if let picked = model.picked, picked != row.id {
                Button("Compare with Selected") { model.compare(with: row) }
            }
            CommitWebItems(folder: model.repo?.url, hash: revision.hash, subject: revision.subject,
                           file: revision.change == "D" ? nil : revision.path)
            Divider()
            Button("Copy Commit Hash") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(revision.hash, forType: .string)
            }
        case .local(let version):
            Button("Compare with Current File") { model.pick(row) }
            Button("Show This Change") { model.showChange(version) }
            if let picked = model.picked, picked != row.id, picked.hasPrefix("local-") {
                Button("Compare with Selected") { model.compare(with: row) }
            }
            Divider()
            Button("Revert to This Version") { model.revert?(version) }.disabled(!version.canRevert)
        }
    }

    static func label(_ row: HistoryModel.Row) -> String {
        switch row {
        case .uncommitted: return "Uncommitted changes"
        case .commit(let r): return "Commit \(r.short) by \(r.author), \(SessionTree.age(r.date)): \(r.subject)"
        case .local(let v): return "Local version, \(LocalHistory.clock(v.date)), \(SessionTree.age(v.date)): \(v.title)" + (v.caption.map { ", \($0)" } ?? "")
        }
    }

    // MARK: Recent changes

    @ViewBuilder private var recentContent: some View {
        HStack(spacing: Metric.iconGap) {
            Text("Recent changes" + (model.recentRepo.map { " in \($0.name)" } ?? "")).textStyle(TextStyle.body.weight(.semibold))
                .foregroundStyle(Color.themeText).lineLimit(1).fixedSize()
            Text(model.recent.count == 1 ? "1 change" : "\(model.recent.count) changes").textStyle(TextStyle.callout)
                .foregroundStyle(Color.themeMuted).lineLimit(1).fixedSize()
            Spacer(minLength: 0)
            Text("Kept on this Mac, not in git").textStyle(TextStyle.caption).foregroundStyle(Color.themeFaint).lineLimit(1)
                .layoutPriority(-1)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
        .accessibilityElement(children: .combine)
        if model.recent.isEmpty {
            line("clock", model.recentLoading ? "Reading recent changes…" : "Nothing changed lately. Saves, Claude's edits and changes from outside show here.")
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(model.recent) { group in
                            groupHeader(group)
                            ForEach(group.files) { file in
                                recentFile(group, file).id(HistoryModel.recentID(group, file))
                            }
                        }
                    }
                    .padding(.bottom, Space.s)
                }
                .scrollIndicators(.automatic)
                .onChange(of: model.picked) { _, picked in
                    if let picked { proxy.scrollTo(picked) }
                }
            }
        }
    }

    private func groupHeader(_ group: LocalChangeGroup) -> some View {
        HStack(spacing: Space.m) {
            HStack(spacing: Space.xs) {
                if let first = group.files.first { LocalMark(version: first.version) }
                Text(LocalHistory.clock(group.date)).textStyle(TextStyle.mono).monospacedDigit().foregroundStyle(Color.themeFaint)
                    .lineLimit(1).fixedSize()
            }
            .frame(width: Self.firstColumn, alignment: .leading)
            Text(group.title).textStyle(TextStyle.body.weight(.medium)).foregroundStyle(Color.themeText).lineLimit(1).truncationMode(.tail)
                .layoutPriority(1)
            Text(group.files.count == 1 ? "1 file" : "\(group.files.count) files").textStyle(TextStyle.callout)
                .foregroundStyle(Color.themeMuted).lineLimit(1).layoutPriority(-1)
            Spacer(minLength: Space.m)
            Text(SessionTree.age(group.date)).textStyle(TextStyle.callout).monospacedDigit().foregroundStyle(Color.themeFaint)
                .lineLimit(1).fixedSize()
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }

    @ViewBuilder private func recentFile(_ group: LocalChangeGroup, _ file: LocalChangeGroup.File) -> some View {
        let selected = model.picked == HistoryModel.recentID(group, file)
        let path = file.version.path
        let folder = (path as NSString).deletingLastPathComponent
        Button { model.pickRecent(group, file) } label: {
            HStack(spacing: Metric.iconGap) {
                FileIconView(url: URL(fileURLWithPath: path), isDirectory: false)
                Text((path as NSString).lastPathComponent).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1)
                    .layoutPriority(1)
                if !folder.isEmpty {
                    Text(folder).textStyle(TextStyle.mono).foregroundStyle(selected ? Color.themeText : .themeMuted)
                        .lineLimit(1).truncationMode(.head)
                }
                if let caption = file.version.caption {
                    Text(caption).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1).layoutPriority(-1)
                } else if file.previous == nil {
                    Text("first version kept").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1).layoutPriority(-1)
                }
                Spacer(minLength: 0)
            }
            .padding(.leading, Metric.sidebarInset + Self.firstColumn + Space.m)
            .padding(.trailing, Metric.sidebarInset)
            .frame(height: Metric.rowDense)
            .flatRow(selected: selected)
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button("Show This Change") { model.pickRecent(group, file) }
            Button("Compare Before with Current File") { model.recentAgainstNow(group, file) }.disabled(file.previous?.blob == nil)
            Button("Show History") { model.showFile?(path) }
            Divider()
            Button("Revert to This Version") { model.revert?(file.version) }.disabled(!file.version.canRevert)
            if let before = file.previous {
                Button("Revert to Before This Change") { model.revert?(before) }.disabled(!before.canRevert)
            }
        }
        .accessibilityLabel("\(path), \(group.title)" + (file.version.caption.map { ", \($0)" } ?? ""))
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction(named: "Show History") { model.showFile?(path) }
        .modifier(RevertAction(version: file.previous.flatMap { $0.canRevert ? $0 : nil }, revert: model.revert, name: "Revert to Before This Change"))
    }

    /// A bottom panel is short: one line, not a centred empty state.
    private func line(_ symbol: String, _ text: String) -> some View {
        HStack(spacing: Space.m) {
            Icon(symbol).foregroundStyle(Color.themeMuted)
            Text(text).textStyle(TextStyle.body).foregroundStyle(Color.themeMuted)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(minHeight: Metric.row)
    }
}

/// Who made a local version, as a small mark: Claude's sparkle in the accent, a person for you (a save, a replace, a
/// revert), a document coming in for a change from outside. The "before" of a change is drawn faint.
struct LocalMark: View {
    let version: LocalVersion

    var body: some View {
        Image(systemName: Self.symbol(version.kind))
            .font(.system(size: IconSize.small, weight: .semibold))
            .foregroundStyle(version.before ? Color.themeFaint : version.kind == .claude ? .themeAccent : .themeMuted)
            .frame(width: IconSize.box, height: IconSize.box)
            .accessibilityHidden(true)
    }

    static func symbol(_ kind: LocalVersion.Kind) -> String {
        switch kind {
        case .saved: return "person"
        case .claude: return "sparkle"
        case .outside: return "arrow.down.doc"
        case .replace: return "arrow.left.arrow.right"
        case .rename: return "pencil"
        case .revert: return "arrow.uturn.backward"
        }
    }
}

/// "Revert to This Version" (or another name) as an accessibility action, when there is a version to put back.
private struct RevertAction: ViewModifier {
    let version: LocalVersion?
    let revert: ((LocalVersion) -> Void)?
    var name = "Revert to This Version"

    func body(content: Content) -> some View {
        if let version, let revert {
            content.accessibilityAction(named: name) { revert(version) }
        } else {
            content
        }
    }
}
