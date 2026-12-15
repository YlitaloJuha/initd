import SwiftUI

/// The tree in the sidebar. The same AppKit view is reused every time the Files tab shows, so it keeps its state.
struct FileTreeView: NSViewRepresentable {
    let repo: Repo
    let files: FilesModel
    let showAll: Bool
    var run: (String, [String], URL) -> Void

    func makeNSView(context: Context) -> NSScrollView {
        let tree = FileTreeController.shared(for: files)
        tree.run = run
        tree.show(repo, showAll: showAll)
        return tree.scrollView
    }

    func updateNSView(_ view: NSScrollView, context: Context) {
        let tree = FileTreeController.shared(for: files)
        tree.run = run
        tree.show(repo, showAll: showAll)
    }
}

/// The folder header and its tree.
struct FilesPane: View {
    let repo: Repo
    let files: FilesModel
    var run: (String, [String], URL) -> Void
    /// Off by default: .git, node_modules, virtual environments and build folders stay out of the way.
    @AppStorage("showIgnoredFiles") private var showAll = false
    @State private var hovering = false

    var body: some View {
        VStack(spacing: 0) {
            // `SectionHeader`'s look. Its actions fade by opacity, which takes them out of the accessibility tree,
            // so these fade by colour instead and stay reachable by VoiceOver and scripts while hidden.
            HStack(spacing: Space.s) {
                Text(repo.name).textStyle(TextStyle.label).foregroundStyle(Color.themeText).lineLimit(1)
                Spacer(minLength: Space.s)
                HStack(spacing: Space.xxs) {
                    HeaderIconButton(symbol: "arrow.up", label: "Open Parent Folder", visible: true) {
                        let parent = repo.url.deletingLastPathComponent()
                        if parent.path != repo.id { MainWindowController.owning(files)?.store.setRoot(parent) }
                    }
                    HeaderIconButton(symbol: "rectangle.compress.vertical", label: "Collapse All", visible: hovering) {
                        FileTreeController.shared(for: files).collapseAll()
                    }
                    // Stays visible while skipped folders show, so the state is never hidden.
                    HeaderIconButton(symbol: showAll ? "eye" : "eye.slash", label: showAll ? "Hide Skipped Folders" : "Show Skipped Folders", visible: hovering || showAll) {
                        showAll.toggle()
                    }
                }
            }
            .padding(.horizontal, Metric.sidebarInset)
            .frame(height: Metric.sectionHeader)
            .contentShape(Rectangle())
            .onHover { hovering = $0 }
            .accessibilityElement(children: .contain)
            .accessibilityAddTraits(.isHeader)
            FileTreeView(repo: repo, files: files, showAll: showAll, run: run)
        }
    }
}

/// `HeaderAction` that can sit hidden without leaving the accessibility tree: the glyph fades to clear over
/// `Motion.reveal` instead of the button turning transparent.
private struct HeaderIconButton: View {
    let symbol: String
    let label: String
    let visible: Bool
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: IconSize.glyph))
                .foregroundStyle(!visible ? Color.clear : hovering ? Color.themeText : .themeMuted)
                .animation(.linear(duration: Motion.reveal), value: visible)
                .frame(width: Metric.headerAction, height: Metric.headerAction)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .tip(label)
        .accessibilityLabel(label)
    }
}
