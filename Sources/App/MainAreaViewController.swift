import AppKit
import SwiftUI

/// The centre island, JetBrains Air style: the conversation, or the welcome over it before there are repos. Code is
/// not here: the reader lives in the editor tool window on the right (`EditorViewController`), which opens when a
/// file or diff opens and folds away when its last tab closes. Pull requests are a tool window of their own.
///
/// This keeps the reader-and-conversation vocabulary the rest of the window speaks (`reveal(.reader)`, `visible`,
/// Reader Only) and passes the editor's part to the window through `editorShown` and `showEditor`.
final class MainAreaViewController: NSViewController {
    enum Overlay: Hashable { case welcome }

    let reader: ReaderViewController
    private let conversation: NSViewController
    private let overlays: [Overlay: NSViewController]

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

    init(reader: ReaderViewController, conversation: NSViewController, overlays: [Overlay: NSViewController]) {
        self.reader = reader
        self.conversation = conversation
        self.overlays = overlays
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        // The conversation is held by frame, not by constraints: the composer's preferred width must not widen the
        // island or the window (see `FrameHostView`).
        let root = FrameHostView(fill: Theme.background)
        addChild(conversation)
        root.host(conversation.view)
        for child in overlays.values {
            addChild(child)
            child.view.isHidden = true
            root.host(child.view)
        }
        view = root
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
        let root = FlatView(Theme.frame)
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
