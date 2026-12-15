import SwiftUI
import AppKit

/// First launch is the only empty state that sits over the editor.
struct WorkspaceGate<Content: View>: View {
    @ObservedObject var workspace: WorkspaceStore
    @ViewBuilder var content: Content

    var body: some View {
        switch workspace.state {
        case .noWorkspace:
            FirstLaunchView()
        case .scanning, .ready:
            content
        }
    }

    static func chooseFolder() {
        NSApp.sendAction(#selector(AppDelegate.openWorkspace(_:)), to: nil, from: nil)
    }
}

/// Open a file or choose the session directory. CLI setup belongs in Chat.
struct FirstLaunchView: View {

    var body: some View {
        GeometryReader { geometry in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    Text("Open a file or folder")
                        .textStyle(TextStyle.title1)
                        .foregroundStyle(Color.themeStrong)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityAddTraits(.isHeader)
                    Text("Work across a folder and its repositories, or open a single text file.")
                        .textStyle(TextStyle.body)
                        .foregroundStyle(Color.themeMuted)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, Space.s)
                    // The shortcut sits beside the button: a keycap on the accent fill can't be read.
                    HStack(spacing: Space.m) {
                        Button("Open…") { WorkspaceGate<EmptyView>.chooseFolder() }
                            .buttonStyle(.flat(.primary))
                        Kbd("⌘O")
                    }
                    .padding(.top, Space.xl)
                }
                .frame(maxWidth: Metric.welcomeWidth, alignment: .leading)
                .padding(.horizontal, Metric.readingMinSide)
                .padding(.top, geometry.size.height * 0.2)
                .frame(maxWidth: .infinity)
            }
            .scrollIndicators(.never)
        }
        .background(Color.themeBackground)
    }

}
