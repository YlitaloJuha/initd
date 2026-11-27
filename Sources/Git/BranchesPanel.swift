import SwiftUI

/// The Branches tool window: the repo's branches and worktrees, JetBrains style. A placeholder until it is built.
struct BranchesPanel: View {
    @ObservedObject var store: WorkspaceStore

    var body: some View {
        Text("Branches are on their way.")
            .textStyle(TextStyle.callout)
            .foregroundStyle(Color.themeFaint)
            .padding(.horizontal, Metric.sidebarInset)
            .padding(.top, Space.m)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}
