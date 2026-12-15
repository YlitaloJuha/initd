import AppKit
import SwiftUI

/// What the main toolbar shows. The window controller keeps it current (MainWindowController+ToolWindows.swift).
final class ToolbarModel: ObservableObject {
    @Published var repo: String?
    /// The working copy in front (the session's worktree when it has one): the branch popover asks git about it.
    @Published var repoURL: URL?
    /// Another repo has a session that needs you: a dot on the repo widget.
    @Published var otherRepoNeedsYou = false
    @Published var branch: String?
    @Published var branchIsReadOnly = false
    /// The run widget's configuration name; nil shows "Current file".
    @Published var runTitle: String?
    @Published var running = 0

    /// Each receives the view to hang its menu from.
    var onRepo: ((NSView) -> Void)?
    var onBranch: ((NSView) -> Void)?
    var onRunMenu: ((NSView) -> Void)?
    var onRun: (() -> Void)?
    var onStop: (() -> Void)?
    var onSearch: (() -> Void)?
}

/// A dropdown widget in the toolbar, JetBrains style: an icon, a name and a chevron, flat on the frame until the
/// pointer is on it.
struct ToolbarDropdown: View {
    let symbol: String
    let title: String
    var mono = false
    var strong = false
    var dot = false
    let label: String
    let help: TipDetail
    /// Detail that needs git, loaded when the popover shows.
    var load: (@Sendable () async -> TipDetail?)?
    let action: (NSView) -> Void
    @State private var hovering = false
    @State private var anchor = AnchorBox()

    var body: some View {
        Button { if let view = anchor.view { action(view) } } label: {
            HStack(spacing: Space.s) {
                Icon(symbol, size: IconSize.activity, bold: true).foregroundStyle(Color.themeMuted)
                Text(title)
                    .font(.token(mono ? TextStyle.mono : strong ? TextStyle.body.weight(.semibold) : TextStyle.body))
                    .foregroundStyle(strong ? Color.themeStrong : .themeText)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .frame(maxWidth: Metric.toolbarWidgetMax, alignment: .leading)
                    .fixedSize(horizontal: true, vertical: false)
                if dot {
                    Circle().fill(Color.themeAccent).frame(width: IconSize.dot, height: IconSize.dot)
                }
                Image(systemName: "chevron.down")
                    .font(.system(size: IconSize.small, weight: .semibold))
                    .foregroundStyle(Color.themeMuted)
            }
            .padding(.horizontal, Space.m)
            .frame(height: Metric.toolbarWidget)
            .background(RoundedRectangle(cornerRadius: Radius.m).fill(hovering ? Color.themeHover : .clear))
            .background(MenuAnchor(box: anchor))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .tip(help, load: load)
        .accessibilityLabel(label)
    }
}

/// The repo and the branch, at the toolbar's leading end.
struct ToolbarLeading: View {
    @ObservedObject var model: ToolbarModel

    var body: some View {
        HStack(spacing: Space.xxs) {
            ToolbarDropdown(symbol: "folder", title: model.repo ?? "Open Folder", strong: true,
                            dot: model.otherRepoNeedsYou, label: "Folder: " + (model.repo ?? "none") + (model.otherRepoNeedsYou ? ", another repo needs you" : ""),
                            help: TipDetail(model.repo ?? "No repo", lines: [model.repoURL.map { ($0.path as NSString).abbreviatingWithTildeInPath } ?? "",
                                                                        model.otherRepoNeedsYou ? "A session in another repo needs you" : ""],
                                            note: "Choose a Git repository or open another folder")) { model.onRepo?($0) }
            if let branch = model.branch {
                ToolbarDropdown(symbol: model.branchIsReadOnly ? "lock" : "arrow.triangle.branch",
                                title: model.branchIsReadOnly ? "\(branch) · read-only" : branch, mono: true,
                                label: "Branch \(branch)" + (model.branchIsReadOnly ? ", read-only" : ""),
                                help: TipDetail(branch, lines: [model.branchIsReadOnly ? "A colleague's branch, read-only" : ""],
                                                note: "Click to switch branch, or look at a colleague's"),
                                load: model.repoURL.map { TipLoads.branch(repo: $0, name: branch, base: TipDetail(branch, lines: [model.branchIsReadOnly ? "A colleague's branch, read-only" : ""],
                                                                                                        note: "Click to switch branch, or look at a colleague's")) }) { model.onBranch?($0) }
            }
        }
        .fixedSize()
    }
}

/// "Search everywhere ⇧⇧": looks like a field, opens the ⌘K palette.
struct SearchEverywhereField: View {
    @ObservedObject var model: ToolbarModel
    @State private var hovering = false

    var body: some View {
        Button { model.onSearch?() } label: {
            // Quiet at rest: no fill, a faint outline and faint words on the frame; the pointer brings the field
            // and its ⇧⇧ keycap up. It is always there, so it need not call out.
            HStack(spacing: Space.s) {
                Icon("magnifyingglass", size: IconSize.activity).foregroundStyle(hovering ? Color.themeMuted : Color.themeFaint)
                Text("Search everywhere").textStyle(TextStyle.body).foregroundStyle(hovering ? Color.themeMuted : Color.themeFaint).lineLimit(1)
                Spacer(minLength: Space.s)
                Kbd("⇧⇧").opacity(hovering ? 1 : 0)
            }
            .padding(.horizontal, Space.m)
            .frame(width: Metric.searchEverywhere, height: Metric.toolbarWidget)
            // Rounder than a button, with continuous corners: an edge that softens into the frame.
            .background(RoundedRectangle(cornerRadius: Radius.l, style: .continuous).fill(hovering ? Color.themeHover : Color.clear))
            .overlay(RoundedRectangle(cornerRadius: Radius.l, style: .continuous).strokeBorder(Color.themeQuietBorder, lineWidth: Stroke.hairline))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .tip("Search files, commands, repos and branches, or ask Claude", action: #selector(MainWindowController.showPalette(_:)))
        .accessibilityLabel("Search everywhere")
    }
}

/// The run configuration and its ▶, at the toolbar's trailing end; ■ joins them while something runs.
struct RunWidget: View {
    @ObservedObject var model: ToolbarModel
    @State private var hoveringRun = false
    @State private var hoveringStop = false

    var body: some View {
        HStack(spacing: Space.xxs) {
            ToolbarDropdown(symbol: "doc.text", title: model.runTitle ?? "Current file", label: "Run configuration " + (model.runTitle ?? "current file"),
                            help: TipDetail(model.runTitle ?? "Current file", lines: ["What ▶ runs"], note: "Click to choose, or add a configuration")) { model.onRunMenu?($0) }
            iconButton("play.fill", label: "Run " + (model.runTitle ?? "the current file"), tint: .themeAdded, hovering: $hoveringRun) { model.onRun?() }
                .tip(TipDetail("Run " + (model.runTitle ?? "the current file"), lines: [model.running > 0 ? "\(model.running) running now" : ""],
                               note: "Its output shows in the Run tool window"), action: #selector(MainWindowController.runConfiguration(_:)))
                .intentMotion(.run)
            if model.running > 0 {
                iconButton("stop.fill", label: model.running == 1 ? "Stop the running script" : "Stop \(model.running) running scripts",
                           tint: .themeRemoved, hovering: $hoveringStop) { model.onStop?() }
                    .tip("Stop", action: #selector(MainWindowController.stopRuns(_:)))
                    .intentMotion(.stop)
            }
        }
        .fixedSize()
    }

    private func iconButton(_ symbol: String, label: String, tint: Color, hovering: Binding<Bool>, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Icon(symbol, size: IconSize.activity, bold: true)
                .foregroundStyle(tint)
                .frame(width: Metric.toolbarWidget, height: Metric.toolbarWidget)
                .background(RoundedRectangle(cornerRadius: Radius.m).fill(hovering.wrappedValue ? Color.themeHover : .clear))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering.wrappedValue = $0 }
        .accessibilityLabel(label)
    }
}

extension NSMenu {
    /// Opens the menu just below a view in the toolbar, its top edge on the view's bottom edge.
    func popUp(below view: NSView) {
        popUp(positioning: nil, at: NSPoint(x: 0, y: view.isFlipped ? view.bounds.maxY + Space.xs : -Space.xs), in: view)
    }
}

/// A toolbar item's view: SwiftUI that takes the size it asks for, and acts on the first click even while the window
/// is in the background.
final class ToolbarHostingView<Content: View>: NSHostingView<Content> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}
