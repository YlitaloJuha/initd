import AppKit
import SwiftUI

/// The tool-window layout the window shows, for the strips and the panels to follow. The rules are in
/// `ToolWindowLayout` (Sources/Core); the window controller applies a change to the split views
/// (MainWindowController+ToolWindows.swift).
final class ToolWindowState: ObservableObject {
    /// Every change is applied at once (`onChange`), after the value is in place, so what it sets off reads the new one.
    @Published var layout = ToolWindowLayout() { didSet { if layout != oldValue { onChange?(layout) } } }
    var onChange: ((ToolWindowLayout) -> Void)?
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
    let toggle: (ToolWindow) -> Void

    var body: some View {
        VStack(spacing: Space.xs) {
            ForEach(top, id: \.self) { button($0) }
            Spacer(minLength: Space.m)
            ForEach(bottom, id: \.self) { button($0) }
        }
        .padding(.vertical, Space.s)
        .frame(width: Metric.toolStrip)
        .frame(maxHeight: .infinity)

    }

    private func button(_ tool: ToolWindow) -> some View {
        StripButton(symbol: tool.symbol, label: tool.title, selected: state.layout.isShown(tool), marked: state.marked.contains(tool)) { toggle(tool) }
            .tip(TipDetail(tool.title, lines: [state.marked.contains(tool) ? "Something in it wants a look" : ""]), action: MainWindowController.toggleAction(for: tool))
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
            Icon(symbol, size: IconSize.activity, bold: true)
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

/// The Problems tool window: the errors and warnings runs printed, under their run (`RunProblemsSection`), then what
/// the repo checks (`HealthChecks`) find wrong in the repo in front, most serious first, each with its fix prompt.
/// Checks only read files and ask git, off the main thread; they run when a repo is first shown here, when asked,
/// and quietly again after a Claude turn ends there.
struct ProblemsPanel: View {
    @ObservedObject var workspace: WorkspaceStore
    @ObservedObject var activity: ActivityModel
    @ObservedObject private var health = HealthStore.shared
    @ObservedObject private var runProblems = RunProblemStore.shared
    @AppStorage(HealthSettings.plcSafetyFolders) private var safetyFolders = ""
    var askFix: (HealthResult, Repo) -> Void

    private var repo: Repo? { workspace.activeRepo }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ToolHeader(title: "Problems") {
                if let repo {
                    Button { health.check(repo) } label: { Icon("arrow.clockwise").foregroundStyle(Color.themeMuted) }
                        .buttonStyle(.flat(.ghost, .compact))
                        .disabled(health.checking.contains(repo.id))
                        .tip("Check \(repo.name) again")
                        .accessibilityLabel("Check again")
                }
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    RunProblemsSection()
                    if let repo { list(repo) } else { line("checkmark", Color.themeMuted, "Choose a repo to check it.") }
                }
            }
            .scrollIndicators(.never)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color.themeSide)
        .task(id: repo?.id) { if let repo, health.entries[repo.id] == nil { health.check(repo) } }
        .onChange(of: safetyFolders) { _, _ in if let repo { health.check(repo) } }
        // A turn that ends may have fixed something (or broken it): check again, quietly.
        .onChange(of: repo.map { activity.repos[$0.id] != nil } ?? false) { wasRunning, running in
            if wasRunning, !running, let repo { health.check(repo) }
        }
    }

    @ViewBuilder private func list(_ repo: Repo) -> some View {
        if let report = health.report(for: repo.id) {
            let failing = report.results.filter { $0.state == .fails }
                .sorted { ($0.isAlarm ? 0 : $0.priority == .must ? 1 : 2) < ($1.isAlarm ? 0 : $1.priority == .must ? 1 : 2) }
            if failing.isEmpty {
                line("checkmark", Color.themeAdded, runProblems.list.isEmpty ? "No problems in \(repo.name)." : "The repo checks find nothing in \(repo.name).")
            } else {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(failing) { row($0, repo: repo) }
                }
            }
        } else {
            line("arrow.clockwise", Color.themeMuted, "Checking \(repo.name)…")
        }
    }

    private func row(_ result: HealthResult, repo: Repo) -> some View {
        let busy = activity.repos[repo.id] != nil
        return HStack(spacing: Space.m) {
            Icon("exclamationmark.triangle")
                .foregroundStyle(result.priority == .must ? Color.themeRemoved : Color.themeModified)
            Text(result.check.title).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1)
                .fixedSize()
            Text((try? AttributedString(markdown: result.line)) ?? AttributedString(result.line))
                .textStyle(TextStyle.body).foregroundStyle(Color.themeMuted).lineLimit(1).truncationMode(.tail)
            Spacer(minLength: Space.s)
            if result.fix != nil {
                Button("Ask Claude to fix") { askFix(result, repo) }
                    .buttonStyle(.flat(.secondary, .compact))
                    .disabled(busy)
                    .tip(busy ? "Claude is working in \(repo.name)" : "Sends a fix prompt to this repo's conversation; Claude proposes before it changes anything")
            }
            Button("Not useful") { health.hide(result.id, in: repo.id) }
                .buttonStyle(.flat(.ghost, .compact))
                .tip("Hide this check for \(repo.name); Settings ▸ Checks shows it again")
                .accessibilityLabel("Not useful: hide \(result.check.title) for \(repo.name)")
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(minHeight: Metric.row)
        // What is true now, why it matters, and what it is based on.
        .tip(TipDetail(result.check.title, lines: [result.line.replacingOccurrences(of: "`", with: ""), result.check.why] + result.evidence.prefix(4),
                       note: result.priority == .must ? "Worth fixing first" : nil))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("\(result.check.title): \(result.line)")
    }

    /// A bottom panel is short: one line, not a centred empty state.
    private func line(_ symbol: String, _ colour: Color, _ text: String) -> some View {
        HStack(spacing: Space.m) {
            Icon(symbol).foregroundStyle(colour)
            Text(text).textStyle(TextStyle.body).foregroundStyle(Color.themeMuted)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(minHeight: Metric.row)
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

/// The Run tool window: a tab for each run, its output as plain monospaced text, newest at the foot. Stop acts on
/// the run in front only; a tab's ✕ stops its run too. The text view is AppKit so a chatty script costs an append,
/// not a SwiftUI layout; each run keeps its own text storage, swapped in when its tab comes forward. Places in files
/// the output names are links that open the editor at the line (`OutputLinks`).
final class RunOutputViewController: NSViewController, NSTextViewDelegate {
    private let textView = NSTextView()
    private let header: NSHostingView<ToolHeader<RunHeaderActions>>
    private let actions: RunHeaderActions
    private let strip = TabStripView(actions: [], reorderable: false)
    private var stripHeight: NSLayoutConstraint?
    /// The runs with a tab, in the order they started.
    private(set) var order: [UUID] = []
    private var texts: [UUID: NSTextStorage] = [:]
    private var lineCounts: [UUID: Int] = [:]
    private(set) var front: UUID?
    private static let maxLines = 5000

    /// What a tab shows of its run (label, state); nil once the run has left the list.
    var runInfo: ((UUID) -> ScriptRun?)?
    var isRunning: ((UUID) -> Bool)?
    /// Stop a run: the header's Stop (the run in front) and a running tab's ✕.
    var onStop: ((UUID) -> Void)?

    init() {
        let actions = RunHeaderActions()
        self.actions = actions
        header = NSHostingView(rootView: ToolHeader(title: "Run") { actions })
        super.init(nibName: nil, bundle: nil)
        actions.box.clear = { [weak self] in self?.closeEnded() }
        actions.box.stop = { [weak self] in
            guard let self, let front = self.front else { return }
            self.onStop?(front)
        }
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
        textView.delegate = self // links to places in files (`Theme.style` gives them the link colour)
        scroll.documentView = textView
        strip.onSelect = { [weak self] index in self?.select(index) }
        strip.onClose = { [weak self] index in self?.close(index) }
        for v in [header, strip, scroll] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        let height = strip.heightAnchor.constraint(equalToConstant: 0)
        stripHeight = height
        strip.isHidden = true
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: root.topAnchor),
            header.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            header.heightAnchor.constraint(equalToConstant: Metric.toolHeader),
            strip.topAnchor.constraint(equalTo: header.bottomAnchor),
            strip.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            strip.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            height,
            scroll.topAnchor.constraint(equalTo: strip.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        view = root
    }

    /// Adds a line at the foot of a run's output, and keeps the foot in view if it was. A run seen for the first
    /// time gets a tab and comes to the front. `links` are the places in files the line names, found in it as given.
    func append(_ line: String, links: [FileLocation] = [], to id: UUID) {
        loadViewIfNeeded()
        if texts[id] == nil {
            texts[id] = NSTextStorage()
            order.append(id)
            show(id)
        }
        guard let storage = texts[id] else { return }
        let atFoot = id != front || textView.visibleRect.maxY >= textView.bounds.maxY - Metric.rowDense
        let ended = line.hasPrefix("✓") || line.hasPrefix("✗") || line.hasPrefix("■")
        let colour = line.hasPrefix("▶") || ended ? Theme.muted : Theme.text
        // Terminal colour codes would show as "[34m": there is no terminal here, so they go.
        let text = InitdToolText.plain(line)
        let added = NSMutableAttributedString(string: text + "\n", attributes: Theme.attributes(TextStyle.mono, color: colour))
        if text == line { OutputLinks.apply(links, to: added) } // the places were found in the line as given
        storage.append(added)
        lineCounts[id, default: 0] += 1
        if lineCounts[id, default: 0] > Self.maxLines, let first = storage.string.firstIndex(of: "\n") {
            storage.deleteCharacters(in: NSRange(storage.string.startIndex...first, in: storage.string))
            lineCounts[id, default: 0] -= 1
        }
        if id == front, atFoot { textView.scrollToEndOfDocument(nil) }
        if ended { refreshTabs() }
    }

    /// A click on a place in a file: the editor opens there. Anything else is not followed.
    func textView(_ textView: NSTextView, clickedOnLink link: Any, at charIndex: Int) -> Bool {
        guard let url = link as? URL else { return true }
        OutputLinks.open(url)
        return true
    }

    /// The links in the output in front, in order (for the `runlink` launch action and checks).
    var links: [URL] {
        guard let storage = textView.textStorage else { return [] }
        var found: [URL] = []
        storage.enumerateAttribute(.link, in: NSRange(location: 0, length: storage.length)) { value, _, _ in
            if let url = value as? URL { found.append(url) }
        }
        return found
    }

    /// The output in front as text, each link written "[its text → path#L12C5]" (the `runreport` launch action).
    var report: String {
        guard let storage = textView.textStorage else { return "" }
        var out = ""
        storage.enumerateAttribute(.link, in: NSRange(location: 0, length: storage.length)) { value, range, _ in
            let text = storage.attributedSubstring(from: range).string
            guard let url = value as? URL else { return out += text }
            out += "[\(text) → \(url.path)" + (url.fragment.map { "#" + $0 } ?? "") + "]"
        }
        return out
    }

    /// Brings a run's tab to the front.
    func show(_ id: UUID) {
        guard let storage = texts[id] else { return }
        front = id
        textView.layoutManager?.replaceTextStorage(storage)
        Theme.style(textView)
        textView.scrollToEndOfDocument(nil)
        refreshTabs()
    }

    /// The tabs again: names, marks, which can be stopped. Called when a run starts or ends.
    func refreshTabs() {
        loadViewIfNeeded()
        let items = order.map { id -> TabStripItem in
            let run = runInfo?(id)
            let label = run?.label ?? "Run"
            let mark: Glim.State = switch run?.outcome {
            case nil: run == nil ? .quiet : .working
            case .failed: .failed
            default: .quiet
            }
            return TabStripItem(id: id.uuidString, title: label, suffix: run?.detail.isEmpty == false ? run?.detail : nil,
                                tooltip: run.map { $0.spoken(at: Date()) } ?? label, symbol: "terminal", isPreview: false, mark: mark,
                                accessibilityName: "Run \(label)", closeName: (isRunning?(id) ?? false) ? "Stop and close \(label)" : "Close \(label)")
        }
        strip.update(items, active: front.flatMap { order.firstIndex(of: $0) })
        strip.isHidden = order.isEmpty
        stripHeight?.constant = order.isEmpty ? 0 : Metric.tabStrip
        actions.box.canStop = front.map { isRunning?($0) ?? false } ?? false
        actions.box.canClear = order.contains { !(isRunning?($0) ?? false) }
    }

    private func select(_ index: Int) {
        guard order.indices.contains(index) else { return }
        show(order[index])
    }

    /// Closes a tab; a running one is stopped first.
    private func close(_ index: Int) {
        guard order.indices.contains(index) else { return }
        let id = order[index]
        if isRunning?(id) ?? false { onStop?(id) }
        remove([id])
    }

    /// The trash: closes the tabs of runs that ended.
    func closeEnded() {
        remove(order.filter { !(isRunning?($0) ?? false) })
    }

    private func remove(_ ids: [UUID]) {
        guard !ids.isEmpty else { return }
        let gone = Set(ids)
        let oldIndex = front.flatMap { order.firstIndex(of: $0) } ?? 0
        order.removeAll { gone.contains($0) }
        for id in ids {
            texts[id] = nil
            lineCounts[id] = nil
        }
        if let front, gone.contains(front) {
            if order.isEmpty {
                self.front = nil
                textView.layoutManager?.replaceTextStorage(NSTextStorage())
            } else {
                show(order[min(oldIndex, order.count - 1)])
                return
            }
        }
        refreshTabs()
    }
}

/// Lets the header's SwiftUI buttons reach the view controller that owns the text, and know what they can do.
final class RunHeaderBox: ObservableObject {
    var clear: (() -> Void)?
    var stop: (() -> Void)?
    @Published var canStop = false
    @Published var canClear = false
}

struct RunHeaderActions: View {
    @ObservedObject var box = RunHeaderBox()

    var body: some View {
        if box.canStop { HeaderAction(symbol: "stop.fill", label: "Stop this run") { box.stop?() } }
        if box.canClear { HeaderAction(symbol: "trash", label: "Close the tabs of runs that ended") { box.clear?() } }
    }
}
