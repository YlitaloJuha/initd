import AppKit
import Carbon.HIToolbox

/// The JetBrains-style frame around the editor: tool windows and their strips, the main toolbar's widgets, ⇧⇧ for
/// search everywhere, and the run widget. The rules for which tool window shows are `ToolWindowLayout` (Core).
///
///   -open tool:<name>          show a tool window (files, changes, branches, pullRequests, chat, pins, browser, run, problems)
///   -open hidetool:<side>      hide a side (left, right, bottom)
///   -open toolsizes:<l>,<s>,<b> drag the dividers: left width, right share of the window, bottom height
///   -open toolkey:<digit>      ⌘ and a digit through the main menu (⌘1 Project, ⌘0 Commit, …)
/// The layout and sizes are saved and restored on the next launch, except in screenshot runs with `-windowSize`.
///   -open searchfield          press the toolbar's search field (opens the palette)
///   -open doubleshift          tap Shift twice, as the key monitor would see it
///   -open runwidget            press the run widget's ▶
///   -open runmenu:<file>       the run widget's menu as text, one item a line
extension MainWindowController {
    func wireToolWindows() {
        tools.onChange = { [weak self] layout in
            self?.applyToolWindows(layout, animate: true)
            self?.saveToolWindows { $0.layout = layout }
        }
        stripActions.toggle = { [weak self] tool in self?.toggleTool(tool) }

        main.chatShown = { [weak self] in self?.tools.layout.isShown(.chat) ?? false }
        main.showChat = { [weak self] show in
            guard let self else { return }
            if show { self.tools.layout.show(.chat) } else if self.tools.layout.isShown(.chat) { self.tools.layout.hide(.right) }
        }
        // Code that picks a left tab by `store.mode` (Go ▸ Files, Reveal in Files) shows that tool window.
        // Not the value it holds now: that is the store's default, and the restored layout decides the left side.
        store.$mode.dropFirst().sink { [weak self] mode in
            guard let self, self.tools.layout[.left] != Self.tool(for: mode) else { return }
            self.tools.layout.show(Self.tool(for: mode))
        }.store(in: &bag)

        // Each run has its own tab in the Run window; Stop ends the one in front.
        runOutput.onStop = { [weak self] id in self?.runs.stop(id) }
        runOutput.runInfo = { [weak self] id in self?.runs.list.run(id) }
        runOutput.isRunning = { [weak self] id in self?.runs.isRunning(id) ?? false }
        wireToolbar()
        wireDoubleShift()
        applyToolWindows(tools.layout, animate: false)
        // A drag of a divider, or the window resizing, is saved once it settles.
        for split in [outerSplit, centreSplit].compactMap({ $0 }) {
            NotificationCenter.default.publisher(for: NSSplitView.didResizeSubviewsNotification, object: split)
                .sink { [weak self] _ in self?.scheduleSizeSave() }.store(in: &bag)
        }
    }

    // MARK: Remembering the layout

    private static let savedKey = "toolWindows"

    /// Screenshot runs (`-windowSize`) neither read nor write the saved layout, so pictures never depend on the last
    /// run and never change what the next ordinary launch opens with.
    static var remembersLayout: Bool {
        UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)["windowSize"] == nil
    }

    static var savedToolWindows: SavedToolWindows {
        remembersLayout ? SavedToolWindows.decode(UserDefaults.standard.data(forKey: savedKey)) : SavedToolWindows()
    }

    /// Saved at every change rather than at quit: the app can end without being asked to quit.
    private func saveToolWindows(_ change: (inout SavedToolWindows) -> Void) {
        guard Self.remembersLayout else { return }
        var saved = Self.savedToolWindows
        change(&saved)
        if let data = saved.encoded() { UserDefaults.standard.set(data, forKey: Self.savedKey) }
    }

    private func scheduleSizeSave() {
        sizeSave?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.saveSizes() }
        sizeSave = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5, execute: work)
    }

    /// Each shown side's size as it is now. A folded side keeps the size it had, and a side not yet given its size
    /// this launch has nothing of the user's to save.
    private func saveSizes() {
        saveToolWindows { saved in
            if leftSized, !sidebarItem.isCollapsed {
                saved.sizes.leftWidth = Double(sidebarItem.viewController.view.frame.width)
            }
            if rightSized, !rightItem.isCollapsed, let split = outerSplit, split.bounds.width > 0 {
                saved.sizes.editorShare = Double(rightItem.viewController.view.frame.width / split.bounds.width)
            }
            if bottomSized, !bottomItem.isCollapsed {
                saved.sizes.bottomHeight = Double(bottomItem.viewController.view.frame.height)
            }
        }
    }

    private var outerSplit: NSSplitView? { (sidebarItem.viewController.parent as? NSSplitViewController)?.splitView }
    private var centreSplit: NSSplitView? { (bottomItem.viewController.parent as? NSSplitViewController)?.splitView }

    // MARK: Showing tool windows

    func showTool(_ tool: ToolWindow) {
        tools.layout.show(tool)
    }

    /// A strip button: shows the tool, or hides its side when it already shows.
    func toggleTool(_ tool: ToolWindow) {
        tools.layout.toggle(tool)
    }

    // MARK: Tool-window shortcuts (View ▸ Tool Windows; the keys are `ToolWindow.shortcut`)

    // One action a tool, so each menu item has its own shortcut for the strip buttons' tooltips to show.
    @objc func toggleSessionsTool(_ sender: Any?) { toggleTool(.sessions) }
    @objc func toggleProjectTool(_ sender: Any?) { toggleTool(.files) }
    @objc func toggleCommitTool(_ sender: Any?) { toggleTool(.changes) }
    @objc func toggleBranchesTool(_ sender: Any?) { toggleTool(.branches) }
    @objc func togglePullRequestsTool(_ sender: Any?) { toggleTool(.pullRequests) }
    @objc func toggleChatTool(_ sender: Any?) { toggleTool(.chat) }
    @objc func togglePinsTool(_ sender: Any?) { toggleTool(.pins) }
    @objc func toggleBrowserTool(_ sender: Any?) { toggleTool(.browser) }
    @objc func toggleRunTool(_ sender: Any?) { toggleTool(.run) }
    @objc func toggleProblemsTool(_ sender: Any?) { toggleTool(.problems) }
    @objc func toggleFindInFilesTool(_ sender: Any?) { toggleTool(.findInFiles) }
    @objc func toggleUsagesTool(_ sender: Any?) { toggleTool(.usages) }
    @objc func toggleHistoryTool(_ sender: Any?) { toggleTool(.history) }

    static func toggleAction(for tool: ToolWindow) -> Selector {
        switch tool {
        case .findInFiles: return #selector(toggleFindInFilesTool(_:))
        case .sessions: return #selector(toggleSessionsTool(_:))
        case .files: return #selector(toggleProjectTool(_:))
        case .changes: return #selector(toggleCommitTool(_:))
        case .branches: return #selector(toggleBranchesTool(_:))
        case .pullRequests: return #selector(togglePullRequestsTool(_:))
        case .chat: return #selector(toggleChatTool(_:))
        case .pins: return #selector(togglePinsTool(_:))
        case .browser: return #selector(toggleBrowserTool(_:))
        case .run: return #selector(toggleRunTool(_:))
        case .problems: return #selector(toggleProblemsTool(_:))
        case .usages: return #selector(toggleUsagesTool(_:))
        case .history: return #selector(toggleHistoryTool(_:))
        }
    }

    /// The tool-window part of `validateMenuItem`: a tick on the ones that show; nil for other items.
    func validateToolWindowMenuItem(_ item: NSMenuItem) -> Bool? {
        guard let tool = ToolWindow.allCases.first(where: { Self.toggleAction(for: $0) == item.action }) else { return nil }
        item.state = tools.layout.isShown(tool) ? .on : .off
        return true
    }

    static func tool(for mode: WorkspaceStore.SidebarMode) -> ToolWindow {
        switch mode {
        case .sessions: return .sessions
        case .files: return .files
        case .changes: return .changes
        case .branches: return .branches
        case .pullRequests: return .pullRequests
        case .findInFiles: return .findInFiles
        }
    }

    private static func mode(for tool: ToolWindow) -> WorkspaceStore.SidebarMode? {
        switch tool {
        case .findInFiles: return .findInFiles
        case .sessions: return .sessions
        case .files: return .files
        case .changes: return .changes
        case .branches: return .branches
        case .pullRequests: return .pullRequests
        default: return nil
        }
    }

    /// Puts a layout on screen: each side's panel shows its tool, or folds away when it has none.
    private func applyToolWindows(_ layout: ToolWindowLayout, animate: Bool) {
        if let left = layout[.left], let mode = Self.mode(for: left), store.mode != mode { store.mode = mode }
        if layout.isShown(.chat) { RequirementsModel.shared.checkOnce() }
        rightPanel.show(layout[.right])
        bottomPanel.show(layout[.bottom])
        // Each side gets its size the first time it shows in a launch: the saved one, or the usual one. After that
        // the split keeps whatever the user drags it to.
        let sizesLeft = layout[.left] != nil && !leftSized
        let sizesRight = layout[.right] != nil && !rightSized
        let sizesBottom = layout[.bottom] != nil && !bottomSized
        for (item, shown) in [(sidebarItem, layout[.left] != nil), (rightItem, layout[.right] != nil), (bottomItem, layout[.bottom] != nil)] where item.isCollapsed == shown {
            // A side's first opening is not animated: the animation would end at the old size, over the one we set.
            let still = (sizesLeft && item === sidebarItem) || (sizesRight && item === rightItem) || (sizesBottom && item === bottomItem)
            if animate, !Theme.reduceMotion, !still { item.animator().isCollapsed = !shown } else { item.isCollapsed = !shown }
        }
        let sizes = Self.savedToolWindows.sizes
        if sizesLeft {
            leftSized = true
            DispatchQueue.main.async { [weak self] in self?.sizeLeftPanel(sizes) }
        }
        if sizesBottom {
            bottomSized = true
            DispatchQueue.main.async { [weak self] in self?.sizeBottomPanel(sizes) }
        }
        if sizesRight {
            rightSized = true
            DispatchQueue.main.async { [weak self] in self?.sizeRightPanel(sizes) }
        }
        main.update()
    }

    private func sizeLeftPanel(_ sizes: ToolWindowSizes) {
        guard let split = outerSplit else { return }
        window?.layoutIfNeeded()
        let width = sizes.leftWidth.map { min(max(CGFloat($0), Metric.leftPanelMin), Metric.leftPanelMax) } ?? Metric.leftPanelWidth
        split.setPosition(width.rounded(), ofDividerAt: 0)
    }

    /// The optional right panel starts narrower than the editor.
    private func sizeRightPanel(_ sizes: ToolWindowSizes) {
        guard let split = outerSplit else { return }
        window?.layoutIfNeeded()
        let share = sizes.clampedEditorShare.map { CGFloat($0) } ?? Metric.editorShare
        let width = max(Metric.rightPanelMin, (split.bounds.width * share).rounded())
        split.setPosition(split.bounds.width - width - split.dividerThickness, ofDividerAt: 1)
    }

    private func sizeBottomPanel(_ sizes: ToolWindowSizes) {
        guard let split = centreSplit else { return }
        window?.layoutIfNeeded()
        let height = max(Metric.bottomPanelMin, sizes.bottomHeight.map { CGFloat($0) } ?? Metric.bottomPanelHeight).rounded()
        split.setPosition(split.bounds.height - height - split.dividerThickness, ofDividerAt: 0)
    }

    // MARK: The main toolbar

    private func wireToolbar() {
        let model = toolbarModel
        model.onRepo = { [weak self] view in self?.popRepoMenu(below: view) }
        model.onBranch = { [weak self] view in self?.branches.popUp(below: view) }
        model.onRunMenu = { [weak self] view in self?.runMenu().popUp(below: view) }
        model.onRun = { [weak self] in self?.runConfiguration(nil) }
        model.onStop = { [weak self] in self?.stopRuns(nil) }
        model.onSearch = { [weak self] in self?.showPalette(nil) }

        let previous = branches.onChange
        branches.onChange = { [weak self] in
            previous?()
            self?.syncToolbar()
        }
        store.$selectedID.combineLatest(store.$repos).receive(on: RunLoop.main).sink { [weak self] _, _ in self?.syncToolbar() }.store(in: &bag)
        activity.$states.receive(on: RunLoop.main).sink { [weak self] _ in self?.syncToolbar() }.store(in: &bag)
        runs.$configurations.combineLatest(runs.$list).receive(on: RunLoop.main).sink { [weak self] _, _ in self?.syncToolbar() }.store(in: &bag)
        syncToolbar()
    }

    func syncToolbar() {
        let model = toolbarModel
        let repo = store.activeRepo
        runs.repoPath = store.activeWorkingCopy?.id ?? store.editorFolder?.id
        let label: String?
        if let repo, let root = store.root, store.repos.contains(where: { $0.name == repo.name && $0.id != repo.id }) {
            label = ReaderPaths.relative(repo.id, to: root.path) ?? repo.name
        } else {
            label = repo?.name ?? store.folder?.name
        }
        if model.repo != label { model.repo = label }
        if model.repoURL != store.activeWorkingCopy?.url { model.repoURL = store.activeWorkingCopy?.url }
        let others = activity.states.contains { $0.key != repo?.id && $0.value.state.needsYou }
        if model.otherRepoNeedsYou != others { model.otherRepoNeedsYou = others }
        if model.branch != branches.title { model.branch = branches.title }
        if model.branchIsReadOnly != branches.isViewingReadOnly { model.branchIsReadOnly = branches.isViewingReadOnly }
        let title = runs.configurations.selected?.title
        if model.runTitle != title { model.runTitle = title }
        if model.running != runs.list.running.count { model.running = runs.list.running.count }
    }

    // MARK: Search everywhere (⇧⇧)

    /// Shift tapped twice in this window opens the palette, as ⌘K does. The monitor watches, it never swallows a key.
    private func wireDoubleShift() {
        shiftMonitor = NSEvent.addLocalMonitorForEvents(matching: [.flagsChanged, .keyDown]) { [weak self] event in
            guard let self else { return event }
            if self.doubleShift.handle(Self.shiftEvent(event), at: event.timestamp), event.window === self.window, !self.palette.isVisible {
                self.showPalette(nil)
            }
            return event
        }
    }

    private static func shiftEvent(_ event: NSEvent) -> DoubleShift.Event {
        guard event.type == .flagsChanged, event.keyCode == UInt16(kVK_Shift) || event.keyCode == UInt16(kVK_RightShift),
              event.modifierFlags.intersection([.command, .control, .option, .function]).isEmpty
        else { return .other }
        return event.modifierFlags.contains(.shift) ? .shiftDown : .shiftUp
    }

    // MARK: The run widget

    /// The run widget's ▶: the chosen run configuration, or the open file when nothing has run yet.
    @objc func runConfiguration(_ sender: Any?) {
        if let configuration = runs.configurations.selected {
            runs.rerun(configuration)
        } else {
            runCurrentFile(nil)
        }
    }

    /// Runs the file in front in the reader, with the values it was last run with.
    @objc func runCurrentFile(_ sender: Any?) {
        guard let (runnable, repo) = currentRunnable() else { return NSSound.beep() }
        let saved = UserDefaults.standard.stringArray(forKey: "run:" + runnable.file.path) ?? []
        runs.run(title: runnable.file.lastPathComponent, command: runnable.baseCommand(repo: repo.url) + saved, in: runnable.directory)
    }

    /// The file in front, when it is something that runs.
    private func currentRunnable() -> (Runnable, Repo)? {
        guard main.overlay == nil, let tab = reader.active, tab.kind == .file, let repo = reader.gitRepo ?? store.editorFolder,
              Runnable.mightRun((tab.path as NSString).lastPathComponent), let runnable = Runnable(file: URL(fileURLWithPath: tab.path))
        else { return nil }
        return (runnable, repo)
    }

    /// The run configurations (picking one makes it what ▶ runs), then the open file, parameters and the output.
    func runMenu() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        let chosen = runs.configurations.selected
        for configuration in runs.configurations.items {
            let item = addAction(to: menu, configuration.title) { [weak self] in self?.runs.choose(configuration) }
            item.subtitle = configuration.command.map { ($0 as NSString).lastPathComponent }.joined(separator: " ")
            item.state = configuration == chosen ? .on : .off
        }
        if !runs.configurations.items.isEmpty { menu.addItem(.separator()) }
        let current = currentRunnable()
        let runFile = addAction(to: menu, "Run Current File") { [weak self] in self?.runCurrentFile(nil) }
        runFile.isEnabled = current != nil
        let parameters = addAction(to: menu, "Run Current File with Parameters…") { [weak self] in self?.runCurrentFileWithParameters() }
        parameters.isEnabled = current?.0.takesParameters == true
        menu.addItem(.separator())
        if !runs.list.running.isEmpty {
            addAction(to: menu, "Stop All") { [weak self] in self?.runs.stopAll() }
        }
        addAction(to: menu, "Show Run Output") { [weak self] in self?.showTool(.run) }
        return menu
    }

    /// The parameter form beside the open file's row in the project tree.
    private func runCurrentFileWithParameters() {
        guard let (runnable, repo) = currentRunnable(), let inside = ReaderPaths.relative(runnable.file.path, to: ReaderPaths.normal(repo.url.path)) else { return }
        showTool(.files)
        let tree = fileTree
        DispatchQueue.main.async { tree.script { tree.reveal(inside) { tree.showParameters($0) } } }
    }

    // MARK: Launch actions

    func toolWindowLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "tool":
            guard let tool = ToolWindow(rawValue: argument) else { break }
            showTool(tool)
        case "hidetool":
            guard let side = ToolWindow.Side(rawValue: argument) else { break }
            tools.layout.hide(side)
        case "toolsizes":
            // "toolsizes:<left width>,<right share>,<bottom height>": drags the dividers there, as the user would
            // (each side must show). Saved as a drag is.
            let values = argument.split(separator: ",").compactMap { Double($0) }
            guard values.count == 3 else { break }
            let sizes = ToolWindowSizes(leftWidth: values[0], editorShare: values[1], bottomHeight: values[2])
            // After a side that just opened has had its first size (queued by `applyToolWindows`).
            DispatchQueue.main.async { [weak self] in
                self?.sizeLeftPanel(sizes)
                self?.sizeRightPanel(sizes)
                self?.sizeBottomPanel(sizes)
            }
        case "toolkey":
            // "toolkey:<digit>": the main menu's ⌘ and digit item, run as its key would run it. A background launch
            // has no key window for the menu to send to, so it is sent to this window directly.
            func find(_ menu: NSMenu?) -> NSMenuItem? {
                for item in menu?.items ?? [] {
                    if item.keyEquivalent == argument, item.keyEquivalentModifierMask == .command, item.action != nil { return item }
                    if let found = find(item.submenu) { return found }
                }
                return nil
            }
            guard let item = find(NSApp.mainMenu), let action = item.action else { break }
            if validateMenuItem(item) { NSApp.sendAction(action, to: self, from: item) }
        case "searchfield":
            toolbarModel.onSearch?()
        case "doubleshift":
            // The events the key monitor sees for two taps of Shift, a tenth of a second apart.
            let now = ProcessInfo.processInfo.systemUptime
            var opened = false
            for (offset, event) in [DoubleShift.Event.shiftDown, .shiftUp, .shiftDown, .shiftUp].enumerated() {
                opened = doubleShift.handle(event, at: now + Double(offset) * 0.1) || opened
            }
            if opened { showPalette(nil) }
        case "runwidget":
            toolbarModel.onRun?()
        case "framereport":
            // "framereport:<file>": the window's and each island's frame, for checking the layout without a picture.
            var lines = ["window \(window.map { NSStringFromRect($0.frame) } ?? "-") content \(window?.contentView.map { NSStringFromRect($0.frame) } ?? "-")"]
            for (name, item) in [("left", sidebarItem), ("right", rightItem), ("bottom", bottomItem)] {
                lines.append("\(name) collapsed=\(item.isCollapsed) \(NSStringFromRect(item.viewController.view.frame))")
            }
            lines.append("editor \(NSStringFromRect(main.view.frame)) chat fitting \(NSStringFromSize(chat.view.fittingSize))")
            lines.append("sized left=\(leftSized) right=\(rightSized) bottom=\(bottomSized) saved \(Self.savedToolWindows.sizes)")
            try? (lines.joined(separator: "\n") + "\n").write(toFile: argument, atomically: true, encoding: .utf8)
        case "runmenu":
            let lines = runMenu().items.map { item -> String in
                if item.isSeparatorItem { return "---" }
                return [item.state == .on ? "✓" : " ", item.title, item.subtitle ?? "", item.isEnabled ? "" : "(disabled)"].filter { !$0.isEmpty }.joined(separator: " | ")
            }
            try? (lines.joined(separator: "\n") + "\n").write(toFile: argument, atomically: true, encoding: .utf8)
        default:
            return false
        }
        return true
    }
}
