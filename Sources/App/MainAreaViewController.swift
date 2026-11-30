import AppKit
import SwiftUI

/// The centre island, JetBrains Air style: the repo's sessions as tabs along the top (`SessionTabStrip`), and below
/// them the conversation, or the welcome over it before there are repos. Code is not here: the reader lives in the
/// editor tool window on the right (`EditorViewController`), which opens when a file or diff opens and folds away
/// when its last tab closes. Pull requests are a tool window of their own.
///
/// This keeps the reader-and-conversation vocabulary the rest of the window speaks (`reveal(.reader)`, `visible`,
/// Reader Only) and passes the editor's part to the window through `editorShown` and `showEditor`.
final class MainAreaViewController: NSViewController {
    enum Overlay: Hashable { case welcome }

    let reader: ReaderViewController
    let sessionTabs: SessionTabStrip
    private let conversation: NSViewController
    private let overlays: [Overlay: NSViewController]
    private let column = TabbedColumnView(fill: Theme.background)

    /// Whether the session tabs show: not on the welcome, and not while there is no session to show.
    var showsSessionTabs = false {
        didSet { column.showsTop = showsSessionTabs }
    }

    /// The overview screen in front, if any.
    private(set) var overlay: Overlay?
    private(set) var visible = ReaderLayout.Visible(reader: false, conversation: true)
    /// Called when the reader or the conversation appears or goes.
    var onVisibilityChange: (() -> Void)?
    /// Whether the editor tool window shows, and a way to show or hide it. Set by the window controller.
    var editorShown: () -> Bool = { false }
    var showEditor: (Bool) -> Void = { _ in }
    /// Whether the reader had tabs at the last update, so closing the last one can fold the editor away.
    private var hadTabs = false

    init(reader: ReaderViewController, sessionTabs: SessionTabStrip, conversation: NSViewController, overlays: [Overlay: NSViewController]) {
        self.reader = reader
        self.sessionTabs = sessionTabs
        self.conversation = conversation
        self.overlays = overlays
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        // The conversation is held by frame, not by constraints: the composer's preferred width must not widen the
        // island or the window (see `FrameHostView`).
        let body = FrameHostView(fill: Theme.background)
        addChild(conversation)
        body.host(conversation.view)
        for child in overlays.values {
            addChild(child)
            child.view.isHidden = true
            body.host(child.view)
        }
        column.top = sessionTabs
        column.body = body
        column.showsTop = showsSessionTabs
        view = column
    }

    // MARK: What shows

    /// An overview screen over the conversation, or nil for the conversation.
    func show(_ overlay: Overlay?) {
        loadViewIfNeeded()
        self.overlay = overlay
        for (kind, controller) in overlays { controller.view.isHidden = kind != overlay }
        conversation.view.isHidden = overlay != nil
        update()
    }

    /// Brings the reader or the conversation into view: the reader opens the editor tool window; the conversation is
    /// always the centre.
    func reveal(_ pane: ReaderLayout.Focus) {
        if pane == .reader, !editorShown() { showEditor(true) }
        update()
    }

    /// View ▸ Reader Only, now "editor beside the conversation or not": hide or show the editor tool window.
    func toggleReaderOnly() {
        showEditor(!editorShown())
        update()
    }

    /// The conversation is the centre, so it is never hidden behind the reader.
    var conversationHidden: Bool { false }

    /// Works out what shows: the reader while the editor shows and has tabs; the conversation unless a screen
    /// covers it. Closing the last tab folds the editor away.
    func update() {
        guard isViewLoaded else { return }
        let hasTabs = reader.hasTabs
        if hadTabs, !hasTabs, editorShown() { showEditor(false) }
        hadTabs = hasTabs
        let next = ReaderLayout.Visible(reader: hasTabs && editorShown(), conversation: overlay == nil)
        let changed = next != visible
        visible = next
        if changed { onVisibilityChange?() }
    }
}

/// A column with a strip along its top (`Metric.tabStrip` tall, or gone while `showsTop` is off) and a body under
/// it. Both are held by frame, as `FrameHostView` holds its children, so nothing inside can widen the island.
final class TabbedColumnView: NSView {
    private let fill: NSColor
    var top: NSView? {
        didSet { replace(oldValue, with: top) }
    }
    var body: NSView? {
        didSet { replace(oldValue, with: body) }
    }
    var showsTop = true {
        didSet {
            guard showsTop != oldValue else { return }
            top?.isHidden = !showsTop
            needsLayout = true
        }
    }

    init(fill: NSColor) {
        self.fill = fill
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        fill.setFill()
        bounds.fill()
    }

    private func replace(_ old: NSView?, with new: NSView?) {
        old?.removeFromSuperview()
        guard let new else { return }
        new.translatesAutoresizingMaskIntoConstraints = true
        new.autoresizingMask = []
        addSubview(new)
        top?.isHidden = !showsTop
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let strip = showsTop && top != nil ? Metric.tabStrip : 0
        let topFrame = NSRect(x: 0, y: 0, width: bounds.width, height: strip)
        let bodyFrame = NSRect(x: 0, y: strip, width: bounds.width, height: max(0, bounds.height - strip))
        if let top, top.frame != topFrame { top.frame = topFrame }
        if let body, body.frame != bodyFrame { body.frame = bodyFrame }
    }
}

/// The editor tool window: the reader (tabs, breadcrumb, document), or the ways in while no file is open.
final class EditorViewController: NSViewController {
    let reader: ReaderViewController
    private let empty = PaneHost(rootView: EditorEmptyState())

    init(reader: ReaderViewController) {
        self.reader = reader
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let root = FrameHostView(fill: Theme.background)
        for child in [reader, empty] {
            addChild(child)
            root.host(child.view)
        }
        view = root
        update()
    }

    /// The reader while it has tabs, the empty state otherwise.
    func update() {
        guard isViewLoaded else { return }
        reader.view.isHidden = !reader.hasTabs
        empty.view.isHidden = reader.hasTabs
    }
}

/// The window's content, JetBrains style: a tool-window strip on each edge, the islands between them (the tool
/// windows around the editor), and the status bar along the foot. All of it sits on the frame.
final class WindowRootViewController: NSViewController {
    private let split: NSSplitViewController
    private let leftStrip: NSView
    private let rightStrip: NSView
    private let statusBar: NSView
    private var statusHeight: NSLayoutConstraint?

    /// View ▸ Show Status Bar.
    var showsStatusBar = true {
        didSet {
            statusBar.isHidden = !showsStatusBar
            statusHeight?.constant = showsStatusBar ? Metric.statusBar : 0
        }
    }

    init(split: NSSplitViewController, leftStrip: NSView, rightStrip: NSView, status: StatusBarModel) {
        self.split = split
        self.leftStrip = leftStrip
        self.rightStrip = rightStrip
        statusBar = PaneHost(rootView: StatusBarView(model: status)).view
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let root = FrostedFrame()
        addChild(split)
        for v in [split.view, leftStrip, rightStrip, statusBar] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        let height = statusBar.heightAnchor.constraint(equalToConstant: showsStatusBar ? Metric.statusBar : 0)
        statusHeight = height
        statusBar.isHidden = !showsStatusBar
        NSLayoutConstraint.activate([
            leftStrip.topAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor),
            leftStrip.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            leftStrip.bottomAnchor.constraint(equalTo: statusBar.topAnchor),
            leftStrip.widthAnchor.constraint(equalToConstant: Metric.toolStrip),
            rightStrip.topAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor),
            rightStrip.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            rightStrip.bottomAnchor.constraint(equalTo: statusBar.topAnchor),
            rightStrip.widthAnchor.constraint(equalToConstant: Metric.toolStrip),
            split.view.topAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor),
            split.view.leadingAnchor.constraint(equalTo: leftStrip.trailingAnchor),
            split.view.trailingAnchor.constraint(equalTo: rightStrip.leadingAnchor),
            split.view.bottomAnchor.constraint(equalTo: statusBar.topAnchor),
            statusBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            statusBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            statusBar.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            height,
        ])
        view = root
    }
}

/// The window's frame as frosted glass: the system's blur of what lies behind the window, under the frame colour a
/// little see-through (`Theme.frameGlass`). It runs under the toolbar too; the islands sit on it, solid.
final class FrostedFrame: NSVisualEffectView {
    private let tint = FlatView(Theme.frameGlass)

    init() {
        super.init(frame: .zero)
        blendingMode = .behindWindow
        material = .underWindowBackground
        // Active even when the window is not key, so the frame never changes look with focus (and pictures match).
        state = .active
        tint.autoresizingMask = [.width, .height]
        addSubview(tint)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func layout() {
        super.layout()
        tint.frame = bounds
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        tint.needsDisplay = true
    }
}
