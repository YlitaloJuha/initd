import SwiftUI
import AppKit

/// What the main area shows before there is anything to show: the first launch with no folder chosen, or a folder
/// with no repos in it. Otherwise it shows `content`.
struct WorkspaceGate<Content: View>: View {
    @ObservedObject var workspace: WorkspaceStore
    @ViewBuilder var content: Content

    var body: some View {
        switch workspace.state {
        case .noWorkspace:
            FirstLaunchView()
        case .noRepos(let folder):
            EmptyState(
                symbol: "folder",
                title: "No repos in \(folder)",
                detail: "initd lists folders that contain a .git folder, up to two folders down.",
                action: .init(title: "Choose Another Folder…", keys: "⌘O") { WorkspaceGate.chooseFolder() }
            )
            .background(Color.themeBackground)
        case .scanning, .ready:
            content
        }
    }

    static func chooseFolder() {
        NSApp.sendAction(#selector(AppDelegate.openWorkspace(_:)), to: nil, from: nil)
    }
}

/// First launch: one thing to do (choose the folder that holds your repos) and what initd needs on this Mac. Not
/// modal, no tour.
struct FirstLaunchView: View {
    @ObservedObject private var requirements = RequirementsModel.shared

    var body: some View {
        GeometryReader { geometry in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    GlimView(state: .quiet, cell: GlimCell.empty)
                        .padding(.bottom, Space.x3)
                    Text("Choose the folder that holds your repos")
                        .textStyle(TextStyle.title1)
                        .foregroundStyle(Color.themeStrong)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityAddTraits(.isHeader)
                    Text("initd lists every git repo inside it, up to two folders down. Nothing is changed or uploaded.")
                        .textStyle(TextStyle.body)
                        .foregroundStyle(Color.themeMuted)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, Space.s)
                    // The shortcut sits beside the button: a keycap on the accent fill can't be read.
                    HStack(spacing: Space.m) {
                        Button("Choose Folder…") { WorkspaceGate<EmptyView>.chooseFolder() }
                            .buttonStyle(.flat(.primary))
                        Kbd("⌘O")
                    }
                    .padding(.top, Space.xl)

                    requirementList.padding(.top, Space.x4)
                }
                .frame(maxWidth: Metric.welcomeWidth, alignment: .leading)
                .padding(.horizontal, Metric.readingMinSide)
                .padding(.top, geometry.size.height * 0.2)
                .frame(maxWidth: .infinity)
            }
            .scrollIndicators(.never)
        }
        .background(Color.themeBackground)
        .onAppear { requirements.checkOnce() }
    }

    private var requirementList: some View {
        VStack(alignment: .leading, spacing: Space.m) {
            HStack(spacing: 0) {
                SectionHeader("What initd uses", inset: 0)
                if Requirements.Tool.allCases.contains(where: { !requirements.state($0).isReady && requirements.state($0) != .checking }) {
                    CheckAgainButton { requirements.check() }
                }
            }
            Hairline()
            ForEach(Requirements.Tool.allCases, id: \.self) { tool in
                RequirementRow(tool: tool, state: requirements.state(tool))
            }
        }
    }
}
