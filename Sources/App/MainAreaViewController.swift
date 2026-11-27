import AppKit

/// The area beside the sidebar: the reader and the conversation side by side, or an overview screen over both.
///
/// The reader appears left of the conversation when a file is open and goes when the last tab closes, so the
/// conversation (and a permission prompt in it) stays in view while you read. Each keeps at least
/// `Metric.paneMinWidth`; when the area is too narrow for both, one shows at a time (`focus`) and the reader's
/// tab strip carries a chip that stands in for the conversation. View ▸ Reader Only hides the conversation on
/// purpose. The divider is the user's: its position is kept as a share of the width.
final class MainAreaViewController: NSViewController, NSSplitViewDelegate {
    enum Overlay: Hashable { case desk, home, homeRepo, health }

    let reader: ReaderViewController
    let chat: ChatViewController
    private let overlays: [Overlay: NSViewController]
    private let split = FlatSplitView()

    /// The overview screen in front, if any.
    private(set) var overlay: Overlay?
    /// Which pane shows when there is room for only one.
    private(set) var focus: ReaderLayout.Focus = .reader
    /// The user hid the conversation while reading (View ▸ Reader Only). Not kept between launches: the app always
    /// opens with Claude in view.
    private(set) var readerOnly = false
    private(set) var visible = ReaderLayout.Visible(reader: false, conversation: true)
    /// Called when the reader or the conversation appears or goes.
    var onVisibilityChange: (() -> Void)?

    private var share: Double {
        get { UserDefaults.standard.object(forKey: Self.shareKey) as? Double ?? 0.55 }
        set { UserDefaults.standard.set(newValue, forKey: Self.shareKey) }
    }

    private static let shareKey = "readerShare"

    init(reader: ReaderViewController, chat: ChatViewController, overlays: [Overlay: NSViewController]) {
        self.reader = reader
        self.chat = chat
        self.overlays = overlays
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let root = FlatView(Theme.background)
        split.isVertical = true
        split.dividerStyle = .thin
        split.delegate = self
        split.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(split)
        pin(split, to: root)
        for child in [reader, chat] as [NSViewController] {
            addChild(child)
            child.view.translatesAutoresizingMaskIntoConstraints = true
            split.addSubview(child.view)
        }
        for controller in overlays.values {
            addChild(controller)
            controller.view.translatesAutoresizingMaskIntoConstraints = false
            controller.view.isHidden = true
            root.addSubview(controller.view)
            pin(controller.view, to: root)
        }
        view = root
        apply()
    }

    private func pin(_ child: NSView, to parent: NSView) {
        NSLayoutConstraint.activate([
            child.topAnchor.constraint(equalTo: parent.topAnchor),
            child.bottomAnchor.constraint(equalTo: parent.bottomAnchor),
            child.leadingAnchor.constraint(equalTo: parent.leadingAnchor),
            child.trailingAnchor.constraint(equalTo: parent.trailingAnchor),
        ])
    }

    override func viewDidLayout() {
        super.viewDidLayout()
        update()
    }

    // MARK: What shows

    /// An overview screen over the whole area, or nil for the reader and the conversation.
    func show(_ overlay: Overlay?) {
        loadViewIfNeeded()
        self.overlay = overlay
        for (kind, controller) in overlays { controller.view.isHidden = kind != overlay }
        split.isHidden = overlay != nil
        update()
    }

    /// Brings the reader or the conversation into view. With room for both, that only undoes Reader Only.
    func reveal(_ pane: ReaderLayout.Focus) {
        focus = pane
        if pane == .conversation { setReaderOnly(false) }
        update()
    }

    /// View ▸ Reader Only: hide or show the conversation while reading. When only one pane fits, this switches
    /// between them instead.
    func toggleReaderOnly() {
        if fitsBoth {
            setReaderOnly(!readerOnly)
            focus = .reader
        } else {
            focus = focus == .reader ? .conversation : .reader
        }
        update()
    }

    /// True while the reader is showing and the conversation is not.
    var conversationHidden: Bool { overlay == nil && visible.reader && !visible.conversation }

    private func setReaderOnly(_ value: Bool) {
        readerOnly = value
    }

    private var fitsBoth: Bool {
        ReaderLayout.fitsBoth(width: Double(split.bounds.width), minimum: Double(Metric.paneMinWidth), divider: Double(split.dividerThickness))
    }

    /// Works out which panes show at the current width and lays them out.
    func update() {
        guard isViewLoaded else { return }
        let next = ReaderLayout.visible(
            width: Double(split.bounds.width), minimum: Double(Metric.paneMinWidth), divider: Double(split.dividerThickness),
            hasTabs: reader.hasTabs, readerOnly: readerOnly, focus: focus
        )
        let changed = next != visible
        visible = next
        apply()
        if changed { onVisibilityChange?() }
    }

    private func apply() {
        reader.view.isHidden = !visible.reader
        chat.view.isHidden = !visible.conversation
        layoutPanes()
    }

    private func layoutPanes() {
        let bounds = split.bounds
        let divider = split.dividerThickness
        switch (visible.reader, visible.conversation) {
        case (true, true):
            let width = CGFloat(ReaderLayout.readerWidth(total: Double(bounds.width), share: share, minimum: Double(Metric.paneMinWidth), divider: Double(divider)))
            reader.view.frame = NSRect(x: 0, y: 0, width: width, height: bounds.height)
            chat.view.frame = NSRect(x: width + divider, y: 0, width: max(0, bounds.width - width - divider), height: bounds.height)
        case (true, false):
            reader.view.frame = bounds
            chat.view.frame = NSRect(x: bounds.width, y: 0, width: 0, height: bounds.height)
        default:
            reader.view.frame = NSRect(x: 0, y: 0, width: 0, height: bounds.height)
            chat.view.frame = bounds
        }
        split.needsDisplay = true
    }

    // MARK: Split view

    func splitView(_ splitView: NSSplitView, resizeSubviewsWithOldSize oldSize: NSSize) {
        layoutPanes()
    }

    /// Only a drag of the divider gets here: keep both minimums, and remember the share.
    func splitView(_ splitView: NSSplitView, constrainSplitPosition proposedPosition: CGFloat, ofSubviewAt dividerIndex: Int) -> CGFloat {
        let width = splitView.bounds.width
        let position = min(max(proposedPosition, Metric.paneMinWidth), width - splitView.dividerThickness - Metric.paneMinWidth)
        if width > 0 { share = Double(position / width) }
        return position
    }

    func splitView(_ splitView: NSSplitView, shouldHideDividerAt dividerIndex: Int) -> Bool {
        !(visible.reader && visible.conversation)
    }

    func splitView(_ splitView: NSSplitView, canCollapseSubview subview: NSView) -> Bool {
        false
    }
}

/// The window's content: the panes above the status bar, which runs the full width of the window.
final class WindowRootViewController: NSViewController {
    private let split: NSSplitViewController
    private let statusBar: NSView
    private var statusHeight: NSLayoutConstraint?

    /// View ▸ Show Status Bar.
    var showsStatusBar = true {
        didSet {
            statusBar.isHidden = !showsStatusBar
            statusHeight?.constant = showsStatusBar ? Metric.statusBar : 0
        }
    }

    init(split: NSSplitViewController, status: StatusBarModel) {
        self.split = split
        statusBar = PaneHost(rootView: StatusBarView(model: status)).view
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        // The frame: the islands (the panes) sit on it a gap apart, the status bar runs along its foot.
        let root = FlatView(Theme.frame)
        addChild(split)
        for v in [split.view, statusBar] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        let height = statusBar.heightAnchor.constraint(equalToConstant: showsStatusBar ? Metric.statusBar : 0)
        statusHeight = height
        statusBar.isHidden = !showsStatusBar
        NSLayoutConstraint.activate([
            split.view.topAnchor.constraint(equalTo: root.topAnchor),
            split.view.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: Metric.islandGap),
            split.view.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -Metric.islandGap),
            split.view.bottomAnchor.constraint(equalTo: statusBar.topAnchor, constant: -Metric.islandGap),
            statusBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            statusBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            statusBar.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            height,
        ])
        view = root
    }
}
