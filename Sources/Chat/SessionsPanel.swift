import AppKit
import SwiftUI

/// What the Agent Sessions tool window keeps while it is shown and hidden: which sessions are folded out, which
/// projects are folded away, the search. One per window, found by its workspace, so launch actions can set it too.
final class SessionTreeModel: ObservableObject {
    /// Sessions folded out to their changed files.
    @Published var unfolded: Set<String> = []
    /// Projects folded away.
    @Published var foldedProjects: Set<String> = []
    /// Projects whose put-aside sessions are folded out.
    @Published var asideOpen: Set<String> = []
    @Published var showsPutAside = true
    @Published var searching = false
    @Published var filter = ""
    /// The file row last clicked: "<session id>|<path>".
    @Published var selectedFile: String?
    /// Groups of other apps' sessions folded away: "<repo>|<origin>".
    @Published var observedFolded: Set<String> = []
    /// The observed session whose transcript is the editor's tab in front (`syncSessionTreeSelection`).
    @Published var selectedObserved: String?

    private static var models: [ObjectIdentifier: SessionTreeModel] = [:]

    static func of(_ store: WorkspaceStore) -> SessionTreeModel {
        if let model = models[ObjectIdentifier(store)] { return model }
        let model = SessionTreeModel()
        models[ObjectIdentifier(store)] = model
        return model
    }

    func toggle(_ key: String, in set: ReferenceWritableKeyPath<SessionTreeModel, Set<String>>) {
        if self[keyPath: set].contains(key) { self[keyPath: set].remove(key) } else { self[keyPath: set].insert(key) }
    }
}

/// The Agent Sessions tool window, JetBrains Air style: every session of the workspace grouped by project, the repo
/// in front first. A row shows the session's state (the mark its tab has), its title, the lines it changed, its cost
/// and how long ago it was used; it folds out to the files it changed, each opening the session's diff of it. A click
/// opens the session as a tab; its menu is the tab's. The order and the words are `SessionTree` (Sources/Core).
struct SessionsPanel: View {
    @ObservedObject var store: WorkspaceStore

    var body: some View {
        if let controller = MainWindowController.owning(workspace: store) {
            SessionsTree(model: .of(store), store: store, sessions: controller.chat.sessions, activity: controller.activity,
                         observed: .of(store), controller: controller)
        } else {
            Color.clear
        }
    }
}

private struct SessionsTree: View {
    @ObservedObject var model: SessionTreeModel
    @ObservedObject var store: WorkspaceStore
    @ObservedObject var sessions: SessionIndex
    @ObservedObject var activity: ActivityModel
    @ObservedObject var observed: ObservedSessionsModel
    let controller: MainWindowController

    var body: some View {
        let projects = SessionTree.projects(sessions.records, repos: store.sessionLocations.map { ($0.id, $0.name) }, selected: controller.chat.current?.target.repo.id,
                                            current: sessions.currentID, filter: model.searching ? model.filter : "",
                                            observed: observed.sessions)
        let states = Dictionary(activity.conversations.map { ($0.id, $0.state) }, uniquingKeysWith: { first, _ in first })
        VStack(alignment: .leading, spacing: 0) {
            header
            if model.searching { search }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if projects.isEmpty {
                        quiet(model.searching && !model.filter.trimmingCharacters(in: .whitespaces).isEmpty
                              ? "No session matches “\(model.filter.trimmingCharacters(in: .whitespaces))”."
                              : "No sessions yet. Start one with ⌘N.")
                    }
                    ForEach(projects, id: \.repo) { project in
                        projectRows(project, states: states)
                    }
                }
                .padding(.bottom, Space.m)
            }
        }
    }

    // MARK: Header

    private var header: some View {
        ToolHeader(title: ToolWindow.sessions.title) {
            HeaderAction(symbol: "magnifyingglass", label: model.searching ? "Stop searching sessions" : "Search sessions") {
                model.searching.toggle()
                if !model.searching { model.filter = "" }
            }
            HeaderMenu(symbol: "line.3.horizontal.decrease", label: "Filter sessions") {
                Toggle("Show Put-Aside Sessions", isOn: $model.showsPutAside)
                Button("Unfold All Sessions") { model.unfolded = Set(sessions.records.map(\.id)) }
                Button("Fold All Sessions") { model.unfolded = [] }
            }
            HeaderAction(symbol: "plus", label: "New session") { controller.presentNewSession() }
            // Add Project lives here rather than as a button of its own, so the header's name fits the usual width.
            HeaderMenu(symbol: "chevron.down", label: "New session, split off or add a project") {
                Button("New Session…") { controller.presentNewSession() }
                if let current = sessions.currentID.flatMap(sessions.record), !current.isEmpty, !current.isReadOnly {
                    Button("Split Off “\(current.displayTitle)”…") { controller.presentNewSession(parent: current) }
                }
                Divider()
                Button("Add Project…") { NSApp.sendAction(#selector(AppDelegate.openWorkspace(_:)), to: nil, from: nil) }
            }
        }
    }

    private var search: some View {
        HStack(spacing: Space.xs) {
            Icon("magnifyingglass").foregroundStyle(Color.themeMuted).accessibilityHidden(true)
            TextField("", text: $model.filter, prompt: Text("Search sessions").foregroundStyle(Color.themeFaint))
                .textFieldStyle(.plain)
                .textStyle(TextStyle.callout)
                .foregroundStyle(Color.themeText)
                .onExitCommand {
                    model.filter = ""
                    model.searching = false
                }
                .accessibilityLabel("Search sessions")
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
    }

    // MARK: Rows

    @ViewBuilder private func projectRows(_ project: SessionTree.Project, states: [String: NeedsYou.State]) -> some View {
        let open = model.searching || !model.foldedProjects.contains(project.repo)
        let count = project.sessions.count + project.observed.count
        BranchTreeRow(level: 0, chevron: open) {
            Icon("folder").foregroundStyle(Color.themeMuted).accessibilityHidden(true)
            Text(project.name).textStyle(TextStyle.body.weight(.semibold)).foregroundStyle(Color.themeStrong).lineLimit(1)
            Text(count == 1 ? "1 session" : "\(count) sessions").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1)
            Spacer(minLength: 0)
        }
        .contentShape(Rectangle())
        .onTapGesture { model.toggle(project.repo, in: \.foldedProjects) }
        .tip(TipText.sessionProject(project))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Project \(project.name), \(count == 1 ? "1 session" : "\(count) sessions")")
        .accessibilityValue(open ? "unfolded" : "folded")
        .accessibilityAddTraits([.isHeader, .isButton])
        .accessibilityAction { model.toggle(project.repo, in: \.foldedProjects) }
        if open {
            ForEach(project.sessions) { record in
                SessionRow(model: model, record: record, state: states[record.id] ?? .idle, level: 1,
                           selected: controller.main.overlay == nil && record.id == sessions.currentID,
                           open: { controller.selectSessionTab(record.id) },
                           menu: { controller.sessionTabMenu(record.id) },
                           parentTitle: record.parentID.flatMap { sessions.record($0)?.displayTitle })
                if model.unfolded.contains(record.id) { fileRows(record) }
            }
            if model.showsPutAside, !project.putAside.isEmpty { putAside(project) }
            ForEach(ObservedSessions.groups(project.observed), id: \.origin) { group in
                observedRows(project, origin: group.origin, sessions: group.sessions)
            }
        }
    }

    /// Other apps' sessions in the repo, one group per app: watched only, never resumed or written to.
    @ViewBuilder private func observedRows(_ project: SessionTree.Project, origin: ObservedSession.Origin, sessions: [ObservedSession]) -> some View {
        let key = project.repo + "|" + origin.rawValue
        let open = model.searching || !model.observedFolded.contains(key)
        BranchTreeRow(level: 1, chevron: open) {
            Icon(origin.symbol).foregroundStyle(Color.themeMuted).accessibilityHidden(true)
            Text(origin.title).textStyle(TextStyle.body).foregroundStyle(Color.themeMuted).lineLimit(1)
            Text("\(sessions.count)").textStyle(TextStyle.caption).monospacedDigit().foregroundStyle(Color.themeMuted)
            Spacer(minLength: 0)
        }
        .contentShape(Rectangle())
        .onTapGesture { model.toggle(key, in: \.observedFolded) }
        .tip(TipText.observedGroup(origin, count: sessions.count))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(origin.title) in \(project.name), \(sessions.count)")
        .accessibilityValue(open ? "unfolded" : "folded")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { model.toggle(key, in: \.observedFolded) }
        if open {
            ForEach(sessions) { session in
                ObservedRow(session: session, selected: model.selectedObserved == session.transcript && controller.main.overlay == nil) {
                    controller.openObservedTranscript(session)
                }
            }
        }
    }

    @ViewBuilder private func putAside(_ project: SessionTree.Project) -> some View {
        let open = model.searching || model.asideOpen.contains(project.repo)
        BranchTreeRow(level: 1, chevron: open) {
            Icon("archivebox").foregroundStyle(Color.themeMuted).accessibilityHidden(true)
            Text("Put aside").textStyle(TextStyle.body).foregroundStyle(Color.themeMuted).lineLimit(1)
            Text("\(project.putAside.count)").textStyle(TextStyle.caption).monospacedDigit().foregroundStyle(Color.themeMuted)
            Spacer(minLength: 0)
        }
        .contentShape(Rectangle())
        .onTapGesture { model.toggle(project.repo, in: \.asideOpen) }
        .tip(TipText.putAside(project.putAside.count))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Put aside in \(project.name), \(project.putAside.count)")
        .accessibilityValue(open ? "unfolded" : "folded")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { model.toggle(project.repo, in: \.asideOpen) }
        if open {
            ForEach(project.putAside) { record in
                SessionRow(model: model, record: record, state: .idle, level: 2, selected: false,
                           open: { controller.reopenSession(record) }, menu: { nil }, reopens: true)
                if model.unfolded.contains(record.id) { fileRows(record, level: 3) }
            }
        }
    }

    @ViewBuilder private func fileRows(_ record: SessionRecord, level: Int = 2) -> some View {
        let files = record.changes?.files ?? []
        if files.isEmpty {
            quiet("No files changed yet.", level: level)
        }
        ForEach(files, id: \.path) { file in
            let key = record.id + "|" + file.path
            SessionFileRow(file: file, level: level, selected: model.selectedFile == key) {
                model.selectedFile = key
                controller.openSessionDiff(file, of: record)
            }
        }
    }

    private func quiet(_ text: String, level: Int = 0) -> some View {
        BranchTreeRow(level: level) {
            Text(text).textStyle(TextStyle.callout).foregroundStyle(Color.themeFaint).lineLimit(2)
        }
    }
}

/// One session: its state's mark (or, while quiet, the icon its tab has), title, lines changed, cost and age.
/// A click opens it as a tab; the chevron folds out its files; the right-click menu is its tab's.
private struct SessionRow: View {
    @ObservedObject var model: SessionTreeModel
    let record: SessionRecord
    let state: NeedsYou.State
    let level: Int
    let selected: Bool
    let open: () -> Void
    let menu: () -> NSMenu?
    var reopens = false
    var parentTitle: String?

    var body: some View {
        let unfolded = model.unfolded.contains(record.id)
        let mark = SessionTabs.mark(state)
        // Two lines, so the title has the panel's width: the title, then its lines, cost and age.
        BranchTreeRow(level: level, chevron: unfolded, onChevron: { model.toggle(record.id, in: \.unfolded) }, height: Metric.rowTwoLine) {
            ZStack {
                if mark == .quiet {
                    Icon(SessionTabStrip.symbol(SessionTabs.kind(record))).foregroundStyle(Color.themeMuted)
                } else {
                    StateMark(state: mark)
                }
            }
            .frame(width: IconSize.activity, height: IconSize.activity)
            .frame(maxHeight: .infinity, alignment: .top)
            .padding(.top, Space.xs)
            .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 0) {
                Text(record.displayTitle)
                    .textStyle(TextStyle.body)
                    .foregroundStyle(reopens ? Color.themeMuted : selected ? Color.themeStrong : Color.themeText)
                    .lineLimit(1)
                    .truncationMode(.tail)
                HStack(spacing: Space.s) {
                    if let lines = SessionTree.lines(record) {
                        HStack(spacing: Space.xxs) {
                            Text(lines.added).foregroundStyle(Color.themeAdded)
                            Text(lines.removed).foregroundStyle(Color.themeRemoved)
                        }
                        .monospacedDigit()
                        .fixedSize()
                    }
                    if let cost = SessionTree.cost(record) {
                        Text(cost).monospacedDigit().foregroundStyle(Color.themeMuted).fixedSize()
                    }
                    Text(SessionTree.age(record.lastUsed)).foregroundStyle(Color.themeMuted).fixedSize()
                    // What it is doing or waiting for takes what room is left.
                    if !state.line.isEmpty {
                        Text(state.line).foregroundStyle(state.needsYou ? Color.themeAccent : Color.themeMuted).truncationMode(.tail)
                    }
                }
                .textStyle(TextStyle.caption)
                .lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .flatRow(selected: selected)
        .contentShape(Rectangle())
        .onTapGesture(perform: open)
        .contextMenu { MenuItems(menu: menu()) }
        .tip(TipText.session(record, state: state, parentTitle: parentTitle, reopens: reopens))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel((reopens ? "Reopen " : "") + SessionTree.label(record, state: state))
        .accessibilityValue(unfolded ? "unfolded" : "folded")
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { open() }
        .accessibilityAction(named: unfolded ? "Fold" : "Unfold") { model.toggle(record.id, in: \.unfolded) }
    }
}

/// Another app's session: a turning mark while Claude works in it (else the eye), its title, then where it works
/// and when it was last active. A click opens its transcript, read-only, in the editor.
private struct ObservedRow: View {
    let session: ObservedSession
    let selected: Bool
    let open: () -> Void

    var body: some View {
        BranchTreeRow(level: 2, height: Metric.rowTwoLine) {
            ZStack {
                if session.working {
                    StateMark(state: .working)
                } else {
                    Icon("eye").foregroundStyle(Color.themeMuted)
                }
            }
            .frame(width: IconSize.activity, height: IconSize.activity)
            .frame(maxHeight: .infinity, alignment: .top)
            .padding(.top, Space.xs)
            .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 0) {
                Text(session.title)
                    .textStyle(TextStyle.body)
                    .foregroundStyle(selected ? Color.themeStrong : Color.themeText)
                    .lineLimit(1)
                    .truncationMode(.tail)
                HStack(spacing: Space.s) {
                    Text(session.working ? "Working" : SessionTree.age(session.lastActivity)).foregroundStyle(Color.themeMuted).fixedSize()
                    if let place = ObservedSessions.place(session) {
                        Text(place).foregroundStyle(Color.themeMuted).truncationMode(.middle)
                    }
                }
                .textStyle(TextStyle.caption)
                .lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .flatRow(selected: selected)
        .contentShape(Rectangle())
        .onTapGesture(perform: open)
        .tip(TipText.observedSession(session))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(ObservedSessions.label(session))
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityHint("Opens its transcript, read-only")
        .accessibilityAction { open() }
    }
}

/// A `HeaderAction` that opens a menu: the same muted glyph in the same box, never the system's accent.
private struct HeaderMenu<Items: View>: View {
    let symbol: String
    let label: String
    @ViewBuilder var items: () -> Items
    @State private var hovering = false

    var body: some View {
        Menu(content: items) {
            Image(systemName: symbol)
                .font(.system(size: IconSize.glyph))
                .foregroundStyle(hovering ? Color.themeText : .themeMuted)
                .frame(width: Metric.headerAction, height: Metric.headerAction)
                .contentShape(Rectangle())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .fixedSize()
        .onHover { hovering = $0 }
        .tip(label)
        .accessibilityLabel(label)
    }
}

/// The tab's right-click menu (`MainWindowController.sessionTabMenu`), as SwiftUI items, so its actions live in one
/// place.
private struct MenuItems: View {
    let menu: NSMenu?

    var body: some View {
        ForEach(Array((menu?.items ?? []).enumerated()), id: \.offset) { _, item in
            if item.isSeparatorItem {
                Divider()
            } else {
                Button(item.title) {
                    guard let action = item.action else { return }
                    NSApp.sendAction(action, to: item.target, from: item)
                }
                .disabled(!item.isEnabled)
            }
        }
    }
}

/// A file the session changed: its name in its change's colour, its folder, its lines. A click opens the session's
/// diff of it in the editor.
private struct SessionFileRow: View {
    let file: TurnFile
    let level: Int
    let selected: Bool
    let open: () -> Void

    var body: some View {
        let name = (file.path as NSString).lastPathComponent
        let folder = (file.path as NSString).deletingLastPathComponent
        BranchTreeRow(level: level) {
            FileIconView(kind: FileKind.of(path: file.path, isDirectory: false))
            Text(name).textStyle(TextStyle.body).foregroundStyle(colour).lineLimit(1).truncationMode(.middle).layoutPriority(1)
            if !folder.isEmpty {
                Text(folder).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1).truncationMode(.head)
            }
            Spacer(minLength: Space.xs)
            if let added = file.added, let removed = file.removed {
                HStack(spacing: Space.xxs) {
                    Text("+\(added)").foregroundStyle(Color.themeAdded)
                    Text("−\(removed)").foregroundStyle(Color.themeRemoved)
                }
                .textStyle(TextStyle.caption)
                .monospacedDigit()
                .fixedSize()
            }
        }
        .flatRow(selected: selected)
        .contentShape(Rectangle())
        .onTapGesture(perform: open)
        .tip(TipText.sessionFile(file))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(file.path), \(changeName)")
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityHint("Opens the session's diff")
        .accessibilityAction { open() }
    }

    private var colour: Color {
        switch file.change {
        case .added: return Color.themeAdded
        case .deleted: return Color.themeRemoved
        case .modified: return Color.themeModified
        }
    }

    private var changeName: String {
        switch file.change {
        case .added: return "added"
        case .deleted: return "deleted"
        case .modified: return "modified"
        }
    }
}

/// The tab's state mark (`SessionStateMark`), in a SwiftUI row: the same drawing and motion, so the tree and the tabs
/// never disagree on how a state looks.
private struct StateMark: NSViewRepresentable {
    let state: Glim.State

    func makeNSView(context: Context) -> SessionStateMark {
        let view = SessionStateMark()
        view.state = state
        return view
    }

    func updateNSView(_ view: SessionStateMark, context: Context) {
        view.state = state
    }
}
