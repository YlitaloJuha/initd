import SwiftUI

/// The Pull Requests tool window, JetBrains style: the list, then a pull request's details; its diffs and timeline
/// open in the editor. A placeholder until it is built: for now it opens the pull request screen.
struct PullRequestsPanel: View {
    @ObservedObject var store: WorkspaceStore

    var body: some View {
        VStack(alignment: .leading, spacing: Space.s) {
            Text("The pull request list is on its way.")
                .textStyle(TextStyle.callout)
                .foregroundStyle(Color.themeFaint)
            Button("Open the pull request screen") { store.selectedID = WorkspaceStore.pullRequestsID }
                .buttonStyle(.flat(.secondary, .compact))
        }
        .padding(.horizontal, Metric.sidebarInset)
        .padding(.top, Space.m)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}
