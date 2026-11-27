import AppKit
import SwiftUI

/// The tool-window layout the window shows, for the strips and the panels to follow. The rules are in
/// `ToolWindowLayout` (Sources/Core); the window controller applies a change to the split views
/// (MainWindowController+ToolWindows.swift).
final class ToolWindowState: ObservableObject {
    /// Every change is applied at once (`onChange`), after the value is in place, so what it sets off reads the new one.
    @Published var layout = ToolWindowLayout() { didSet { if layout != oldValue { onChange?(layout) } } }
    var onChange: ((ToolWindowLayout) -> Void)?
    /// The pull requests screen is in the editor island: its strip button reads as selected while it is.
    @Published var showingPullRequests = false
    /// Things in a tool window that want a look while it is hidden: a dot on its strip button.
    @Published var marked: Set<ToolWindow> = []
}

// MARK: - Strips

/// One edge's strip of tool-window buttons, on the frame: the side's tools at the top, the bottom panel's tools at
/// the foot (left strip only), JetBrains style. The button of a tool that shows is filled.
struct ToolStrip: View {
    @ObservedObject var state: ToolWindowState
    let top: [ToolWindow]
    var bottom: [ToolWindow] = []
    /// The pull requests screen, on the left strip.
    var showsPullRequests = false
    let toggle: (ToolWindow) -> Void
    var pullRequests: () -> Void = {}

    var body: some View {
        VStack(spacing: Space.xs) {
            ForEach(top, id: \.self) { button($0) }
            if showsPullRequests {
                StripButton(symbol: "arrow.triangle.pull", label: "Pull requests", selected: state.showingPullRequests, marked: false, action: pullRequests)
                    .tip("Pull requests", action: #selector(MainWindowController.showPullRequests(_:)))
            }
            Spacer(minLength: Space.m)
            ForEach(bottom, id: \.self) { button($0) }
        }
        .padding(.vertical, Space.s)
        .frame(width: Metric.toolStrip)
        .frame(maxHeight: .infinity)
        .background(Color.themeFrame)
    }

    private func button(_ tool: ToolWindow) -> some View {
        StripButton(symbol: tool.symbol, label: tool.title, selected: state.layout.isShown(tool), marked: state.marked.contains(tool)) { toggle(tool) }
            .tip(tool.title)
    }
}

/// A square icon button on a strip: muted, `hover` under the pointer, `control` fill and `strong` glyph when its
/// tool window shows. An accent dot in the corner when something in it needs you.
private struct StripButton: View {
    let symbol: String
    let label: String
    let selected: Bool
    let marked: Bool
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            Icon(symbol, size: IconSize.activity)
                .foregroundStyle(selected ? Color.themeStrong : hovering ? Color.themeText : .themeMuted)
                .frame(width: Metric.toolButton, height: Metric.toolButton)
                .background(RoundedRectangle(cornerRadius: Radius.m).fill(selected ? Color.themeControl : hovering ? Color.themeHover : .clear))
                .overlay(alignment: .topTrailing) {
                    if marked {
                        Circle().fill(Color.themeAccent).frame(width: IconSize.dot, height: IconSize.dot).padding(Space.xs)
                    }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .accessibilityLabel(label)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
    }
}

// MARK: - Panels

/// A tool window's header: its title in `label` caps and its actions on the right, on the panel's own fill.
struct ToolHeader<Actions: View>: View {
    let title: String
    @ViewBuilder var actions: () -> Actions

    var body: some View {
        HStack(spacing: Space.s) {
            Text(title).textStyle(TextStyle.label).foregroundStyle(Color.themeText).lineLimit(1)
            Spacer(minLength: Space.s)
            HStack(spacing: Space.xxs) { actions() }
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.toolHeader)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isHeader)
    }
}

extension ToolHeader where Actions == EmptyView {
    init(_ title: String) {
        self.init(title: title) { EmptyView() }
    }
}

/// One side's panel: shows the child of the tool window that side has, and nothing when it has none.
final class ToolPanelHost: NSViewController {
    private let panels: [ToolWindow: NSViewController]
    private(set) var shown: ToolWindow?

    init(_ panels: [ToolWindow: NSViewController]) {
        self.panels = panels
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let root = FrameHostView()
        for (_, child) in panels {
            addChild(child)
            child.view.isHidden = true
            root.host(child.view)
        }
        view = root
    }

    /// Shows a tool's child. A tool this panel does not hold keeps what shows.
    func show(_ tool: ToolWindow?) {
        loadViewIfNeeded()
        guard let tool, panels[tool] != nil else { return }
        shown = tool
        for (key, child) in panels { child.view.isHidden = key != tool }
    }
}

/// Holds panels at its own size by setting their frames, with no constraint between them and it: what a panel would
/// like to be (the composer's preferred width) must not widen the island or the window. The split decides; the
/// panel fits.
final class FrameHostView: NSView {
    private let fill: NSColor

    init(fill: NSColor = Theme.side) {
        self.fill = fill
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func draw(_ dirtyRect: NSRect) {
        fill.setFill()
        bounds.fill()
    }

    func host(_ child: NSView) {
        // A fixed mask turns the frame into constants, not into a tie to this view's width.
        child.translatesAutoresizingMaskIntoConstraints = true
        child.autoresizingMask = []
        child.frame = bounds
        addSubview(child)
    }

    override func layout() {
        super.layout()
        for child in subviews where child.frame != bounds { child.frame = bounds }
    }
}

/// The Pins tool window: what is pinned beside the conversation, or a line on how to pin something.
struct PinsPanel: View {
    @ObservedObject var store: PinStore
    var openFile: (URL) -> Void
    var openPage: (String) -> Void

    var body: some View {
        VStack(spacing: 0) {
            ToolHeader("Pins")
            if store.pins.isEmpty {
                EmptyState(symbol: "pin", title: "Nothing pinned", detail: "Pin a file, a page or a quote from the conversation to keep it in view.")
                    .frame(maxHeight: .infinity)
            } else {
                ScrollView { PinnedList(store: store, openFile: openFile, openPage: openPage) }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(Color.themeSide)
    }
}

/// The Problems tool window. A stub for now: health findings are the obvious first source.
struct ProblemsPanel: View {
    var checkHealth: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Space.m) {
            ToolHeader("Problems")
            // A bottom panel is short: one line and one button, not a centred empty state.
            HStack(spacing: Space.m) {
                Icon("checkmark").foregroundStyle(Color.themeAdded)
                Text("No problems in the open files.").textStyle(TextStyle.body).foregroundStyle(Color.themeMuted)
                Button("Check repo health", action: checkHealth).buttonStyle(.flat(.secondary, .compact))
            }
            .padding(.horizontal, Metric.sidebarInset)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color.themeSide)
    }
}

/// The editor island with no file open: the ways in, JetBrains style.
struct EditorEmptyState: View {
    var body: some View {
        VStack(alignment: .leading, spacing: Space.m) {
            hint("Search everywhere", "⇧⇧")
            hint("Run", "⌃R")
            hint("Message Claude", "⌘L")
            hint("New session", "⌘N")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.themeBackground)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("No file open")
    }

    private func hint(_ title: String, _ keys: String) -> some View {
        HStack(spacing: Space.l) {
            Text(title).textStyle(TextStyle.body).foregroundStyle(Color.themeMuted)
                .frame(width: Metric.nameColumn, alignment: .trailing)
            Kbd(keys).frame(width: Metric.nameColumn, alignment: .leading)
        }
    }
}

// MARK: - Run output

/// The Run tool window: every line the scripts print, as plain monospaced text, newest at the foot. The text view
/// is AppKit so a chatty script costs an append, not a SwiftUI layout.
final class RunOutputViewController: NSViewController {
    private let textView = NSTextView()
    private let header: NSHostingView<ToolHeader<RunHeaderActions>>
    private var lines = 0
    private static let maxLines = 5000
    var onStop: (() -> Void)?

    init() {
        let actions = RunHeaderActions()
        header = NSHostingView(rootView: ToolHeader(title: "Run") { actions })
        super.init(nibName: nil, bundle: nil)
        actions.box.clear = { [weak self] in self?.clear() }
        actions.box.stop = { [weak self] in self?.onStop?() }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let root = FlatView(Theme.side)
        let scroll = NSScrollView()
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.borderType = .noBorder
        textView.isEditable = false
        textView.isSelectable = true
        textView.drawsBackground = false
        textView.isVerticallyResizable = true
        textView.autoresizingMask = [.width]
        textView.textContainerInset = NSSize(width: Metric.sidebarInset, height: Space.xs)
        textView.textContainer?.widthTracksTextView = true
        Theme.style(textView)
        textView.setAccessibilityLabel("Run output")
        scroll.documentView = textView
        for v in [header, scroll] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: root.topAnchor),
            header.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            header.heightAnchor.constraint(equalToConstant: Metric.toolHeader),
            scroll.topAnchor.constraint(equalTo: header.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        view = root
    }

    /// Adds a line at the foot, and keeps the foot in view if it was.
    func append(_ line: String) {
        loadViewIfNeeded()
        guard let storage = textView.textStorage else { return }
        let atFoot = textView.visibleRect.maxY >= textView.bounds.maxY - Metric.rowDense
        let ended = line.hasPrefix("✓") || line.hasPrefix("✗") || line.hasPrefix("■")
        let colour = line.hasPrefix("▶") || ended ? Theme.muted : Theme.text
        storage.append(NSAttributedString(string: line + "\n", attributes: Theme.attributes(TextStyle.mono, color: colour)))
        lines += 1
        if lines > Self.maxLines, let first = storage.string.firstIndex(of: "\n") {
            storage.deleteCharacters(in: NSRange(storage.string.startIndex...first, in: storage.string))
            lines -= 1
        }
        if atFoot { textView.scrollToEndOfDocument(nil) }
    }

    func clear() {
        textView.string = ""
        lines = 0
    }
}

/// Lets the header's SwiftUI buttons reach the view controller that owns the text.
final class RunHeaderBox {
    var clear: (() -> Void)?
    var stop: (() -> Void)?
}

struct RunHeaderActions: View {
    let box = RunHeaderBox()

    var body: some View {
        HeaderAction(symbol: "stop.fill", label: "Stop all scripts") { box.stop?() }
        HeaderAction(symbol: "trash", label: "Clear the output") { box.clear?() }
    }
}
