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

/// The Home screen without a home repo: what one is for, and two ways to get one.
struct HomeSetupView: View {
    @ObservedObject var workspace: WorkspaceStore
    @State private var problem: String?
    @State private var working = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Image(systemName: "house").font(.system(size: IconSize.empty)).foregroundStyle(Color.themeMuted).accessibilityHidden(true)
            Text("Set up a home repo")
                .textStyle(TextStyle.title1)
                .foregroundStyle(Color.themeStrong)
                .accessibilityAddTraits(.isHeader)
                .padding(.top, Space.m)
            Text("One repo for what's yours rather than a project's: rules every session follows, notes per project, shared skills and the lessons you choose to keep. It's an ordinary git repo, so you can share it with your team.")
                .textStyle(TextStyle.body)
                .foregroundStyle(Color.themeMuted)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, Space.s)
            HStack(spacing: Space.m) {
                Button("Create home repo") { create() }
                    .buttonStyle(.flat(.primary))
                    .disabled(working || workspace.root == nil)
                    .help(workspace.root.map { "Creates \($0.lastPathComponent)/home with house-rules.md, projects, skills and a lessons file, and commits them" } ?? "")
                Menu {
                    ForEach(workspace.repos) { repo in
                        Button(repo.name) { workspace.useAsHome(repo) }
                    }
                } label: {
                    Text("Use an existing repo…")
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .buttonStyle(.flat(.secondary))
                .disabled(workspace.repos.isEmpty)
                .accessibilityLabel("Use an existing repo…")
            }
            .padding(.top, Space.xl)
            if let problem {
                Text(problem)
                    .textStyle(TextStyle.callout)
                    .foregroundStyle(Color.themeMuted)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
                    .padding(.top, Space.m)
            }
        }
        .frame(maxWidth: Metric.welcomeWidth, alignment: .leading)
    }

    private func create() {
        guard let root = workspace.root else { return }
        working = true
        problem = nil
        Task.detached(priority: .userInitiated) {
            let outcome = HomeSetup.create(in: root)
            await MainActor.run {
                working = false
                switch outcome {
                case .created(let home):
                    workspace.adoptHome(at: home)
                case .createdWithoutCommit(let home, let reason):
                    workspace.adoptHome(at: home)
                    problem = "The files are there, but git couldn't commit them: \(reason)"
                case .refused(let reason):
                    problem = "Nothing was created: \(reason)"
                }
            }
        }
    }
}
