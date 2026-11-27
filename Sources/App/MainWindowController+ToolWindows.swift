import AppKit
import Carbon.HIToolbox

/// The JetBrains-style frame around the editor: tool windows and their strips, the main toolbar's widgets, ⇧⇧ for
/// search everywhere, and the run widget. The rules for which tool window shows are `ToolWindowLayout` (Core).
///
///   -open tool:<name>          show a tool window (files, changes, sessions, chat, pins, browser, run, problems)
///   -open hidetool:<side>      hide a side (left, right, bottom)
///   -open searchfield          press the toolbar's search field (opens the palette)
///   -open doubleshift          tap Shift twice, as the key monitor would see it
///   -open runwidget            press the run widget's ▶
///   -open runmenu:<file>       the run widget's menu as text, one item a line
extension MainWindowController {
    func wireToolWindows() {
        tools.onChange = { [weak self] layout in self?.applyToolWindows(layout, animate: true) }
        stripActions.toggle = { [weak self] tool in self?.toggleTool(tool) }
        stripActions.pullRequests = { [weak self] in self?.togglePullRequests() }

        // The conversation is the centre; code opens in the editor tool window on the right.
        main.editorShown = { [weak self] in self?.tools.layout.isShown(.editor) ?? false }
        main.showEditor = { [weak self] show in
            guard let self else { return }
            if show { self.tools.layout.show(.editor) } else if self.tools.layout.isShown(.editor) { self.tools.layout.hide(.right) }
        }
        // Code that picks a left tab by `store.mode` (Go ▸ Files, Reveal in Files) shows that tool window.
        store.$mode.sink { [weak self] mode in
            guard let self, self.tools.layout[.left] != Self.tool(for: mode) else { return }
            self.tools.layout.show(Self.tool(for: mode))
        }.store(in: &bag)
        store.$selectedID.sink { [weak self] id in self?.tools.showingPullRequests = id == WorkspaceStore.pullRequestsID }.store(in: &bag)

        runOutput.onStop = { [weak self] in self?.runs.stopAll() }
        wireToolbar()
        wireDoubleShift()
        applyToolWindows(tools.layout, animate: false)
        DispatchQueue.main.async { [weak self] in self?.applyDefaultSizes() }
    }

    // MARK: Showing tool windows

    func showTool(_ tool: ToolWindow) {
        tools.layout.show(tool)
    }

    /// A strip button: shows the tool, or hides its side when it already shows.
    func toggleTool(_ tool: ToolWindow) {
        tools.layout.toggle(tool)
    }

    /// The strip's pull requests button: the PR screen in the editor island, or back to the repo.
    private func togglePullRequests() {
        if store.showingPullRequests, let repo = store.activeRepo {
            store.selectedID = repo.id
        } else {
            showPullRequests(nil)
        }
    }

    static func tool(for mode: WorkspaceStore.SidebarMode) -> ToolWindow {
        switch mode {
        case .files: return .files
        case .changes: return .changes
        case .repos: return .sessions
        case .branches: return .branches
        case .pullRequests: return .pullRequests
        }
    }

    private static func mode(for tool: ToolWindow) -> WorkspaceStore.SidebarMode? {
        switch tool {
        case .files: return .files
        case .changes: return .changes
        case .sessions: return .repos
        case .branches: return .branches
        case .pullRequests: return .pullRequests
        default: return nil
        }
    }

    /// Puts a layout on screen: each side's panel shows its tool, or folds away when it has none.
    private func applyToolWindows(_ layout: ToolWindowLayout, animate: Bool) {
        if let left = layout[.left], let mode = Self.mode(for: left), store.mode != mode { store.mode = mode }
        rightPanel.show(layout[.right])
        bottomPanel.show(layout[.bottom])
        let opensBottom = layout[.bottom] != nil && bottomItem.isCollapsed
        let opensRight = layout[.right] != nil && rightItem.isCollapsed
        // The editor's first opening is not animated: the animation would end at the old width, over the one we set.
        let sizesRight = opensRight && !rightSized
        for (item, shown) in [(sidebarItem, layout[.left] != nil), (rightItem, layout[.right] != nil), (bottomItem, layout[.bottom] != nil)] where item.isCollapsed == shown {
            let still = sizesRight && item === rightItem
            if animate, !Theme.reduceMotion, !still { item.animator().isCollapsed = !shown } else { item.isCollapsed = !shown }
        }
        if opensBottom, !bottomSized {
            bottomSized = true
            DispatchQueue.main.async { [weak self] in self?.sizeBottomPanel() }
        }
        if opensRight, !rightSized {
            rightSized = true
            DispatchQueue.main.async { [weak self] in self?.sizeRightPanel() }
        }
        main.update()
    }

    /// The first time the window opens, before any size was kept, the left tool window takes its usual width.
    /// Screenshot runs (`-windowSize`) always start from it, so pictures do not depend on the last run. The right
    /// one starts folded away and gets its width when it first opens (`sizeRightPanel`).
    private func applyDefaultSizes() {
        let arguments = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)
        let key = "toolWindowsSized"
        guard !UserDefaults.standard.bool(forKey: key) || arguments["windowSize"] != nil,
              let split = (sidebarItem.viewController.parent as? NSSplitViewController)?.splitView else { return }
        UserDefaults.standard.set(true, forKey: key)
        window?.layoutIfNeeded()
        split.setPosition(Metric.leftPanelWidth, ofDividerAt: 0)
    }

    /// The editor opens at its usual share of the window, leaving the conversation its reading column.
    private func sizeRightPanel() {
        guard let split = (rightItem.viewController.parent as? NSSplitViewController)?.splitView else { return }
        window?.layoutIfNeeded()
        let width = max(Metric.rightPanelMin, (split.bounds.width * Metric.editorShare).rounded())
        split.setPosition(split.bounds.width - width - split.dividerThickness, ofDividerAt: 1)
    }

    private func sizeBottomPanel() {
        guard let split = (bottomItem.viewController.parent as? NSSplitViewController)?.splitView else { return }
        window?.layoutIfNeeded()
        split.setPosition(split.bounds.height - Metric.bottomPanelHeight - split.dividerThickness, ofDividerAt: 0)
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
        if model.repo != repo?.name { model.repo = repo?.name }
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
        guard main.overlay == nil, let tab = reader.active, tab.kind == .file, let repo = store.activeWorkingCopy,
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
            lines.append("sized \(UserDefaults.standard.bool(forKey: "toolWindowsSized")) split parent \(String(describing: sidebarItem.viewController.parent.map { type(of: $0) }))")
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
