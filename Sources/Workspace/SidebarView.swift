import SwiftUI

/// Files follows the session folder. Git panels follow the selected working copy.
struct SidebarView: View {
    @ObservedObject var store: WorkspaceStore
    @ObservedObject var files: FilesModel
    let runs: RunManager
    var run: (String, [String], URL) -> Void

    var body: some View {
        Group {
            if store.root == nil {
                // The main area says what to do; the sidebar only says where the repos will appear.
                Text("Open a folder to browse its files.")
                    .textStyle(TextStyle.callout)
                    .foregroundStyle(Color.themeFaint)
                    .padding(.horizontal, Metric.sidebarInset)
                    .padding(.top, Space.x3)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            } else {
                VStack(alignment: .leading, spacing: 0) {
                    // Agent Sessions and Find in Files have buttons in their headers, so they draw their own.
                    if store.mode != .sessions, store.mode != .findInFiles, store.mode != .files { ToolHeader(Self.title(store.mode)) }
                    switch store.mode {
                    case .sessions:
                        SessionsPanel(store: store)
                    case .findInFiles:
                        FindInFilesPanel(store: store)
                    case .branches:
                        BranchesPanel(store: store)
                    case .pullRequests:
                        PullRequestsPanel(store: store)
                    case .files:
                        if let folder = store.editorFolder {
                            ScriptsList(runs: runs)
                            FilesPane(repo: folder, files: files, run: run)
                        }
                    case .changes:
                        if let repo = store.activeWorkingCopy, files.repo?.id == repo.id {
                            ChangesList(files: files)
                        } else {
                            Text("Open a file in a Git repository to see changes.")
                                .foregroundStyle(Color.themeMuted)
                                .padding(.horizontal, Metric.sidebarInset)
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
        case .sessions: return ToolWindow.sessions.title
        case .files: return ToolWindow.files.title
        case .changes: return ToolWindow.changes.title
        case .branches: return ToolWindow.branches.title
        case .pullRequests: return ToolWindow.pullRequests.title
        case .findInFiles: return ToolWindow.findInFiles.title
        }
    }
}

/// A flat, full-width row for a choice in a list (the settings' panes).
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
