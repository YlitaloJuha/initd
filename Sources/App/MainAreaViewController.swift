import AppKit
import SwiftUI

/// The editor island: the reader (tabs, breadcrumb, document), the ways in when no file is open, or an overview
/// screen over it (Home, pull requests, health).
///
/// The conversation lives in the right tool window (Claude). This keeps the reader-and-conversation vocabulary the
/// rest of the window speaks (`reveal(.conversation)`, `visible`, Reader Only) and passes the conversation's part to
/// the window through `conversationShown` and `showConversation`.
final class MainAreaViewController: NSViewController {
    enum Overlay: Hashable { case desk, home, homeRepo, health }

    let reader: ReaderViewController
    private let overlays: [Overlay: NSViewController]
    private let empty = PaneHost(rootView: EditorEmptyState())

    /// The overview screen in front, if any.
    private(set) var overlay: Overlay?
    private(set) var visible = ReaderLayout.Visible(reader: false, conversation: true)
    /// Called when the reader or the conversation appears or goes.
    var onVisibilityChange: (() -> Void)?
    /// Whether the Claude tool window shows, and a way to show or hide it. Set by the window controller.
    var conversationShown: () -> Bool = { true }
    var showConversation: (Bool) -> Void = { _ in }

    init(reader: ReaderViewController, overlays: [Overlay: NSViewController]) {
        self.reader = reader
        self.overlays = overlays
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let root = FlatView(Theme.background)
        for child in [reader, empty] + Array(overlays.values) {
            addChild(child)
            child.view.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(child.view)
            NSLayoutConstraint.activate([
                child.view.topAnchor.constraint(equalTo: root.topAnchor),
                child.view.bottomAnchor.constraint(equalTo: root.bottomAnchor),
                child.view.leadingAnchor.constraint(equalTo: root.leadingAnchor),
                child.view.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            ])
        }
        for controller in overlays.values { controller.view.isHidden = true }
        view = root
        apply()
    }

    // MARK: What shows

    /// An overview screen over the editor, or nil for the reader.
    func show(_ overlay: Overlay?) {
        loadViewIfNeeded()
        self.overlay = overlay
        for (kind, controller) in overlays { controller.view.isHidden = kind != overlay }
        update()
    }

    /// Brings the reader or the conversation into view: the conversation opens the Claude tool window.
    func reveal(_ pane: ReaderLayout.Focus) {
        if pane == .conversation, !conversationShown() { showConversation(true) }
        update()
    }

    /// View ▸ Reader Only: hide or show the Claude tool window.
    func toggleReaderOnly() {
        showConversation(!conversationShown())
        update()
    }

    /// True while the reader is showing and the conversation is not.
    var conversationHidden: Bool { overlay == nil && visible.reader && !visible.conversation }

    /// Works out what shows: the reader while it has tabs, the conversation while its tool window shows.
    func update() {
        guard isViewLoaded else { return }
        let next = ReaderLayout.Visible(reader: reader.hasTabs, conversation: conversationShown())
        let changed = next != visible
        visible = next
        apply()
        if changed { onVisibilityChange?() }
    }

    private func apply() {
        let covered = overlay != nil
        reader.view.isHidden = covered || !visible.reader
        empty.view.isHidden = covered || visible.reader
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
