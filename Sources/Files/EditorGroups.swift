import AppKit

/// What the editor groups share, so a file open in both is one file: its `EditBuffer` (text, undo, unsaved state,
/// the save and disk-change rules), its crash backup, and which repos were checked for backups. Each group keeps its
/// own tabs, history, scroll place and loaded documents (`ReaderViewController`).
final class SharedEditing {
    var buffers: [String: EditBuffer] = [:]
    var backupWork: [String: DispatchWorkItem] = [:]
    var backupsChecked: Set<String> = []
    private var groups: [Weak] = []

    private struct Weak { weak var reader: ReaderViewController? }

    func join(_ reader: ReaderViewController) {
        groups.removeAll { $0.reader == nil || $0.reader === reader }
        groups.append(Weak(reader: reader))
    }

    /// The other groups than `reader`.
    func others(than reader: ReaderViewController) -> [ReaderViewController] {
        groups.compactMap(\.reader).filter { $0 !== reader }
    }

    /// Files open in the other groups' tabs: closing them in one group neither asks about their unsaved edits nor
    /// lets their buffer go.
    func openPaths(besides reader: ReaderViewController) -> Set<String> {
        others(than: reader).reduce(into: Set<String>()) { $0.formUnion($1.openFilePaths) }
    }

    /// The file in front of each group, `reader`'s included: their buffers stay while they are shown.
    func frontPaths(with reader: ReaderViewController) -> Set<String> {
        Set(([reader] + others(than: reader)).compactMap { $0.active?.kind == .file ? $0.active?.path : nil })
    }

    /// A buffer was let go (saved and pruned, reloaded, its edits not kept): a group still showing its text shows the
    /// file again, from a buffer of its own.
    func letGo(_ buffer: EditBuffer, by reader: ReaderViewController) {
        for other in others(than: reader) where other.document.buffer === buffer {
            other.forgetLoaded(buffer.path)
            other.reloadActive()
        }
    }
}

/// The editor tool window's groups, JetBrains style: the reader, and after Split Right (⌘\) a second group to its
/// right with its own tabs. The same file may be open in both, as one buffer (`SharedEditing`). The group last
/// clicked has the focus: files open there, and the menu commands act on it. A group whose last tab closes goes,
/// and the other takes the whole width; the right group's tabs are saved per repo like the left's, so a split comes
/// back after a relaunch.
final class EditorGroupsController: NSViewController, NSSplitViewDelegate {
    let primary: ReaderViewController
    /// The right group: made when first needed, shown while it has tabs.
    private(set) var secondary: ReaderViewController?
    private(set) var focused: ReaderViewController

    private let split = GroupSplitView()
    private let focusLine = FlatView(Theme.focusRing)
    private var monitor: Any?
    private var wired = false
    private var arranging = false
    private var halveWhenLaidOut = false

    /// The right group's tabs are saved under their own key, so the left's (`reader:`) load as they always have.
    static let secondaryStateKey = "reader.right:"

    init(primary: ReaderViewController) {
        self.primary = primary
        focused = primary
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    deinit {
        if let monitor { NSEvent.removeMonitor(monitor) }
    }

    override func loadView() {
        let container = NSView()
        split.isVertical = true
        split.dividerStyle = .thin
        split.delegate = self
        split.autoresizingMask = [.width, .height]
        addChild(primary)
        split.addArrangedSubview(primary.view)
        container.addSubview(split)
        focusLine.isHidden = true
        focusLine.setAccessibilityElement(false)
        container.addSubview(focusLine)
        view = container
        // Focus follows the click: a press anywhere in a group (its tabs, its breadcrumb, its text) makes it the one
        // the commands act on, before the press itself is handled.
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] event in
            self?.pressed(event)
            return event
        }
    }

    var isSplit: Bool { secondary.map { $0.isViewLoaded && $0.view.superview === split } ?? false }
    var groups: [ReaderViewController] { [primary] + (isSplit ? [secondary!] : []) }
    /// The group that is not in focus, while there are two.
    var other: ReaderViewController? { isSplit ? (focused === primary ? secondary : primary) : nil }

    // MARK: Both groups

    /// Shows a repo's tabs in both groups (`ReaderViewController.show(repo:)`).
    func show(repo: Repo?) {
        // Finish switching both groups before moving any tabs out of an empty group.
        arranging = true
        primary.show(repo: repo)
        if let repo, secondary != nil || UserDefaults.standard.data(forKey: Self.secondaryStateKey + repo.id) != nil {
            makeSecondary().show(repo: repo)
        }
        arranging = false
        arrange()
    }

    func saveNow() {
        primary.saveNow()
        secondary?.saveNow()
    }

    func refreshDecorations() {
        for group in groups { group.refreshDecorations() }
    }

    // MARK: Commands

    /// View ▸ Split Right: the tab in front opens in the right group too, which takes the focus.
    var canSplitRight: Bool { focused === primary && primary.active != nil }

    func splitRight() {
        guard canSplitRight, let tab = primary.active, let repo = primary.repo else { return }
        let right = makeSecondary()
        right.show(repo: repo)
        right.mutate { $0.open(tab.kind, path: tab.path, keep: true, compare: tab.compare); $0.setTopLine(tab.topLine) }
        arrange()
        focus(right)
    }

    /// Move Tab to Right Group / Left Group: the tab in front leaves its group for the other one, which takes the
    /// focus. Moving the right group's last tab out closes it.
    func canMoveTab(right: Bool) -> Bool {
        right ? focused === primary && primary.active != nil && (isSplit || primary.tabCount > 1) : isSplit && focused === secondary && secondary?.active != nil
    }

    func moveTab(right: Bool) {
        guard canMoveTab(right: right), let source = right ? Optional(primary) : secondary, let tab = source.active,
              let index = source.activeTabIndex, let repo = source.repo else { return }
        let target = right ? makeSecondary() : primary
        target.show(repo: repo)
        // Opened there before it closes here, so its buffer (and any unsaved edits) never leaves.
        target.mutate { $0.open(tab.kind, path: tab.path, keep: true, compare: tab.compare); $0.setTopLine(tab.topLine) }
        source.mutate { $0.close(index) }
        arrange()
        focus(target)
    }

    /// Close Group: the focused group's tabs close (asking first about unsaved edits in files the other group does
    /// not have open), and the other group takes the whole width.
    var canCloseGroup: Bool { isSplit }

    func closeGroup() {
        guard isSplit else { return }
        focused.closeAll()
    }

    /// Makes a group the one in focus: the commands act on it, and the window follows it (the status bar's path and
    /// caret, the file tree's selection), as it does when that group's tabs change.
    func focus(_ group: ReaderViewController) {
        guard group === primary || (group === secondary && isSplit) else { return }
        let changed = focused !== group
        focused = group
        placeFocusLine()
        guard changed else { return }
        group.updateCrumbs()
        group.document.textViewDidChangeSelection(Notification(name: NSTextView.didChangeSelectionNotification, object: group.document.textView))
        group.onChange?()
    }

    // MARK: Layout

    /// The right group shows while it has tabs. A left group left with no tabs takes the right group's, so there is
    /// never a lone group on the right.
    private func arrange() {
        loadViewIfNeeded()
        guard let secondary, !arranging else { return }
        arranging = true
        defer { arranging = false }
        if !primary.hasTabs, secondary.hasTabs {
            let tabs = secondary.state.tabs
            let active = secondary.state.active?.id
            primary.mutate { state in
                for tab in tabs {
                    state.open(tab.kind, path: tab.path, keep: true, compare: tab.compare)
                    state.setTopLine(tab.topLine)
                }
                if let active, let index = state.tabs.firstIndex(where: { $0.id == active }) { state.activate(index) }
            }
            secondary.mutate { $0.closeAll() }
        }
        let wanted = secondary.hasTabs
        if wanted, secondary.view.superview !== split {
            split.addArrangedSubview(secondary.view)
            halveWhenLaidOut = true
            view.needsLayout = true
            halve()
        } else if !wanted, secondary.view.superview === split {
            secondary.view.removeFromSuperview()
            if focused === secondary { focus(primary) }
        }
        placeFocusLine()
    }

    /// A line along the top of the focused group while there are two, so it is clear where a file will open.
    private func placeFocusLine() {
        guard isViewLoaded else { return }
        focusLine.isHidden = !isSplit
        guard isSplit else { return }
        let frame = split.convert(focused.view.frame, to: view)
        focusLine.frame = NSRect(x: frame.minX, y: view.isFlipped ? frame.minY : frame.maxY - Stroke.indicator, width: frame.width, height: Stroke.indicator)
    }

    /// A new split shares the width evenly, once there is a width: a split restored while the editor is folded away
    /// waits until it shows.
    private func halve() {
        guard halveWhenLaidOut, isSplit, split.bounds.width > Metric.rightPanelMin else { return }
        halveWhenLaidOut = false
        split.layoutSubtreeIfNeeded()
        split.setPosition(floor(split.bounds.width / 2), ofDividerAt: 0)
    }

    override func viewDidLayout() {
        super.viewDidLayout()
        halve()
        placeFocusLine()
    }

    func splitViewDidResizeSubviews(_ notification: Notification) {
        if halveWhenLaidOut { DispatchQueue.main.async { [weak self] in self?.halve() } }
        placeFocusLine()
    }

    /// Neither group is ever narrower than half the editor's least width.
    func splitView(_ splitView: NSSplitView, constrainMinCoordinate proposedMinimumPosition: CGFloat, ofSubviewAt dividerIndex: Int) -> CGFloat {
        max(proposedMinimumPosition, Metric.rightPanelMin / 2)
    }

    func splitView(_ splitView: NSSplitView, constrainMaxCoordinate proposedMaximumPosition: CGFloat, ofSubviewAt dividerIndex: Int) -> CGFloat {
        min(proposedMaximumPosition, splitView.bounds.width - Metric.rightPanelMin / 2)
    }

    private func pressed(_ event: NSEvent) {
        guard isSplit, event.window === view.window else { return }
        for group in groups where !group.view.isHiddenOrHasHiddenAncestor {
            if group.view.bounds.contains(group.view.convert(event.locationInWindow, from: nil)) {
                focus(group)
                return
            }
        }
    }

    // MARK: The right group

    /// The right group, made the first time: its tabs saved under their own key, the left group's buffers shared,
    /// and the window's callbacks as the left group has them, the path and caret only while it has the focus.
    @discardableResult
    private func makeSecondary() -> ReaderViewController {
        if let secondary { return secondary }
        let right = ReaderViewController()
        right.stateKeyPrefix = Self.secondaryStateKey
        right.editing = primary.editing
        right.workspace = primary.workspace
        primary.editing.join(primary)
        primary.editing.join(right)
        secondary = right
        addChild(right)
        // Its size before anything shows in it: code laid out at no width stays scrolled sideways under the gutter.
        right.view.frame = NSRect(x: 0, y: 0, width: max(split.bounds.width / 2, Metric.rightPanelMin / 2), height: split.bounds.height)
        right.view.layoutSubtreeIfNeeded()
        wire(right)
        return right
    }

    /// The window wired the left group (`MainWindowController.wireReader`); the right one gets the same, and both
    /// tell this controller when their tabs change.
    private func wire(_ right: ReaderViewController) {
        guard !wired else { return }
        wired = true
        // The groups are arranged first: a left group that just lost its last tab takes the right group's before the
        // window sees it empty (and folds the editor away).
        let changed = primary.onChange
        primary.onChange = { [weak self] in
            self?.arrange()
            changed?()
        }
        right.onChange = { [weak self] in
            self?.arrange()
            changed?()
        }
        let path = primary.onPath, status = primary.onStatus
        primary.onPath = { [weak self, weak primary] crumbs in if self?.focused === primary || self?.isSplit != true { path?(crumbs) } }
        right.onPath = { [weak self, weak right] crumbs in if self?.focused === right { path?(crumbs) } }
        primary.onStatus = { [weak self, weak primary] selection, language in if self?.focused === primary || self?.isSplit != true { status?(selection, language) } }
        right.onStatus = { [weak self, weak right] selection, language in if self?.focused === right { status?(selection, language) } }
        right.onAsk = primary.onAsk
        right.onPin = primary.onPin
        right.onShowConversation = primary.onShowConversation
        right.onRestoredEdits = primary.onRestoredEdits
        right.gitLetter = primary.gitLetter
        right.onLocalLink = primary.onLocalLink
        right.pullRequestTitle = primary.pullRequestTitle
        right.transcriptTitle = primary.transcriptTitle
        right.askForTurn = primary.askForTurn
        right.onSendComments = primary.onSendComments
        right.document.pullRequestView = primary.document.pullRequestView
        right.document.transcriptView = primary.document.transcriptView
        right.document.mergeView = primary.document.mergeView
    }
}

/// The line between the editor groups: one point, the border colour.
private final class GroupSplitView: NSSplitView {
    override var dividerThickness: CGFloat { Stroke.hairline }
    override var dividerColor: NSColor { Theme.border }
}
