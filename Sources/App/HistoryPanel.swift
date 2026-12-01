import SwiftUI

/// The History tool window's state: one file's commits (`FileLog`), newest first, with its uncommitted changes on top
/// when it has any. A click opens that commit's change to the file; ⌘-click a second row and the two are compared.
final class HistoryModel: ObservableObject {
    /// A row: the file's uncommitted changes, or a commit.
    enum Row: Equatable, Identifiable {
        case uncommitted
        case commit(FileLog.Revision)
        var id: String {
            switch self {
            case .uncommitted: return "now"
            case .commit(let revision): return revision.hash
            }
        }
    }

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

    /// Opens a diff in the editor (the window controller's).
    var open: ((DiffSubject) -> Void)?
    /// The header's Refresh.
    var reload: (() -> Void)?

    var revisions: [FileLog.Revision] {
        rows.compactMap { if case .commit(let revision) = $0 { return revision } else { return nil } }
    }

    func begin(_ path: String) {
        if path != self.path {
            rows = []
            picked = nil
            comparing = nil
        }
        self.path = path
        loading = true
        failed = false
    }

    func finish(_ revisions: [FileLog.Revision]?, uncommitted: Bool) {
        loading = false
        guard let revisions else {
            failed = true
            rows = []
            return
        }
        rows = (uncommitted ? [.uncommitted] : []) + revisions.map(Row.commit)
        truncated = revisions.count >= FileLog.limit
        if let picked, !rows.contains(where: { $0.id == picked }) { self.picked = nil }
        if let comparing, !rows.contains(where: { $0.id == comparing }) { self.comparing = nil }
    }

    /// A click: the row's own change.
    func pick(_ row: Row) {
        guard let path else { return }
        picked = row.id
        comparing = nil
        switch row {
        case .uncommitted: open?(DiffSubject(.workingTree, file: path))
        case .commit(let revision): open?(FileLog.change(revision))
        }
    }

    /// ⌘-click: this row against the one picked before it. With nothing picked yet it is just a click.
    func compare(with row: Row) {
        guard let path, let picked, picked != row.id, let first = rows.first(where: { $0.id == picked }) else {
            pick(row)
            return
        }
        comparing = row.id
        switch (first, row) {
        case (.commit(let a), .commit(let b)): open?(FileLog.compare(a, b, in: revisions))
        case (.commit(let a), .uncommitted), (.uncommitted, .commit(let a)): open?(FileLog.compareWithCurrent(a, currentPath: path))
        default: break
        }
    }

    /// The row's menu: a commit against the file as it is now.
    func compareWithCurrent(_ revision: FileLog.Revision) {
        guard let path else { return }
        picked = revision.hash
        comparing = "now"
        open?(FileLog.compareWithCurrent(revision, currentPath: path))
    }

    /// Up and down from the keyboard, as a list does.
    func step(_ by: Int) {
        guard !rows.isEmpty else { return }
        let at = picked.flatMap { id in rows.firstIndex { $0.id == id } }
        let next = at.map { $0 + by } ?? (by > 0 ? 0 : rows.count - 1)
        guard rows.indices.contains(next) else { return }
        pick(rows[next])
    }

    /// The list as text, for launch actions: one line a row, › on the picked one and + on the compared one.
    func reportText() -> String {
        guard let path else { return "nothing\n" }
        var out = ["history of \(path): \(revisions.count) commits" + (rows.first == .uncommitted ? ", uncommitted changes" : "")
                   + (loading ? " (loading)" : "") + (failed ? " (failed)" : "")]
        for row in rows {
            let mark = row.id == picked ? "› " : row.id == comparing ? "+ " : "  "
            switch row {
            case .uncommitted: out.append(mark + "uncommitted changes")
            case .commit(let r):
                out.append(mark + "\(r.short) \(r.author): \(r.subject)" + (r.oldPath.map { " (renamed from \($0))" } ?? "")
                           + (r.path != path && r.oldPath == nil ? " [as \(r.path)]" : ""))
            }
        }
        return out.joined(separator: "\n") + "\n"
    }
}

/// History, below the conversation: one file's commits, JetBrains' Show History. The newest first, each with its
/// subject, author, age and hash; the file's uncommitted changes on top. A click shows the commit's change to the
/// file, ⌘-click a second row to compare the two, and a row's menu compares it with the file as it is now.
struct HistoryPanel: View {
    @ObservedObject var model: HistoryModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ToolHeader(title: "History") {
                if model.path != nil {
                    HeaderAction(symbol: "arrow.clockwise", label: "Refresh the history") { model.reload?() }
                }
            }
            content
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color.themeSide)
    }

    @ViewBuilder private var content: some View {
        if let path = model.path {
            summary(path)
            if model.failed {
                line("exclamationmark.triangle", "git couldn't read this file's history.")
            } else if model.rows.isEmpty {
                line("clock", model.loading ? "Reading the history…" : "No commits have changed this file yet.")
            } else {
                list
            }
        } else {
            line("clock.arrow.circlepath", "Right-click a file and choose Show History to see the commits that changed it.")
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
            Text("⌘-click a second row to compare").textStyle(TextStyle.caption).foregroundStyle(Color.themeFaint).lineLimit(1)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
        .accessibilityElement(children: .combine)
    }

    static func counted(_ model: HistoryModel) -> String {
        let count = model.revisions.count
        let commits = count == 1 ? "1 commit" : "\(count.formatted()) commits"
        return model.truncated ? "the last \(commits)" : commits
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
                        .frame(width: Metric.lineNumberColumn + Space.xl, alignment: .leading)
                    Text(revision.subject).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1).truncationMode(.tail)
                    if let old = revision.oldPath {
                        Text("renamed from \((old as NSString).lastPathComponent)").textStyle(TextStyle.caption)
                            .foregroundStyle(Color.themeMuted).lineLimit(1).fixedSize()
                    } else if revision.change == "A" {
                        Text("added").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize()
                    } else if revision.change == "D" {
                        Text("deleted").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize()
                    }
                    Spacer(minLength: Space.m)
                    Text(revision.author).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(1).fixedSize()
                    Text(SessionTree.age(revision.date)).textStyle(TextStyle.callout).monospacedDigit().foregroundStyle(Color.themeFaint)
                        .lineLimit(1).fixedSize()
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
    }

    @ViewBuilder private func menu(_ row: HistoryModel.Row) -> some View {
        Button("Show Changes") { model.pick(row) }
        if case .commit(let revision) = row {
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
        }
    }

    static func label(_ row: HistoryModel.Row) -> String {
        switch row {
        case .uncommitted: return "Uncommitted changes"
        case .commit(let r): return "Commit \(r.short) by \(r.author), \(SessionTree.age(r.date)): \(r.subject)"
        }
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
