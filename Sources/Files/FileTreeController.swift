import AppKit
import Carbon.HIToolbox
import Combine
import Quartz
import SwiftUI

/// The file tree: an `NSOutlineView` over `FileTreeModel`. It lives as long as the window's files model, so switching
/// sidebar tabs keeps its scroll position, selection and listed folders. Nothing here reads the disk on the main thread,
/// and nothing here takes keyboard focus unless the user asks (a click in the tree, or a "focus the tree" command).
@MainActor
final class FileTreeController: NSObject {
    let files: FilesModel
    let scrollView = NSScrollView()
    let outline = FileOutlineView()
    /// The folders pinned at the top while scrolling inside them, and the rows they stand for, outermost first.
    let sticky = StickyFoldersView()
    private(set) var stickyRows: [Int] = []
    private(set) var model: FileTreeModel?
    /// (title, command, working directory): runs a script and shows its output.
    var run: ((String, [String], URL) -> Void)?

    private var watcher: TreeWatcher?
    private var bag = Set<AnyCancellable>()
    private var typeSelect = TypeSelect()
    private var expanded = Set<String>()
    private var saveScheduled = false
    private var hovered: FileItem?
    private var pointerInside = false
    private var guidesShown = false
    /// The launch option `-open guides:always` keeps the indent guides on for screenshots.
    var guidesAlways = false { didSet { updateGuideVisibility() } }
    private var revealGeneration = 0
    private var animateDisclosure = false
    private var popover: NSPopover?
    private var gitRefresh: DispatchWorkItem?
    /// Measurements for the log and for launch actions: "first rows 4.2 ms (12 rows)".
    private(set) var timings: [String] = []

    private static let cellID = NSUserInterfaceItemIdentifier("FileTreeCell")
    private static let rowID = NSUserInterfaceItemIdentifier("FileTreeRow")
    /// File-system events are batched over this many seconds before folders are listed again.
    private static let eventLatency: TimeInterval = 0.3
    /// After the working tree changes, git is asked for the status once things settle.
    private static let gitRefreshDelay: TimeInterval = 1

    private static var instances: [ObjectIdentifier: FileTreeController] = [:]

    /// The one tree for a window's files model.
    static func shared(for files: FilesModel) -> FileTreeController {
        let key = ObjectIdentifier(files)
        if let existing = instances[key] { return existing }
        let made = FileTreeController(files: files)
        instances[key] = made
        return made
    }

    private init(files: FilesModel) {
        self.files = files
        super.init()
        setUpOutline()
        // Git status and the open file come from the files model.
        files.objectWillChange
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.refreshVisibleCells() }
            .store(in: &bag)
        files.$treeOpenPath
            .removeDuplicates()
            .receive(on: RunLoop.main)
            .sink { [weak self] path in self?.openPathChanged(path) }
            .store(in: &bag)
    }

    private func setUpOutline() {
        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("name"))
        column.resizingMask = .autoresizingMask
        outline.addTableColumn(column)
        outline.outlineTableColumn = column
        outline.headerView = nil
        outline.style = .plain
        outline.rowHeight = Metric.rowDense
        outline.intercellSpacing = .zero
        outline.indentationPerLevel = Metric.indent
        outline.indentationMarkerFollowsCell = false
        outline.autoresizesOutlineColumn = false
        outline.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        outline.backgroundColor = Theme.side
        outline.gridStyleMask = []
        outline.focusRingType = .none
        outline.selectionHighlightStyle = .regular
        outline.allowsMultipleSelection = false
        outline.allowsEmptySelection = true
        outline.allowsTypeSelect = false // our own, so it is tested and matches VS Code
        outline.usesAutomaticRowHeights = false
        outline.floatsGroupRows = false
        outline.dataSource = self
        outline.delegate = self
        outline.target = self
        outline.action = #selector(clicked(_:))
        outline.doubleAction = #selector(doubleClicked(_:))
        outline.tree = self
        // Drag a file out: Finder and other apps copy it, Terminal and text fields get its path. Never a move.
        outline.setDraggingSourceOperationMask(.copy, forLocal: false)
        outline.setDraggingSourceOperationMask(.copy, forLocal: true)
        outline.setAccessibilityLabel("Files")

        scrollView.documentView = outline
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.scrollerStyle = .overlay
        scrollView.borderType = .noBorder
        scrollView.drawsBackground = true
        scrollView.backgroundColor = Theme.side
        scrollView.automaticallyAdjustsContentInsets = false
        scrollView.contentInsets = NSEdgeInsets(top: 0, left: 0, bottom: Space.s, right: 0)
        scrollView.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(scrolled(_:)), name: NSView.boundsDidChangeNotification, object: scrollView.contentView)

        // Pinned folders float over the top of the tree; resizing the pane re-lays them out.
        sticky.onPress = { [weak self] slot in self?.stickyPressed(slot) }
        scrollView.addSubview(sticky)
        scrollView.postsFrameChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(resized(_:)), name: NSView.frameDidChangeNotification, object: scrollView)
    }

    // MARK: Showing a repo

    private var repositories: [String: Repo] = [:]
    private var statusByRepo: [String: TreeGitStatus] = [:]
    private var pendingStatus = Set<String>()
    private var invalidated = Set<String>()
    private var pendingProbes = Set<String>()
    private var statusTask: Task<Void, Never>?

    func updateRepositories(_ repos: [Repo]) {
        let next = Dictionary(uniqueKeysWithValues: repos.map { ($0.id, $0) })
        statusByRepo = statusByRepo.filter { next[$0.key] != nil && next[$0.key] == repositories[$0.key] }
        repositories = next
        pendingStatus = pendingStatus.intersection(next.keys)
        refreshVisibleCells()
    }

    /// The nearest repository wins, even when the parent is itself a repository.
    func repoForPath(_ path: String) -> Repo? {
        var ancestor = path
        while !ancestor.isEmpty {
            if let repo = repositories[ancestor] { return repo }
            if ancestor == "/" { break }
            ancestor = (ancestor as NSString).deletingLastPathComponent
        }
        if let repo = files.repo, repo.id == model?.repo.id, ReaderPaths.contains(repo.id, path) { return repo }
        return nil
    }

    /// Only visible repositories need badges. Query at most one at a time and
    /// let the regular Files model supply the active repository's status.
    private func requestStatus(_ repo: Repo) {
        guard statusByRepo[repo.id] == nil else { return }
        pendingStatus.insert(repo.id)
        guard statusTask == nil else { return }
        statusTask = Task { @MainActor [weak self] in
            guard let self else { return }
            defer { self.statusTask = nil }
            while let id = self.pendingStatus.first {
                guard let repo = self.repositories[id], self.files.repo?.id != id else {
                    self.pendingStatus.remove(id)
                    continue
                }
                let result = await Shell.run("git", ["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=all"], in: repo.url, timeout: 8)
                guard self.pendingStatus.remove(id) != nil, self.repositories[id] == repo else { continue }
                self.statusByRepo[id] = TreeGitStatus(result.ok ? result.output : "")
                self.refreshVisibleCells()
            }
        }
    }

    private func status(of item: FileItem) -> String? {
        guard let repo = repoForPath(item.path), let path = ReaderPaths.relative(item.path, to: repo.id) else { return nil }
        return repo.id == files.repo?.id ? files.status(of: path)?.status : statusByRepo[repo.id]?.files[path]
    }

    /// Shows a folder's tree. Cheap when nothing changed, so SwiftUI can call it on every update.
    func show(_ repo: Repo, showAll: Bool) {
        if let model, model.repo.id == repo.id, model.showAll == showAll { return }
        let start = CACurrentMediaTime()
        watcher = nil
        gitRefresh?.cancel()
        pendingProbes.removeAll()
        invalidated.removeAll()
        popover?.close()
        hovered = nil
        typeSelect.reset()
        revealGeneration += 1
        let model = FileTreeModel(repo: repo, showAll: showAll)
        self.model = model
        model.onSettled = { [weak self] in self?.runScript() }
        expanded = model.savedExpansion
        outline.reloadData()
        model.load(model.root) { [weak self] in
            guard let self, model === self.model else { return }
            let listed = CACurrentMediaTime()
            self.outline.reloadData()
            self.measure("first rows", since: start, listed: listed, rows: model.root.children?.count ?? 0)
            self.updateSticky()
            self.restoreExpansion(model.root, in: model)
            self.startWatching(model)
            self.openPathChanged(self.files.treeOpenPath)
        }
    }

    /// Opens the folders that were open last time, each as soon as it is listed.
    private func restoreExpansion(_ folder: FileItem, in model: FileTreeModel) {
        for child in folder.children ?? [] where child.isFolder && expanded.contains(child.path) {
            model.load(child) { [weak self] in
                guard let self, model === self.model else { return }
                self.expandNow(child)
                self.restoreExpansion(child, in: model)
            }
        }
    }

    // MARK: Watching the disk

    private func startWatching(_ model: FileTreeModel) {
        watcher = TreeWatcher(path: model.repo.url.path, latency: Self.eventLatency) { [weak self, weak model] events in
            guard let self, let model else { return }
            self.handle(events, in: model)
        }
    }

    private func handle(_ events: [TreeWatcher.Event], in model: FileTreeModel) {
        guard model === self.model, let watcher else { return }
        let root = model.repo.url.path
        let pairs = events.map { (path: $0.path, rescan: $0.rescan) }
        for path in TreeReload.folders(for: pairs, eventRoot: watcher.realPath, root: root, loaded: Set(model.loaded.keys)) {
            guard let folder = model.item(at: path) else { continue }
            model.relist(folder) { [weak self] removed, inserted in
                self?.applyChanges(removed: removed, inserted: inserted, in: folder, model: model)
            }
        }
        for event in events {
            guard let path = TreeReload.treePath(event.path, eventRoot: watcher.realPath, root: root) else { continue }
            let metadata = (path as NSString).lastPathComponent == ".git"
            guard metadata || TreeReload.touchesWorkTree(event.path, eventRoot: watcher.realPath, root: root) else { continue }
            let directory = metadata ? (path as NSString).deletingLastPathComponent : path
            if metadata || model.loaded[directory] != nil { pendingProbes.insert(directory) }
            if let repo = repoForPath(directory) { invalidated.insert(repo.id) }
        }
        if !pendingProbes.isEmpty || !invalidated.isEmpty { scheduleGitRefresh() }
    }

    /// Tells the outline which rows of a re-listed folder went and came. Rows that stayed keep their selection and
    /// their open folders.
    private func applyChanges(removed: IndexSet, inserted: IndexSet, in folder: FileItem, model: FileTreeModel) {
        guard model === self.model else { return }
        if !removed.isEmpty || !inserted.isEmpty {
            let parent: FileItem? = folder === model.root ? nil : folder
            let shown = parent.map { outline.row(forItem: $0) >= 0 } ?? true
            if parent == nil || (shown && outline.isItemExpanded(parent)) {
                outline.beginUpdates()
                outline.removeItems(at: removed, inParent: parent, withAnimation: [])
                outline.insertItems(at: inserted, inParent: parent, withAnimation: [])
                outline.endUpdates()
                // A folder that comes back (a branch switch, say) opens again if it was open.
                for index in inserted {
                    if let child = folder.children?[index], child.isFolder, expanded.contains(child.path) {
                        model.load(child) { [weak self] in self?.expandNow(child) }
                    }
                }
            } else {
                // A closed folder, or one inside a closed folder: reload the nearest folder the outline shows, so it
                // never holds stale rows when it opens.
                var ancestor: FileItem? = folder
                while let current = ancestor, current !== model.root, outline.row(forItem: current) < 0 { ancestor = current.parent }
                outline.reloadItem(ancestor === model.root ? nil : ancestor, reloadChildren: true)
            }
            if let hovered, outline.row(forItem: hovered) < 0 { self.hovered = nil }
        }
        refreshVisibleCells()
        updateAllGuides()
        updateSticky()
    }

    private func scheduleGitRefresh() {
        gitRefresh?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self, let controller = MainWindowController.owning(self.files) else { return }
            let changed = self.invalidated
            self.invalidated.removeAll()
            controller.store.recheck(self.pendingProbes)
            self.pendingProbes.removeAll()
            for id in changed { self.statusByRepo[id] = nil }
            if let active = self.files.repo, changed.contains(active.id) { controller.refreshChanges() }
            self.refreshVisibleCells()
        }
        gitRefresh = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.gitRefreshDelay, execute: work)
    }

    // MARK: Expanding and collapsing

    private func item(atRow row: Int) -> FileItem? {
        row >= 0 && row < outline.numberOfRows ? outline.item(atRow: row) as? FileItem : nil
    }

    var selectedItem: FileItem? { item(atRow: outline.selectedRow) }

    /// Whether File ▸ Run and Run with Parameters… apply to the selected row. A script not yet read counts as able
    /// to, since the command waits for the reading; asking starts it.
    var selectionState: (runs: Bool, takesParameters: Bool) {
        guard let item = selectedItem, item.kind == .file, Runnable.mightRun(item.name) else { return (false, false) }
        _ = model?.runnable(for: item, detected: {}) // asking starts the reading
        // Every script can run with arguments: the ones it declares as fields, any others typed.
        return (true, true)
    }

    /// Opens a listed folder without row animation (big folders would crawl); unlisted ones open once listed.
    private func expandNow(_ item: FileItem) {
        guard item.isFolder else { return }
        guard item.children != nil else {
            model?.load(item) { [weak self] in self?.expandNow(item) }
            return
        }
        guard !outline.isItemExpanded(item) else { return }
        withoutAnimation { outline.expandItem(item) }
    }

    private func withoutAnimation(_ change: () -> Void) {
        NSAnimationContext.beginGrouping()
        NSAnimationContext.current.duration = 0
        change()
        NSAnimationContext.endGrouping()
    }

    /// A click anywhere on a folder row, Space, Return, → and ←: the chevron turns, the rows appear at once.
    func toggle(_ item: FileItem) {
        guard item.isFolder else { return }
        animateDisclosure = true
        defer { animateDisclosure = false }
        if outline.isItemExpanded(item) {
            withoutAnimation { outline.collapseItem(item) }
        } else if item.children != nil {
            withoutAnimation { outline.expandItem(item) }
        } else {
            model?.load(item) { [weak self] in
                guard let self else { return }
                self.animateDisclosure = true
                self.expandNow(item)
                self.animateDisclosure = false
            }
        }
    }

    /// Closes every folder and forgets which were open. The selection moves to its top-level folder.
    func collapseAll() {
        let top = selectedItem.map { item -> FileItem in
            var current = item
            while let parent = current.parent, parent !== model?.root { current = parent }
            return current
        }
        withoutAnimation { outline.collapseItem(nil, collapseChildren: true) }
        expanded.removeAll()
        saveExpansion()
        if let top { select(outline.row(forItem: top)) }
        updateAllGuides()
        updateSticky()
    }

    private func saveExpansion() {
        guard !saveScheduled else { return }
        saveScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.saveScheduled = false
            self.model?.savedExpansion = self.expanded
        }
    }

    // MARK: Opening

    /// A click or Return: folders open or close, files show in the reader.
    func activate(_ item: FileItem) {
        if item.isFolder { toggle(item) } else if !item.isNote { open(item, keep: true) }
    }

    /// Shows a file in the reader. `keep` (double-click, Return) asks the reader to keep it rather than preview it.
    func open(_ item: FileItem, keep: Bool) {
        guard item.kind == .file else { return }
        NotificationCenter.default.post(name: .openFile, object: item.url, userInfo: keep ? ["keep": true] : nil)
    }

    @objc private func clicked(_ sender: Any?) {
        guard let item = item(atRow: outline.clickedRow), !item.isNote else { return }
        typeSelect.reset()
        activate(item)
    }

    @objc private func doubleClicked(_ sender: Any?) {
        // The first click already opened or closed a folder; a second one must not undo it.
        guard let item = item(atRow: outline.clickedRow), item.kind == .file else { return }
        open(item, keep: true)
    }

    // MARK: Keys

    /// Maps a key press to a `TreeKey` (the same values the `treekey:` launch action sends) or to type-to-select.
    func handleKey(_ event: NSEvent) -> Bool {
        let flags = event.modifierFlags.intersection([.command, .control, .option, .shift])
        let command = flags.contains(.command)
        switch Int(event.keyCode) {
        case kVK_UpArrow: return perform(command ? .left : .up)
        case kVK_DownArrow: return perform(command ? .open : .down)
        case kVK_LeftArrow: return perform(command ? .collapseAll : .left)
        case kVK_RightArrow: return command ? false : perform(.right)
        case kVK_Home: return perform(.home)
        case kVK_End: return perform(.end)
        case kVK_PageUp: return perform(.pageUp)
        case kVK_PageDown: return perform(.pageDown)
        case kVK_Return, kVK_ANSI_KeypadEnter:
            // ⌃↩ opens the row's menu from the keyboard: Run, Run with Parameters, Reveal, Copy Path…
            if flags.contains(.control) { return showMenuForSelection() }
            return perform(.open)
        case kVK_F10 where flags.contains(.shift): return showMenuForSelection()
        case kVK_Escape:
            guard QLPreviewPanel.sharedPreviewPanelExists(), QLPreviewPanel.shared().isVisible else { return false }
            QLPreviewPanel.shared().orderOut(nil)
            return true
        case kVK_Space where !typeSelect.isTyping(at: ProcessInfo.processInfo.systemUptime):
            return perform(.space)
        default: break
        }
        guard !command, !flags.contains(.control), let text = event.characters, !text.isEmpty,
              text.unicodeScalars.allSatisfy({ !CharacterSet.controlCharacters.contains($0) && !(0xF700...0xF8FF).contains($0.value) })
        else { return false }
        typeAhead(text)
        return true
    }

    /// Does what a tree key does. Keys and the `treekey:` launch action both come here.
    @discardableResult
    func perform(_ key: TreeKey) -> Bool {
        typeSelect.reset()
        let selected = outline.selectedRow >= 0 ? outline.selectedRow : nil
        let move = TreeNavigation.move(key, selected: selected, count: outline.numberOfRows, pageSize: pageSize, row: treeRow, parent: parentRow)
        switch move {
        case .none: break
        case .select(let row): select(row)
        case .expand(let row), .collapse(let row), .toggle(let row): if let item = item(atRow: row) { toggle(item) }
        case .open(let row): if let item = item(atRow: row) { open(item, keep: true) }
        case .quickLook(let row): if item(atRow: row) != nil { toggleQuickLook() }
        case .collapseAll: collapseAll()
        }
        return true
    }

    /// Type-to-select over the visible rows.
    func typeAhead(_ text: String) {
        let selected = outline.selectedRow >= 0 ? outline.selectedRow : nil
        let found = typeSelect.type(text, at: ProcessInfo.processInfo.systemUptime, count: outline.numberOfRows, current: selected) { [weak self] row in
            self?.item(atRow: row)?.name ?? ""
        }
        if let found { select(found) }
    }

    private var pageSize: Int { max(1, Int(outline.visibleRect.height / Metric.rowDense) - 1) }

    private func treeRow(_ row: Int) -> TreeRow {
        let item = item(atRow: row)
        return TreeRow(level: outline.level(forRow: row), isFolder: item?.isFolder == true, isExpanded: item.map { outline.isItemExpanded($0) } ?? false)
    }

    private func parentRow(_ row: Int) -> Int? {
        guard let item = item(atRow: row), let parent = outline.parent(forItem: item) else { return nil }
        let index = outline.row(forItem: parent)
        return index >= 0 ? index : nil
    }

    /// Selects a row and brings it into view. Never takes keyboard focus.
    func select(_ row: Int) {
        guard row >= 0, row < outline.numberOfRows else { return }
        outline.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
        outline.scrollRowToVisible(row)
    }

    /// Moves keyboard focus to the tree (Go ▸ Files, or the `treefocus` launch action), selecting the open file or the
    /// first row if nothing is selected.
    func focus() {
        if outline.selectedRow < 0, outline.numberOfRows > 0 { select(0) }
        outline.window?.makeFirstResponder(outline)
    }

    func focusChanged() {
        if let row = outline.selectedRowIndexes.first, let view = outline.rowView(atRow: row, makeIfNecessary: false) { view.needsDisplay = true }
        if !outline.hasFocus { typeSelect.reset() }
        updateGuideVisibility()
    }

    // MARK: Reveal

    private func openPathChanged(_ openPath: String?) {
        guard var path = openPath, !path.isEmpty else { return }
        if path.hasPrefix("diff:") { path = String(path.dropFirst("diff:".count)) }
        reveal(path)
    }

    /// Opens a file's folders, selects it and scrolls it to the middle if it was out of view. Keyboard focus stays
    /// where it is. Folders that are not listed yet are listed first; `then` runs with the row once it shows.
    func reveal(_ relativePath: String, then: ((FileItem) -> Void)? = nil) {
        guard let model else { return }
        revealGeneration += 1
        let generation = revealGeneration
        let folders = TreeReload.ancestors(of: relativePath).map { ($0 as NSString).lastPathComponent }
        let name = (relativePath as NSString).lastPathComponent
        func step(_ index: Int, _ folder: FileItem) {
            model.load(folder) { [weak self] in
                guard let self, generation == self.revealGeneration, model === self.model else { return }
                if folder !== model.root { self.expandNow(folder) }
                let wanted = index < folders.count ? folders[index] : name
                guard let next = folder.children?.first(where: { !$0.isNote && $0.name == wanted }) else { return }
                if index < folders.count, next.isFolder {
                    step(index + 1, next)
                } else {
                    self.selectAndCentre(next)
                    then?(next)
                }
            }
        }
        step(0, model.root)
    }

    private func selectAndCentre(_ item: FileItem) {
        let row = outline.row(forItem: item)
        guard row >= 0 else { return }
        outline.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
        outline.layoutSubtreeIfNeeded()
        let rect = outline.rect(ofRow: row), visible = outline.visibleRect
        guard !visible.contains(rect) else { return }
        let top = min(max(0, rect.midY - visible.height / 2), max(0, outline.bounds.height - visible.height))
        scrollView.contentView.scroll(to: NSPoint(x: 0, y: top))
        scrollView.reflectScrolledClipView(scrollView.contentView)
    }

    // MARK: Cells

    private func makeCell() -> FileTreeCell {
        if let cell = outline.makeView(withIdentifier: Self.cellID, owner: self) as? FileTreeCell { return cell }
        let cell = FileTreeCell()
        cell.identifier = Self.cellID
        return cell
    }

    private func configure(_ cell: FileTreeCell, _ item: FileItem) {
        cell.item = item
        var state = FileTreeCellState()
        state.name = item.name
        state.url = item.url
        state.isFolder = item.isFolder
        state.isNote = item.isNote
        state.isSkipped = item.isSkipped
        state.isExpanded = item.isFolder && outline.isItemExpanded(item)
        var runnable: Runnable?
        if let model, !item.isNote {
            if let repo = repoForPath(item.path) {
                let active = repo.id == files.repo?.id
                if !active { requestStatus(repo) }
                if repo.id == item.path {
                    state.name += "  ·  " + (repo.branch ?? "Git")
                    state.folderChanged = active ? !files.changes.isEmpty || !files.conflicts.isEmpty : statusByRepo[repo.id]?.files.isEmpty == false
                } else if item.isFolder, let path = ReaderPaths.relative(item.path, to: repo.id) {
                    state.folderChanged = active ? files.folderHasChanges(path) : statusByRepo[repo.id]?.folders.contains(path) == true
                } else if let letter = status(of: item) {
                    state.status = (letter, Self.color(forStatus: letter))
                }
            }
            runnable = model.runnable(for: item) { [weak self, weak item] in
                if let item { self?.refreshCell(for: item) }
            }
        }
        if let runnable {
            state.canRun = !runnable.takesParameters || runnable.kind == .python
            state.takesParameters = runnable.takesParameters
        }
        cell.configure(state)
        cell.onPress = { [weak self, weak item] in if let item { self?.activate(item) } }
        cell.onRun = { [weak self, weak item] in if let item { self?.runFile(item) } }
        cell.onParameters = { [weak self, weak item] in if let item { self?.showParameters(item) } }
        cell.customActions = accessibilityActions(for: item, state: state)
    }

    private func accessibilityActions(for item: FileItem, state: FileTreeCellState) -> [NSAccessibilityCustomAction] {
        guard !item.isNote else { return [] }
        var actions: [NSAccessibilityCustomAction] = []
        func add(_ name: String, _ perform: @escaping (FileItem) -> Void) {
            actions.append(NSAccessibilityCustomAction(name: name) { [weak item] in
                guard let item else { return false }
                perform(item)
                return true
            })
        }
        if state.canRun { add("Run") { [weak self] in self?.runFile($0) } }
        if state.canRun || state.takesParameters { add("Run with parameters") { [weak self] in self?.showParameters($0) } }
        add("Reveal in Finder") { NSWorkspace.shared.activateFileViewerSelecting([$0.url]) }
        add("Copy path") { [weak self] in self?.copy($0.path) }
        return actions
    }

    static func color(forStatus status: String) -> NSColor {
        switch status {
        case "U", "A": return Theme.added
        case "D", "!": return Theme.removed // `!`: a merge conflict
        default: return Theme.modified
        }
    }

    private func refreshCell(for item: FileItem) {
        let row = outline.row(forItem: item)
        guard row >= 0, let cell = outline.view(atColumn: 0, row: row, makeIfNecessary: false) as? FileTreeCell else { return }
        configure(cell, item)
    }

    /// Git status or run detection changed: redraw what shows, without touching the rows.
    private func refreshVisibleCells() {
        outline.enumerateAvailableRowViews { rowView, _ in
            if let cell = (rowView as? FileTreeRowView)?.cell, let item = cell.item { self.configure(cell, item) }
        }
        for row in sticky.rows where !row.isHidden {
            if let item = row.cell.item { configure(row.cell, item) }
        }
    }

    // MARK: Hover and indent guides

    func pointerMoved(to point: NSPoint?) {
        pointerInside = point != nil
        // Under a pinned folder the row beneath is covered, so it does not light up.
        let covered = point.map { !sticky.isHidden && sticky.bounds.contains(outline.convert($0, to: sticky)) } ?? false
        let row = point.map { covered ? -1 : outline.row(at: $0) } ?? -1
        setHovered(item(atRow: row).flatMap { $0.isNote ? nil : $0 })
        updateGuideVisibility()
    }

    /// Forces the hover state of a row (the `hover:` launch action), since screenshots cannot move the pointer.
    func setHovered(_ item: FileItem?) {
        guard item !== hovered else { return }
        if let old = hovered { rowView(for: old)?.isHovered = false }
        hovered = item
        if let item { rowView(for: item)?.isHovered = true }
    }

    private func rowView(for item: FileItem) -> FileTreeRowView? {
        let row = outline.row(forItem: item)
        return row >= 0 ? outline.rowView(atRow: row, makeIfNecessary: false) as? FileTreeRowView : nil
    }

    @objc private func scrolled(_ note: Notification) {
        updateSticky()
        guard pointerInside, let window = outline.window else { return }
        pointerMoved(to: outline.convert(window.mouseLocationOutsideOfEventStream, from: nil))
    }

    @objc private func resized(_ note: Notification) { updateSticky() }

    // MARK: Sticky folders

    /// Pins the folders that hold the rows at the top, as `StickyFolders` decides. Cheap: it runs on every scroll.
    func updateSticky() {
        let height = Metric.rowDense
        let visible = scrollView.contentView.bounds
        let maxRows = min(Metric.stickyFolders, Int(visible.height / height / 3))
        let layout = model == nil ? StickyFolders.Layout() : StickyFolders.layout(
            top: Double(visible.minY / height), count: outline.numberOfRows, maxRows: maxRows,
            row: treeRow, parent: parentRow, end: lastRow(inFolder:))
        // At the top edge of the clip view, whichever way up the scroll view is.
        let clip = scrollView.contentView.frame
        let shown = (CGFloat(layout.rows.count) - CGFloat(layout.push)) * height
        sticky.frame = NSRect(x: clip.minX, y: scrollView.isFlipped ? clip.minY : clip.maxY - shown, width: clip.width, height: shown)
        stickyRows = layout.rows
        sticky.update(count: layout.rows.count, push: CGFloat(layout.push)) { slot, row in
            guard let item = item(atRow: layout.rows[slot]) else { return }
            row.level = outline.level(forRow: layout.rows[slot])
            if row.cell.item !== item || row.cell.state.isExpanded != outline.isItemExpanded(item) { configure(row.cell, item) }
        }
    }

    /// The last visible row inside an open folder: its last child, that child's last child while open, and so on.
    private func lastRow(inFolder row: Int) -> Int {
        guard var last = item(atRow: row) else { return row }
        while outline.isItemExpanded(last), let child = last.children?.last { last = child }
        let index = outline.row(forItem: last)
        return index >= 0 ? index : row
    }

    /// A click on a pinned folder scrolls the tree so the folder sits in its slot, with its own folders still pinned
    /// above it, and selects it. Keyboard focus stays where it is.
    func stickyPressed(_ slot: Int) {
        guard slot < stickyRows.count else { return }
        let row = stickyRows[slot]
        let height = Metric.rowDense
        let limit = max(0, outline.bounds.height - scrollView.contentView.bounds.height)
        let y = min(limit, CGFloat(StickyFolders.scrollTarget(row: row, slot: slot)) * height)
        outline.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
        scrollView.contentView.scroll(to: NSPoint(x: 0, y: y))
        scrollView.reflectScrolledClipView(scrollView.contentView)
    }

    /// Scrolls so `rows` rows of the tree are above the top (the `treescroll:` launch action).
    func scroll(toRow rows: Double) {
        outline.layoutSubtreeIfNeeded()
        let limit = max(0, outline.bounds.height - scrollView.contentView.bounds.height)
        scrollView.contentView.scroll(to: NSPoint(x: 0, y: min(limit, CGFloat(rows) * Metric.rowDense)))
        scrollView.reflectScrolledClipView(scrollView.contentView)
        updateSticky()
    }

    /// Guides show while the pointer is over the tree or it has keyboard focus, fading over `Motion.reveal`.
    private func updateGuideVisibility() {
        let show = guidesAlways || pointerInside || outline.hasFocus
        guard show != guidesShown else { return }
        guidesShown = show
        NSAnimationContext.runAnimationGroup { context in
            context.duration = Motion.reveal
            context.timingFunction = CAMediaTimingFunction(name: .linear)
            outline.enumerateAvailableRowViews { rowView, _ in
                (rowView as? FileTreeRowView)?.guides.animator().alphaValue = show ? 1 : 0
            }
        }
    }

    private var activeFolder: FileItem? {
        let selected = outline.selectedRow >= 0 ? outline.selectedRow : nil
        let row = TreeNavigation.activeFolder(selected: selected, count: outline.numberOfRows, row: treeRow, parent: parentRow)
        return row.flatMap { item(atRow: $0) }
    }

    private func updateGuides(_ rowView: FileTreeRowView, row: Int, active: FileItem?) {
        guard let item = item(atRow: row) else { return }
        let level = outline.level(forRow: row)
        // The ancestor at each level, nearest last.
        var ancestors: [FileItem] = []
        var current = item.parent
        while let folder = current, folder !== model?.root {
            ancestors.insert(folder, at: 0)
            current = folder.parent
        }
        rowView.guides.lines = (0..<max(0, level)).map { depth in
            GuideView.Guide(
                x: Metric.treeLeading + CGFloat(depth) * Metric.indent + Metric.twistie / 2,
                active: depth < ancestors.count && ancestors[depth] === active
            )
        }
        rowView.guides.alphaValue = guidesShown ? 1 : 0
    }

    private func updateAllGuides() {
        let active = activeFolder
        outline.enumerateAvailableRowViews { rowView, row in
            if let rowView = rowView as? FileTreeRowView { self.updateGuides(rowView, row: row, active: active) }
        }
    }

    // MARK: Running

    private func runnable(for item: FileItem) -> Runnable? {
        model?.runnable(for: item) {}
    }

    /// Runs a file with its last values. Waits for run detection if the row has not been seen yet (a menu command).
    func runFile(_ item: FileItem) {
        model?.withRunnable(item) { [weak self] runnable in
            guard let self, let model = self.model else { return }
            let saved = UserDefaults.standard.stringArray(forKey: "run:" + item.path) ?? []
            self.run?(item.name, runnable.baseCommand(repo: model.repo.url) + saved, runnable.directory)
        }
    }

    /// The script's parameters as a form, beside its row.
    func showParameters(_ item: FileItem) {
        model?.withRunnable(item) { [weak self] runnable in self?.showParameters(item, runnable) }
    }

    private func showParameters(_ item: FileItem, _ runnable: Runnable) {
        guard let model else { return }
        let row = outline.row(forItem: item)
        guard row >= 0 else { return }
        popover?.close()
        let repo = model.repo
        let popover = NSPopover()
        popover.behavior = .transient
        let form = NSHostingController(rootView: ParameterForm(file: item.url, runnable: runnable, repo: repo) { [weak self, weak popover] arguments in
            popover?.close()
            self?.run?(item.name, runnable.baseCommand(repo: repo.url) + arguments, runnable.directory)
        })
        form.sizingOptions = [.preferredContentSize]
        popover.contentViewController = form
        outline.scrollRowToVisible(row)
        popover.show(relativeTo: outline.rect(ofRow: row), of: outline, preferredEdge: .maxX)
        self.popover = popover
    }

    // MARK: Context menu

    /// The row's menu: what you can do with a file or folder, in the Mac's usual order.
    func menu(forRow row: Int) -> NSMenu? {
        guard let item = item(atRow: row), !item.isNote, let model else { return nil }
        let menu = NSMenu()
        func add(_ title: String, _ action: Selector) {
            let entry = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            entry.target = self
            entry.representedObject = item
        }
        if item.isFolder {
            add(outline.isItemExpanded(item) ? "Collapse" : "Expand", #selector(menuToggle(_:)))
            add("Collapse All", #selector(menuCollapseAll(_:)))
            add("Open as Session Folder", #selector(menuSetRoot(_:)))
            add("Reveal in Finder", #selector(menuReveal(_:)))
            menu.addItem(.separator())
            add("Copy Path", #selector(menuCopyPath(_:)))
            add("Copy Relative Path", #selector(menuCopyRelativePath(_:)))
            menu.addItem(.separator())
            add("Ask Claude About This Folder", #selector(menuAsk(_:)))
        } else {
            add("Open", #selector(menuOpen(_:)))
            if status(of: item) != nil { add("Show Changes", #selector(menuShowChanges(_:))) }
            add("Quick Look", #selector(menuQuickLook(_:)))
            add("Reveal in Finder", #selector(menuReveal(_:)))
            if repoForPath(item.path) != nil { add("Show History", #selector(menuShowHistory(_:))) }
            menu.addItem(.separator())
            add("Copy Path", #selector(menuCopyPath(_:)))
            add("Copy Relative Path", #selector(menuCopyRelativePath(_:)))
            menu.addItem(.separator())
            add("Ask Claude About This File", #selector(menuAsk(_:)))
            add("Pin Beside the Conversation", #selector(menuPin(_:)))
            if let runnable = runnable(for: item) {
                menu.addItem(.separator())
                if !runnable.takesParameters || runnable.kind == .python { add("Run", #selector(menuRun(_:))) }
                // Always: a script that declares no parameters still takes arguments, typed in the form.
                add("Run with Parameters…", #selector(menuRunWithParameters(_:)))
            }
        }
        return menu
    }

    /// ⌃↩ or ⇧F10: the selected row's menu, under the row.
    @discardableResult
    func showMenuForSelection() -> Bool {
        let row = outline.selectedRow
        guard row >= 0, let menu = menu(forRow: row) else { return false }
        let rect = outline.rect(ofRow: row)
        menu.popUp(positioning: nil, at: NSPoint(x: rect.minX + Metric.treeLeading + Metric.twistie + IconSize.box, y: rect.maxY), in: outline)
        return true
    }

    private func menuItem(_ sender: Any?) -> FileItem? { (sender as? NSMenuItem)?.representedObject as? FileItem }

    @objc private func menuToggle(_ sender: Any?) { if let item = menuItem(sender) { toggle(item) } }
    @objc private func menuSetRoot(_ sender: Any?) {
        guard let item = menuItem(sender), item.isFolder else { return }
        MainWindowController.owning(files)?.store.setRoot(item.url)
    }

    @objc private func menuCollapseAll(_ sender: Any?) { collapseAll() }
    @objc private func menuOpen(_ sender: Any?) { if let item = menuItem(sender) { open(item, keep: true) } }
    @objc private func menuShowHistory(_ sender: Any?) {
        if let item = menuItem(sender) { NotificationCenter.default.post(name: .showFileHistory, object: item.url) }
    }
    @objc private func menuReveal(_ sender: Any?) { if let item = menuItem(sender) { NSWorkspace.shared.activateFileViewerSelecting([item.url]) } }
    @objc private func menuCopyPath(_ sender: Any?) { if let item = menuItem(sender) { copy(item.path) } }
    @objc private func menuRun(_ sender: Any?) { if let item = menuItem(sender) { runFile(item) } }
    @objc private func menuRunWithParameters(_ sender: Any?) { if let item = menuItem(sender) { showParameters(item) } }

    @objc private func menuCopyRelativePath(_ sender: Any?) {
        guard let item = menuItem(sender), let model else { return }
        copy(model.relativePath(item))
    }

    @objc private func menuShowChanges(_ sender: Any?) {
        guard let item = menuItem(sender), status(of: item) != nil else { return }
        MainWindowController.owning(files)?.openInReader(.diff, path: item.path, keep: true)
    }

    @objc private func menuQuickLook(_ sender: Any?) {
        guard let item = menuItem(sender) else { return }
        select(outline.row(forItem: item))
        toggleQuickLook()
    }

    @objc private func menuAsk(_ sender: Any?) {
        guard let item = menuItem(sender), let model else { return }
        MainWindowController.owning(files)?.askAbout(model.relativePath(item))
    }

    @objc private func menuPin(_ sender: Any?) {
        guard let item = menuItem(sender) else { return }
        MainWindowController.owning(files)?.pin(Pin(kind: .file, title: item.name, value: item.path))
    }

    private func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    // MARK: Quick Look

    /// Space on a file, as in Finder. The panel follows the selection while it is open.
    func toggleQuickLook() {
        let panel = QLPreviewPanel.shared()!
        if QLPreviewPanel.sharedPreviewPanelExists(), panel.isVisible {
            panel.orderOut(nil)
            return
        }
        if !outline.hasFocus { outline.window?.makeFirstResponder(outline) }
        panel.makeKeyAndOrderFront(nil)
        // The panel finds the tree through the key window. When the window is not key (the app is behind another),
        // there is none, so hand it the items directly.
        if panel.currentController == nil {
            panel.dataSource = self
            panel.delegate = self
            panel.reloadData()
        }
    }

    private var quickLookItem: FileItem? { selectedItem.flatMap { $0.kind == .file ? $0 : nil } }

    // MARK: Launch actions

    private var script: [() -> Void] = []

    /// Runs launch-action steps in order, each once the folders the previous one asked for are listed, as a person
    /// pressing keys would wait. Without this, "→ then ↓" moves on before the folder has opened.
    func script(_ step: @escaping () -> Void) {
        script.append(step)
        runScript()
    }

    private func runScript() {
        while !script.isEmpty, let model, model.listingsUnderWay == 0, model.root.children != nil {
            script.removeFirst()()
        }
    }

    // MARK: Measuring

    /// Records how long something took until its rows were laid out and drawn. `listed` is when the listing came back
    /// from the background, so the time on the main thread shows separately.
    func measure(_ what: String, since start: CFTimeInterval, listed: CFTimeInterval? = nil, rows: Int) {
        outline.layoutSubtreeIfNeeded()
        scrollView.displayIfNeeded()
        let now = CACurrentMediaTime()
        var line = String(format: "%@: %d rows in %.1f ms", what, rows, (now - start) * 1000)
        if let listed { line += String(format: " (%.1f ms on the main thread)", (now - listed) * 1000) }
        timings.append(line)
        NSLog("initd: tree %@", line)
    }

    /// Opens a folder by path, listing what it needs, and measures it (the `expand:` launch action).
    func expand(_ relativePath: String, measured: Bool) {
        let start = CACurrentMediaTime()
        reveal(relativePath) { [weak self] item in
            guard let self, item.isFolder else { return }
            self.model?.load(item) { [weak self] in
                guard let self else { return }
                let listed = CACurrentMediaTime()
                self.expandNow(item)
                if measured { self.measure("expanded " + relativePath, since: start, listed: listed, rows: item.children?.count ?? 0) }
            }
        }
    }
}

// MARK: - Data source and delegate

extension FileTreeController: NSOutlineViewDataSource, NSOutlineViewDelegate {
    func outlineView(_ outlineView: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int {
        guard let folder = (item as? FileItem) ?? model?.root else { return 0 }
        return folder.children?.count ?? 0
    }

    func outlineView(_ outlineView: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
        let folder = (item as? FileItem) ?? model?.root
        return folder?.children?[index] ?? FileItem(url: URL(fileURLWithPath: "/"), name: "", kind: .note, parent: nil)
    }

    func outlineView(_ outlineView: NSOutlineView, isItemExpandable item: Any) -> Bool {
        (item as? FileItem)?.isFolder == true
    }

    func outlineView(_ outlineView: NSOutlineView, viewFor tableColumn: NSTableColumn?, item: Any) -> NSView? {
        guard let item = item as? FileItem else { return nil }
        let cell = makeCell()
        configure(cell, item)
        return cell
    }

    func outlineView(_ outlineView: NSOutlineView, rowViewForItem item: Any) -> NSTableRowView? {
        if let row = outlineView.makeView(withIdentifier: Self.rowID, owner: self) as? FileTreeRowView { return row }
        let row = FileTreeRowView()
        row.identifier = Self.rowID
        return row
    }

    func outlineView(_ outlineView: NSOutlineView, didAdd rowView: NSTableRowView, forRow row: Int) {
        guard let rowView = rowView as? FileTreeRowView else { return }
        rowView.isHovered = hovered != nil && item(atRow: row) === hovered
        updateGuides(rowView, row: row, active: activeFolder)
    }

    func outlineView(_ outlineView: NSOutlineView, shouldSelectItem item: Any) -> Bool {
        (item as? FileItem)?.isNote != true
    }

    /// Every way of opening a folder passes here (clicks, keys, VoiceOver). An unlisted folder is listed first and
    /// opened when its rows are known.
    func outlineView(_ outlineView: NSOutlineView, shouldExpandItem item: Any) -> Bool {
        guard let item = item as? FileItem, item.isFolder else { return false }
        if item.children != nil { return true }
        model?.load(item) { [weak self] in self?.expandNow(item) }
        return false
    }

    func outlineViewItemDidExpand(_ notification: Notification) { expansionChanged(notification, expanded: true) }
    func outlineViewItemDidCollapse(_ notification: Notification) { expansionChanged(notification, expanded: false) }

    private func expansionChanged(_ notification: Notification, expanded isExpanded: Bool) {
        guard let item = notification.userInfo?["NSObject"] as? FileItem else { return }
        if isExpanded {
            expanded.insert(item.path)
            MainWindowController.owning(files)?.store.discover(item.url)
        } else { expanded.remove(item.path) }
        saveExpansion()
        let row = outline.row(forItem: item)
        if row >= 0, let cell = outline.view(atColumn: 0, row: row, makeIfNecessary: false) as? FileTreeCell {
            cell.setExpanded(isExpanded, animated: animateDisclosure)
        }
        updateAllGuides()
        updateSticky()
    }

    func outlineViewSelectionDidChange(_ notification: Notification) {
        updateAllGuides()
        if QLPreviewPanel.sharedPreviewPanelExists(), QLPreviewPanel.shared().isVisible { QLPreviewPanel.shared().reloadData() }
    }

    /// Dragging a row out carries the file itself and its path as text.
    func outlineView(_ outlineView: NSOutlineView, pasteboardWriterForItem item: Any) -> NSPasteboardWriting? {
        guard let item = item as? FileItem, !item.isNote else { return nil }
        let pasteboardItem = NSPasteboardItem()
        pasteboardItem.setString(item.url.absoluteString, forType: .fileURL)
        pasteboardItem.setString(item.path, forType: .string)
        return pasteboardItem
    }
}

// MARK: - Quick Look

extension FileTreeController: QLPreviewPanelDataSource, QLPreviewPanelDelegate {
    func numberOfPreviewItems(in panel: QLPreviewPanel!) -> Int { quickLookItem == nil ? 0 : 1 }

    func previewPanel(_ panel: QLPreviewPanel!, previewItemAt index: Int) -> QLPreviewItem! {
        quickLookItem?.url as NSURL?
    }

    /// Arrow keys in the panel move through the tree, as in Finder.
    func previewPanel(_ panel: QLPreviewPanel!, handle event: NSEvent!) -> Bool {
        guard event.type == .keyDown else { return false }
        return handleKey(event)
    }
}
