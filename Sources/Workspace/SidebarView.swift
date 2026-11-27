import SwiftUI

/// The left tool window: Project (the repo's scripts and tree), Commit (its changes) or Sessions (the screens above
/// every repo, then the repo's sessions). Which one shows is `store.mode`; the repo is picked in the toolbar.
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
                    ToolHeader(Self.title(store.mode))
                    switch store.mode {
                    case .repos:
                        sessionList
                    case .branches:
                        BranchesPanel(store: store)
                    case .pullRequests:
                        PullRequestsPanel(store: store)
                    case .files, .changes:
                        // The session's own worktree when it has one, else the repo's folder.
                        if let repo = store.activeWorkingCopy {
                            if store.mode == .changes {
                                ChangesList(files: files) // scrolls its file list itself; the message stays at the foot
                            } else {
                                ScriptsList(runs: runs)
                                FilesPane(repo: repo, files: files, run: run)
                            }
                        } else {
                            Text("Choose a repo first")
                                .foregroundStyle(Color.themeMuted)
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                        }
                    }
                }
                .frame(maxHeight: .infinity, alignment: .top)
            }
        }
        .background(Color.themeSide)
        .tint(.themeAccent)
    }

    /// The tool window's name, as its strip button has it.
    static func title(_ mode: WorkspaceStore.SidebarMode) -> String {
        switch mode {
        case .files: return ToolWindow.files.title
        case .changes: return ToolWindow.changes.title
        case .repos: return ToolWindow.sessions.title
        case .branches: return ToolWindow.branches.title
        case .pullRequests: return ToolWindow.pullRequests.title
        }
    }

    private var sessionList: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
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

/// A flat, full-width row for a screen (Pull requests) or a choice in a list.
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
}
