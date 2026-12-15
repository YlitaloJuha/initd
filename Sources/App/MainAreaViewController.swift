import AppKit
import SwiftUI

/// The editor owns the centre, including when there are no open documents. The right
/// column contains the conversation and its tabs, independent of the active file.
final class MainAreaViewController: NSViewController {
    enum Overlay: Hashable { case welcome }
    let editor: EditorViewController
    let conversation: NSViewController
    private let welcome: NSViewController
    private let column = TabbedColumnView(fill: Theme.background)
    var showsSessionTabs = false {
        didSet { column.showsTop = showsSessionTabs }
    }

    private(set) var overlay: Overlay?
    private(set) var visible = ReaderLayout.Visible(reader: false, conversation: false)
    var onVisibilityChange: (() -> Void)?
    var chatShown: () -> Bool = { false }
    var showChat: (Bool) -> Void = { _ in }

    init(editor: EditorViewController, sessionTabs: SessionTabStrip, chat: NSViewController, welcome: NSViewController) {
        self.editor = editor
        self.welcome = welcome
        let host = NSViewController()
        self.conversation = host
        super.init(nibName: nil, bundle: nil)
        host.addChild(chat)
        let body = FrameHostView(fill: Theme.background)
        body.host(chat.view)
        column.top = sessionTabs
        column.body = body
        column.showsTop = false
        host.view = column
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let root = FrameHostView(fill: Theme.background)
        for child in [editor, welcome] {
            addChild(child)
            root.host(child.view)
        }
        welcome.view.isHidden = true
        view = root
    }

    func show(_ overlay: Overlay?) {
        loadViewIfNeeded()
        self.overlay = overlay
        welcome.view.isHidden = overlay == nil
        editor.view.isHidden = overlay != nil
        update()
    }

    func reveal(_ pane: ReaderLayout.Focus) {
        if pane == .conversation, !chatShown() { showChat(true) }
        update()
    }

    func toggleReaderOnly() { showChat(!chatShown()) }
    var conversationHidden: Bool { !chatShown() }

    func update() {
        guard isViewLoaded else { return }
        let next = ReaderLayout.Visible(reader: editor.reader.hasTabs && overlay == nil, conversation: chatShown())
        guard next != visible else { return }
        visible = next
        onVisibilityChange?()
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

/// The central editor: the reader (tabs, breadcrumb, document) and, after Split Right, a second group beside it
/// (`EditorGroupsController`); or the ways in while no file is open.
final class EditorViewController: NSViewController {
    let reader: ReaderViewController
    let groups: EditorGroupsController
    let scratch = EditorScratch()

    init(reader: ReaderViewController) {
        self.reader = reader
        groups = EditorGroupsController(primary: reader)
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let root = FrameHostView(fill: Theme.background)
        for child in [groups, scratch] {
            addChild(child)
            root.host(child.view)
        }
        view = root
        update()
    }

    /// The groups while the reader has tabs (the right group never has tabs without it), the empty state otherwise.
    func update() {
        guard isViewLoaded else { return }
        groups.view.isHidden = !reader.hasTabs
        if !reader.hasTabs, let root = reader.rootPath {
            scratch.show(root)
        } else {
            scratch.view.isHidden = true
        }
    }
}

/// A strip on each edge, the central editor and a status bar along the foot.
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
