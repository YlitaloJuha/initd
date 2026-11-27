import SwiftUI

/// The sidebar: Sessions (the screens above every repo, then the sessions of the repo picked at the bottom) or Files
/// (the picked repo's changes, scripts and tree). The repo picker sits at the foot of both.
struct SidebarView: View {
    @ObservedObject var store: WorkspaceStore
    /// Per-repo and per-session states: what needs you, what works.
    @ObservedObject var activity: ActivityModel
    @ObservedObject var files: FilesModel
    let sessions: SessionIndex
    let actions: SidebarActions
    let runs: RunManager
    var run: (String, [String], URL) -> Void

    var body: some View {
        Group {
            if store.root == nil {
                // The main area says what to do; the sidebar only says where the repos will appear.
                Text("Your repos appear here.")
                    .textStyle(TextStyle.callout)
                    .foregroundStyle(Color.themeFaint)
                    .padding(.horizontal, Metric.sidebarInset)
                    .padding(.top, Space.x3)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            } else {
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: Space.l) {
                        tab("Sessions", .repos).tip("Sessions", action: #selector(MainWindowController.showRepos(_:)))
                        tab("Files", .files).tip("Files", action: #selector(MainWindowController.focusFileTree(_:)))
                        Spacer()
                    }
                    .padding(.horizontal, Metric.sidebarInset)
                    .frame(height: Metric.tabStrip)

                    switch store.mode {
                    case .repos:
                        sessionList
                    case .files:
                        // The session's own worktree when it has one, else the repo's folder.
                        if let repo = store.activeWorkingCopy {
                            ChangesList(files: files)
                            ScriptsList(runs: runs)
                            FilesPane(repo: repo, files: files, run: run)
                        } else {
                            Text("Choose a repo first")
                                .foregroundStyle(Color.themeMuted)
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                        }
                    }
                    Hairline()
                    RepoPicker(store: store, activity: activity, actions: actions)
                }
            }
        }
        .background(Color.themeSide)
        .tint(.themeAccent)
    }

    private func tab(_ title: String, _ mode: WorkspaceStore.SidebarMode) -> some View {
        Button { store.mode = mode } label: {
            Text(title)
                .textStyle(TextStyle.label)
                .foregroundStyle(store.mode == mode ? Color.themeText : Color.themeFaint)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(store.mode == mode ? .isSelected : [])
    }

    private var sessionList: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                // Always shown: without a home repo, Home is where you set one up.
                SidebarRow(selected: store.selectedID == WorkspaceStore.homeScreenID) { store.selectedID = WorkspaceStore.homeScreenID } content: {
                    Icon("house").foregroundStyle(Color.themeMuted)
                    Text("Home")
                }
                .tip("Home", action: #selector(MainWindowController.showHomeScreen(_:)))
                SidebarRow(selected: store.showingCatchUp) { store.selectedID = WorkspaceStore.catchUpID } content: {
                    Icon("sun.horizon").foregroundStyle(Color.themeMuted)
                    Text("Catch-up")
                    Spacer(minLength: Space.xs)
                    // The only place the needs-you count shows outside catch-up itself.
                    CountBadge(count: activity.catchUpCount, tone: .attention)
                        .accessibilityLabel(activity.catchUpCount == 1 ? "1 thing needs you" : "\(activity.catchUpCount) things need you")
                }
                .tip("What happened while you were away", action: #selector(MainWindowController.showCatchUp(_:)))
                SidebarRow(selected: store.showingPullRequests) { store.selectedID = WorkspaceStore.pullRequestsID } content: {
                    Icon("arrow.triangle.pull").foregroundStyle(Color.themeMuted)
                    Text("Pull requests")
                }
                .tip("Pull requests that involve you", action: #selector(MainWindowController.showPullRequests(_:)))

                SessionList(sessions: sessions, activity: activity, repo: store.activeRepo, showingRepo: store.selected != nil, actions: actions)
                    .padding(.top, Space.m)
            }
            .padding(.bottom, Space.m)
        }
    }
}

/// A flat, full-width row for a screen (Home, Catch-up, Pull requests).
struct SidebarRow<Content: View>: View {
    let selected: Bool
    let action: () -> Void
    @ViewBuilder var content: Content

    var body: some View {
        HStack(spacing: Metric.iconGap) { content }
            .font(.token(TextStyle.body))
            .foregroundStyle(selected ? Color.themeStrong : Color.themeText)
            .padding(.horizontal, Metric.sidebarInset)
            .frame(height: Metric.row)
            .frame(maxWidth: .infinity, alignment: .leading)
            .flatRow(selected: selected)
            .onTapGesture(perform: action)
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { action() }
    }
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
