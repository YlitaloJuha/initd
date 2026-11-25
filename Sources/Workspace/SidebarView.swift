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
                            HStack(spacing: 0) {
                                SidebarHeader(repo.name)
                                IgnoredFilesToggle()
                            }
                            FilesView(repo: repo, files: files, run: run)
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
                    SidebarRow(selected: store.selectedID == repo.id) { store.selectedID = repo.id } content: {
                        if repo.id == store.home?.id {
                            Image(systemName: "house")
                                .font(.system(size: 11))
                                .foregroundStyle(Color.themeMuted)
                                .help("Home repo: its house rules go to every session")
                        }
                        Text(repo.name).lineLimit(1)
                        SecretMark(repo: repo, workspace: store, claudeRunning: activity.repos[repo.id] != nil)
                        if let waiting = activity.repos[repo.id] {
                            Circle()
                                .strokeBorder(Color.themeAccent, lineWidth: waiting ? 1.5 : 0)
                                .background(Circle().fill(waiting ? Color.clear : Color.themeAccent))
                                .frame(width: 7, height: 7)
                                .help(waiting ? "Waiting for you" : "Claude is working")
                        }
                        Spacer(minLength: 4)
                        if let branch = repo.branch {
                            Text(branch)
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundStyle(Color.themeFaint)
                                .lineLimit(1)
                                .truncationMode(.middle)
                                .frame(maxWidth: 96, alignment: .trailing)
                        }
                    }
                    .contextMenu { Button("Health") { MainWindowController.owning(workspace: store)?.showHealth(of: repo) } }
                }
            }
            .padding(.bottom, 8)
        }
    }
}

/// Shows or hides the folders the file list normally skips (.git, node_modules, virtual environments, build output).
struct IgnoredFilesToggle: View {
    @AppStorage("showIgnoredFiles") private var showAll = false

    var body: some View {
        Button { showAll.toggle() } label: {
            Image(systemName: showAll ? "eye" : "eye.slash")
                .font(.system(size: 11))
                .foregroundStyle(showAll ? Color.themeText : Color.themeFaint)
                .frame(width: 24, height: 24)
        }
        .buttonStyle(.plain)
        .padding(.trailing, 8)
        .help(showAll ? "Showing everything. Click to hide .git, node_modules, virtual environments and build folders." : "Hiding .git, node_modules, virtual environments and build folders. Click to show them.")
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

final class ActivityModel: ObservableObject {
    @Published var repos: [Repo.ID: Bool] = [:]
}
