import SwiftUI

struct SidebarView: View {
    @ObservedObject var store: WorkspaceStore
    /// Per-repo activity dots: repo id → waiting for you (true) or working (false).
    @ObservedObject var activity: ActivityModel
    @ObservedObject var files: FilesModel
    var run: (String, [String], URL) -> Void

    var body: some View {
        Group {
            if store.root == nil {
                VStack(spacing: 10) {
                    Spacer()
                    Text("No workspace").foregroundStyle(Color.themeText)
                    Text("Choose the folder that holds your repos.")
                        .font(.callout)
                        .foregroundStyle(Color.themeMuted)
                        .multilineTextAlignment(.center)
                    Button("Open Workspace…") {
                        NSApp.sendAction(#selector(AppDelegate.openWorkspace(_:)), to: nil, from: nil)
                    }
                    Spacer()
                }
                .padding(20)
                .frame(maxWidth: .infinity)
            } else {
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: 14) {
                        tab("Repos", .repos)
                        tab("Files", .files)
                        Spacer()
                    }
                    .padding(.horizontal, 14)
                    .frame(height: 30)

                    switch store.mode {
                    case .repos:
                        repoList
                    case .files:
                        if let repo = store.activeRepo {
                            ChangesList(files: files)
                            FilesPane(repo: repo, files: files, run: run)
                        } else {
                            Text("Choose a repo first")
                                .foregroundStyle(Color.themeMuted)
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                        }
                    }
                }
            }
        }
        .background(Color.themeSide)
        .tint(.themeAccent)
    }

    private func tab(_ title: String, _ mode: WorkspaceStore.SidebarMode) -> some View {
        Button { store.mode = mode } label: {
            Text(title.uppercased())
                .font(.system(size: 11, weight: .semibold))
                .kerning(0.4)
                .foregroundStyle(store.mode == mode ? Color.themeText : Color.themeFaint)
        }
        .buttonStyle(.plain)
    }

    private var repoList: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if store.home != nil {
                    SidebarRow(selected: store.selectedID == WorkspaceStore.homeScreenID) { store.selectedID = WorkspaceStore.homeScreenID } content: {
                        Image(systemName: "house").frame(width: 16).foregroundStyle(Color.themeMuted)
                        Text("Home")
                    }
                }
                SidebarRow(selected: store.showingCatchUp) { store.selectedID = WorkspaceStore.catchUpID } content: {
                    Image(systemName: "sun.horizon").frame(width: 16).foregroundStyle(Color.themeMuted)
                    Text("Catch-up")
                    Spacer(minLength: Space.xs)
                    // The only place the needs-you count shows outside catch-up itself.
                    CountBadge(count: activity.catchUpCount, tone: .attention)
                        .accessibilityLabel(activity.catchUpCount == 1 ? "1 thing needs you" : "\(activity.catchUpCount) things need you")
                }
                SidebarRow(selected: store.selectedID == WorkspaceStore.teamID) { store.selectedID = WorkspaceStore.teamID } content: {
                    Image(systemName: "person.2").frame(width: 16).foregroundStyle(Color.themeMuted)
                    Text("Team")
                }
                SidebarRow(selected: store.showingPullRequests) { store.selectedID = WorkspaceStore.pullRequestsID } content: {
                    Image(systemName: "arrow.triangle.pull").frame(width: 16).foregroundStyle(Color.themeMuted)
                    Text("Pull requests")
                }

                SidebarHeader(store.root?.lastPathComponent ?? "Repos").padding(.top, 8)

                ForEach(store.repos.sorted { ($0.id == store.home?.id ? 0 : 1) < ($1.id == store.home?.id ? 0 : 1) }) { repo in
                    RepoSidebarRow(
                        repo: repo, workspace: store, isHome: repo.id == store.home?.id, selected: store.selectedID == repo.id,
                        state: activity.states[repo.id]?.state ?? .idle, claudeRunning: activity.repos[repo.id] != nil
                    ) { store.selectedID = repo.id }
                    .contextMenu { Button("Health") { MainWindowController.owning(workspace: store)?.showHealth(of: repo) } }
                }
            }
            .padding(.bottom, 8)
        }
    }
}

/// An uppercase section title, like an editor's explorer header.
struct SidebarHeader: View {
    let title: String
    init(_ title: String) { self.title = title }

    var body: some View {
        Text(title.uppercased())
            .font(.system(size: 11, weight: .bold))
            .kerning(0.3)
            .foregroundStyle(Color.themeText)
            .lineLimit(1)
            .padding(.horizontal, 14)
            .frame(height: 24, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A flat, full-width row with a grey selection, as in a code editor's file list.
struct SidebarRow<Content: View>: View {
    let selected: Bool
    let action: () -> Void
    @ViewBuilder var content: Content
    @State private var hovering = false

    var body: some View {
        HStack(spacing: 6) { content }
            .font(.system(size: 13))
            .foregroundStyle(selected ? Color(nsColor: Theme.strong) : Color.themeText)
            .padding(.horizontal, 14)
            .frame(height: 24)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(selected ? Color.themeSelection : hovering ? Color.themeSelection.opacity(0.45) : Color.clear)
            .contentShape(Rectangle())
            .onTapGesture(perform: action)
            .onHover { hovering = $0 }
    }
}

/// A repo row: its name, Claude's state there as a small mark, and the state's one line underneath while it matters
/// ("Asks: Which database?", "Wants to run npm run build", "Finished: …"). The accent is only for what needs you.
struct RepoSidebarRow: View {
    let repo: Repo
    let workspace: WorkspaceStore
    let isHome: Bool
    let selected: Bool
    let state: NeedsYou.State
    let claudeRunning: Bool
    let action: () -> Void
    @State private var hovering = false

    /// Idle and stopped say nothing; the rest say why in one line.
    private var line: String? {
        switch state {
        case .idle, .stopped: return nil
        case .working, .waiting, .failed, .ready: return state.line
        }
    }

    private var label: String { line.map { "\(repo.name), \($0)" } ?? repo.name }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: Metric.iconGap) {
                // One element for VoiceOver and scripts/press.swift: "demo, Asks: Which database?". The secret mark
                // stays its own button.
                HStack(spacing: Metric.iconGap) {
                    if isHome {
                        Image(systemName: "house")
                            .font(.system(size: IconSize.small))
                            .foregroundStyle(Color.themeMuted)
                            .help("Home repo: its house rules go to every session")
                    }
                    Text(repo.name).lineLimit(1)
                    mark
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(label)
                .accessibilityAddTraits(.isButton)
                .accessibilityAction { action() }
                SecretMark(repo: repo, workspace: workspace, claudeRunning: claudeRunning)
                Spacer(minLength: Space.xs)
                if let branch = repo.branch {
                    Text(branch)
                        .textStyle(TextStyle.mono)
                        .foregroundStyle(Color.themeFaint)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .frame(maxWidth: SidebarRowHeight.branchWidth, alignment: .trailing)
                }
            }
            .frame(minHeight: SidebarRowHeight.line)
            if let line {
                Text(line)
                    .textStyle(TextStyle.caption)
                    .foregroundStyle(selected ? Color.themeText : Color.themeMuted)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .padding(.bottom, Space.xs)
                    .accessibilityHidden(true) // read as part of the row's label
            }
        }
        .font(.token(TextStyle.body))
        .foregroundStyle(selected ? Color.themeStrong : Color.themeText)
        .padding(.horizontal, SidebarRowHeight.inset)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(selected ? Color.themeSelection : hovering ? Color.themeSelection.opacity(0.45) : Color.clear)
        .contentShape(Rectangle())
        .onTapGesture(perform: action)
        .onHover { hovering = $0 }
        .help(line ?? "")
    }

    /// Waiting: the accent dot that pulses. Working: the quiet arc. An unread result: a small dot in `text`.
    /// A failed turn: a red mark (a circle, so it is not mistaken for the secret triangle).
    @ViewBuilder private var mark: some View {
        switch state {
        case .waiting: StatusDot(state: .waiting)
        case .working: StatusDot(state: .working)
        case .ready: StatusDot(state: .review)
        case .failed:
            Image(systemName: "xmark.circle.fill")
                .font(.system(size: IconSize.small))
                .foregroundStyle(Color.themeRemoved)
        case .idle, .stopped: EmptyView()
        }
    }
}

/// The sizes `SidebarRow` uses, shared with the repo rows so both line up.
private enum SidebarRowHeight {
    static let line: CGFloat = 24
    static let inset: CGFloat = 14
    static let branchWidth: CGFloat = 96
}

final class ActivityModel: ObservableObject {
    /// Repo id -> a turn is running there: waiting for you (true) or working (false). Panes that hold back while
    /// Claude works read this.
    @Published var repos: [Repo.ID: Bool] = [:]
    /// Repo id -> the most urgent conversation state there; repos where every conversation is idle are absent.
    @Published var states: [Repo.ID: NeedsYou.Entry] = [:]
    /// Every conversation's state, by conversation id order.
    @Published var conversations: [NeedsYou.Entry] = []
    /// How many things catch-up lists under Needs you: the sidebar's Catch-up count.
    @Published var catchUpCount = 0
}
