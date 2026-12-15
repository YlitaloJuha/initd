import AppKit
import SwiftUI
import Combine
import Carbon.HIToolbox

/// One folder per window, with a persistent editor and optional panels on three edges.
final class MainWindowController: NSWindowController, NSToolbarDelegate {
    let store: WorkspaceStore
    let chat: ChatViewController
    let browser: BrowserViewController
    /// The left, right and bottom tool windows' places in the splits (MainWindowController+ToolWindows.swift).
    let sidebarItem: NSSplitViewItem
    let rightItem: NSSplitViewItem
    let bottomItem: NSSplitViewItem
    let rightPanel: ToolPanelHost
    let bottomPanel: ToolPanelHost
    let runOutput: RunOutputViewController
    /// Find usages, code navigation and recent places (MainWindowController+Navigation.swift).
    let usages: UsagesModel
    /// Refactor ▸ Rename (⇧F6): its preview shows in the Usages tool window (MainWindowController+Rename.swift).
    let rename: RenameModel
    /// One file's commits, the History tool window (MainWindowController+History.swift).
    let history: HistoryModel
    let navigation = NavigationState()
    /// The merge views of conflicted files (MainWindowController+Merge.swift).
    let merges = MergeCenter()
    let tools: ToolWindowState
    let stripActions: StripActions
    let toolbarModel = ToolbarModel()
    var doubleShift = DoubleShift()
    var shiftMonitor: Any?
    /// The bottom tool window gets its first height when it first opens; after that it keeps the user's.
    var bottomSized = false
    /// The right tool window (Chat, Pins or Browser) gets its width the first time it opens in a launch.
    var rightSized = false
    /// The left tool window gets its width the first time it opens in a launch, too (it may start hidden).
    var leftSized = false
    /// Saves the dragged sizes once a drag or a window resize settles (MainWindowController+ToolWindows.swift).
    var sizeSave: DispatchWorkItem?
    /// The open file's path, kept while the reader is out of view so the status bar can show it again.
    var readerPath: [Crumb] = []
    /// The central editor and the first-launch screen.
    let main: MainAreaViewController
    /// The editor groups and the untitled note when the last tab closes.
    let editor: EditorViewController
    /// The editor group in focus: the reader, or after Split Right the group last clicked (`EditorGroupsController`).
    /// Menu commands act on it and files open in it; what concerns both groups goes through `editor.groups`.
    var reader: ReaderViewController { editor.groups.focused }
    let root: WindowRootViewController
    /// The status bar's slots. Claude's slots are set by the packages that know them (see `StatusBarModel`).
    let status: StatusBarModel
    let runs: RunManager
    let activity: ActivityModel
    /// The Pull Requests tool window's lists, details and page (MainWindowController+PullRequests.swift).
    let pullRequests: PullRequestStore
    /// The repo's sessions as tabs above the conversation (MainWindowController+Sessions.swift).
    let sessionTabs: SessionTabStrip
    let files: FilesModel
    let pins: PinStore
    let branches = BranchController()
    let palette = PaletteController()
    let attention = Attention()
    /// One state per conversation, for every surface that says what needs you (see MainWindowController+NeedsYou.swift).
    var needsYou = NeedsYou.Tracker()
    /// True while a launch action fakes states: nothing counts as seen until it is done.
    var holdFront = false
    var bag = Set<AnyCancellable>()
    var pendingPrompt: String?
    private var displayedRoot: String?
    private var displayedGitTarget: Repo?
    private var displayedFile: String?
    var hotKey: GlobalHotKey?
    /// The reader's caret and language, shown in the status bar while the reader is in view.
    private var readerSelection: TextSelection?
    private var readerLanguage: String?

    init(store: WorkspaceStore) {
        let chat = ChatViewController()
        let browser = BrowserViewController()
        let runs = RunManager()
        let activity = ActivityModel()
        let pullRequests = PullRequestStore()
        let status = StatusBarModel()

        let files = FilesModel()
        let sidebar = PaneHost(rootView: SidebarView(store: store, files: files, runs: runs) { title, command, directory in
            runs.run(title: title, command: command, in: directory)
        })
        // A plain pane, not a system sidebar: no translucency, no wallpaper tint.
        let sidebarItem = NSSplitViewItem(viewController: sidebar)
        sidebarItem.minimumThickness = Metric.leftPanelMin
        sidebarItem.maximumThickness = Metric.leftPanelMax
        sidebarItem.canCollapse = true
        sidebarItem.holdingPriority = .defaultLow + 1

        // A folder is enough to start editing.
        let welcome = PaneHost(rootView: WorkspaceGate(workspace: store) { Color.themeBackground })
        let reader = ReaderViewController()
        reader.workspace = store
        let sessionTabs = SessionTabStrip()
        let editor = EditorViewController(reader: reader)
        let main = MainAreaViewController(editor: editor, sessionTabs: sessionTabs, chat: chat, welcome: welcome)
        let mainItem = NSSplitViewItem(viewController: main)
        mainItem.minimumThickness = Metric.paneMinWidth
        mainItem.holdingPriority = .defaultLow - 1

        // Below the editor: run output and problems.
        let runOutput = RunOutputViewController()
        let problems = PaneHost(rootView: ProblemsPanel(workspace: store, activity: activity) { result, repo in
            MainWindowController.owning(workspace: store)?.askHealthFix(result, in: repo)
        })
        let usages = UsagesModel()
        let rename = RenameModel()
        let history = HistoryModel()
        let bottomPanel = ToolPanelHost([.run: runOutput, .problems: problems, .usages: PaneHost(rootView: UsagesWindow(usages: usages, rename: rename)),
                                         .history: PaneHost(rootView: HistoryPanel(model: history))])
        let bottomItem = NSSplitViewItem(viewController: bottomPanel)
        bottomItem.minimumThickness = Metric.bottomPanelMin
        bottomItem.canCollapse = true
        bottomItem.holdingPriority = .defaultLow + 1

        // The editor above the bottom tool window, as one column between the left and right ones.
        let centre = IslandSplitViewController()
        centre.splitView = FlatSplitView()
        centre.splitView.isVertical = false
        centre.splitView.dividerStyle = .thick
        centre.splitViewItems = [mainItem, bottomItem]
        let centreItem = NSSplitViewItem(viewController: centre)
        centreItem.minimumThickness = Metric.paneMinWidth
        centreItem.holdingPriority = .defaultLow - 1

        // Chat, pins and browser share the right panel.
        let pins = PinStore()
        let pinned = PaneHost(rootView: PinsPanel(
            store: pins,
            openFile: { NotificationCenter.default.post(name: .openFile, object: $0) },
            openPage: { [weak browser] in browser?.load($0) }
        ))
        let rightPanel = ToolPanelHost([.chat: main.conversation, .pins: pinned, .browser: browser])
        let rightItem = NSSplitViewItem(viewController: rightPanel)
        rightItem.minimumThickness = Metric.rightPanelMin
        rightItem.canCollapse = true
        rightItem.holdingPriority = .defaultLow + 1

        let split = IslandSplitViewController()
        split.splitView = FlatSplitView()
        split.splitView.isVertical = true
        split.splitView.dividerStyle = .thick
        split.splitViewItems = [sidebarItem, centreItem, rightItem]

        let tools = ToolWindowState()
        // The tool windows as the last launch left them (sizes follow in `wireToolWindows`).
        if Self.remembersLayout { tools.layout = Self.savedToolWindows.layout.forLaunch() }
        let stripActions = StripActions()
        let leftStrip = PaneHost(rootView: ToolStrip(state: tools, top: [.files, .findInFiles, .changes, .branches, .sessions], bottom: [.run, .problems, .usages, .history],
                                                     toggle: { stripActions.toggle?($0) }))
        let rightStrip = PaneHost(rootView: ToolStrip(state: tools, top: [.chat, .pins, .browser], toggle: { stripActions.toggle?($0) }))
        let root = WindowRootViewController(split: split, leftStrip: leftStrip.view, rightStrip: rightStrip.view, status: status)
        let window = NSWindow(contentViewController: root)
        // Flat black chrome: the toolbar on the frame. The title stays out of it so the widgets never move; the repo
        // is the toolbar's first widget.
        window.appearance = Theme.appearance
        window.titlebarAppearsTransparent = true
        window.styleMask.insert(.fullSizeContentView)
        window.isOpaque = true
        window.backgroundColor = Theme.frame
        window.toolbarStyle = .unifiedCompact
        window.titleVisibility = .hidden
        window.title = "initd"
        window.subtitle = ""
        window.minSize = Metric.windowMin
        if !window.setFrameUsingName("initd.window") {
            window.setContentSize(NSSize(width: 1280, height: 800))
            window.center()
        }
        window.setFrameAutosaveName("initd.window")

        self.store = store
        self.chat = chat
        self.browser = browser
        self.sidebarItem = sidebarItem
        self.rightItem = rightItem
        self.bottomItem = bottomItem
        self.rightPanel = rightPanel
        self.bottomPanel = bottomPanel
        self.runOutput = runOutput
        self.usages = usages
        self.rename = rename
        self.history = history
        self.tools = tools
        self.stripActions = stripActions
        self.main = main
        self.editor = editor
        self.root = root
        self.status = status
        self.runs = runs
        self.activity = activity
        self.pullRequests = pullRequests
        self.sessionTabs = sessionTabs
        self.files = files
        self.pins = pins
        super.init(window: window)

        let toolbar = NSToolbar(identifier: "initd.main")
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        toolbar.centeredItemIdentifiers = [Self.searchToolbarItem]
        window.toolbar = toolbar
        root.showsStatusBar = Self.statusBarWanted

        // `-browserURL http://localhost:5173` opens the browser tool window on launch.
        if let url = UserDefaults.standard.string(forKey: "browserURL") {
            browser.load(url)
            tools.layout.show(.browser)
        }
        // `-initialPrompt "…"` sends a first message once a repo is selected (for scripts and testing).
        pendingPrompt = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)["initialPrompt"] as? String

        wire()
        wireReader()
        wireStatusBar()
        wireToolWindows() // strips, panels, toolbar widgets and ⇧⇧: MainWindowController+ToolWindows.swift
        applyLaunchOptions()

        // ⌃⌥Space from anywhere: bring initd forward with search-or-ask open.
        if !UserDefaults.standard.bool(forKey: "background") {
            hotKey = GlobalHotKey(keyCode: kVK_Space, modifiers: controlKey | optionKey) { [weak self] in
                guard let self else { return }
                NSApp.activate(ignoringOtherApps: true)
                self.window?.makeKeyAndOrderFront(nil)
                self.palette.toggle(over: self.window)
            }
        }

        store.$root.removeDuplicates().receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.showSelection() }.store(in: &bag)
        store.$repos.receive(on: RunLoop.main).sink { [weak self] _ in
            guard let self else { return }
            self.chat.migrateSessions(repos: self.store.sessionLocations, pins: self.pins)
            self.fileTree.updateRepositories(self.store.repos)
            self.followFile(force: true)
            self.syncGitTarget()
        }.store(in: &bag)
        store.$selectedID.removeDuplicates().receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.syncGitTarget() }.store(in: &bag)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private func wire() {
        NotificationCenter.default.addObserver(forName: .askClaude, object: nil, queue: .main) { [weak self] note in
            guard let prompt = note.object as? String else { return }
            self?.ask(prompt, remote: note.userInfo?["remote"] as? Bool ?? false)
        }
        // Shortcuts actions.
        NotificationCenter.default.addObserver(forName: .intentAsk, object: nil, queue: .main) { [weak self] note in
            guard let self, let name = note.userInfo?["repo"] as? String, let message = note.userInfo?["message"] as? String,
                  let repo = self.store.repos.first(where: { $0.name.caseInsensitiveCompare(name) == .orderedSame })
            else { return }
            self.store.selectedID = repo.id
            DispatchQueue.main.async {
                self.main.reveal(.conversation)
                self.chat.showRepo(repo)
                self.chat.send(message)
            }
        }
        browser.onPin = { [weak self] address, title in self?.pin(Pin(kind: .page, title: title, value: address)) }

        // What Claude is doing is shown by the status bar and, while the conversation is out of view, by the
        // reader's chip; no longer in the window subtitle.
        chat.onStatus = { [weak self] _ in self?.updateConversationChip() }
        chat.onActivity = { [weak self] in
            self?.activityChanged() // also redraws the reader's chip
            self?.refreshChanges() // Claude may have edited files
        }
        store.$mode.receive(on: RunLoop.main).sink { [weak self] _ in self?.refreshChanges() }.store(in: &bag)
        // Notifications come from the needs-you states (one per change into a state that wants attention, never twice),
        // so the chat's own `onAttention` is not used for them.
        wireNeedsYou()

        attention.onAnswer = { [weak self] id, allow in self?.chat.answer(allow: allow, conversationID: id) }
        attention.onOpen = { [weak self] id in self?.open(conversation: id) }

        branches.onSwitched = { [weak self] in self?.store.refresh() }
        branches.onViewOwn = { [weak self] in
            guard let self, let repo = self.store.selected else { return }
            self.chat.showRepo(repo)
        }
        branches.onViewReadOnly = { [weak self] branch in
            guard let self, let repo = self.store.selected else { return }
            self.chat.showReadOnly(repo, ref: branch.name, author: branch.author)
        }

        // Script output goes to the Run tool window, which comes forward as a run starts.
        runs.onOutput = { [weak self] id, line, links in self?.runOutput.append(line, links: links, to: id) }
        runs.onStart = { [weak self] _ in self?.showTool(.run) }
        runs.onLocalURL = { [weak self] url, id in
            guard let self else { return }
            // Each run's server gets a browser tab of its own, named after the run.
            self.browser.open(url, title: self.runs.list.run(id)?.label, newTab: true)
            self.showTool(.browser)
        }

        palette.provider = { [weak self] in self?.paletteItems() ?? [] }
        palette.onAsk = { [weak self] text in
            guard let self else { return }
            DispatchQueue.main.async { self.ask(text) }
        }
        wireClaudeStatus() // composer controls, pins sent, Claude's status slots: MainWindowController+Status.swift
        wireSessions() // the session tabs and the repo menu: MainWindowController+Sessions.swift
        wireInitdTools() // the tools sessions use to see open files and run scripts: MainWindowController+InitdTools.swift
        wireRunProblems() // errors and warnings runs print: MainWindowController+RunProblems.swift
    }

    /// Only choosing another folder switches the editor's saved state and default thread.
    func showSelection() {
        guard let folder = store.folder else {
            showOverview(.welcome, title: "initd")
            return
        }
        guard folder.id != displayedRoot else { return }
        displayedRoot = folder.id
        displayedFile = nil
        window?.title = folder.name
        chat.migrateSessions(repos: [folder], pins: pins)
        chat.showRepo(folder)
        store.sessionWorkingCopy = Self.ownWorkingCopy(of: chat.current, showingRepo: true)
        main.show(nil)
        editor.groups.show(repo: store.editorFolder)
        syncSessionTabs()
        syncOpenPath()
        syncGitTarget()
        pins.activeKey = chat.current?.target.id
        updateFileStatus()
        if let prompt = pendingPrompt {
            pendingPrompt = nil
            main.reveal(.conversation)
            chat.send(prompt)
        }
    }

    /// The active tab selects a Git target without replacing the tree, editor or conversation.
    private func followFile(force: Bool = false) {
        guard store.sessionWorkingCopy == nil, reader.repo?.id == store.folder?.id else { return }
        let tab = reader.active
        guard force || displayedFile != tab?.path else { return }
        displayedFile = tab?.path
        if let tab, tab.path.hasPrefix("/") {
            let url = URL(fileURLWithPath: tab.path)
            store.discover(tab.kind == .review ? url : url.deletingLastPathComponent())
            let id = store.owner(of: tab.path)?.id
            if store.selectedID != id { store.selectedID = id }
        } else if !force || tab != nil {
            store.selectedID = nil
        }
        syncGitTarget()
    }

    private func syncGitTarget() {
        let target = store.activeWorkingCopy
        syncToolbar()
        guard displayedGitTarget != target else { return }
        displayedGitTarget = target
        branches.show(target)
        refreshChanges()
        for group in editor.groups.groups {
            if let tab = group.active, group.loaded?.id == tab.id { group.refreshGutter(for: tab) }
        }
    }

    /// The worktree of a session on its own branch, as a repo for the reader, Files and git; nil otherwise.
    static func ownWorkingCopy(of conversation: Conversation?, showingRepo: Bool) -> Repo? {
        guard showingRepo, let conversation, conversation.record.hasOwnWorkingCopy else { return nil }
        let url = conversation.target.workingCopy
        return Repo(url: url, branch: RepoScan.branch(of: url) ?? conversation.record.branch, nameOverride: conversation.target.repo.name)
    }

    /// Explicitly opened worktree sessions retain their own working copy.
    func followWorkingCopy() {
        let place = Self.ownWorkingCopy(of: chat.current, showingRepo: store.folder != nil)
        guard place != store.sessionWorkingCopy else { return }
        store.sessionWorkingCopy = place
        editor.groups.show(repo: store.editorFolder)
        followFile(force: true)
        syncOpenPath()
        syncGitTarget()
    }

    /// An overview screen takes the conversation's place; the repo's conversation waits behind it, and its session
    /// tabs stay above it (none in front) to go back to.
    func showOverview(_ overlay: MainAreaViewController.Overlay, title: String) {
        main.show(overlay)
        syncSessionTabs()
        window?.title = title
        branches.show(nil)
        updateFileStatus()
    }

    /// File navigation leaves the current conversation intact.
    func ask(_ prompt: String, remote: Bool = false) {
        guard store.folder != nil else { return }
        showSelection()
        main.reveal(.conversation)
        let message: String
        if prompt == GitPolicy.commit || prompt == GitPolicy.pullRequest {
            guard let target = store.activeWorkingCopy,
                  let workingCopy = chat.current?.target.workingCopy,
                  ReaderPaths.contains(workingCopy.path, target.id) else { return }
            message = "Work only in the Git repository at \(target.id). Run all Git commands there.\n\n" + prompt
        } else {
            message = prompt
        }
        chat.send(message, remote: remote)
    }

    /// Adds something to the pinned list of the conversation in front. The Pins tool window comes forward only when
    /// the right side is empty: it never takes Claude's place.
    func pin(_ pin: Pin) {
        pins.activeKey = chat.current?.target.id ?? store.activeRepo.map { $0.id + "@" }
        pins.add(pin)
        if tools.layout[.right] == nil { showTool(.pins) }
    }

    /// Session ▸ Pin Selection: keep the selected text of the conversation in view.
    @objc func pinSelection(_ sender: Any?) {
        let text = chat.selectedText
        guard !text.isEmpty else { return }
        pin(Pin(kind: .quote, title: "From " + (chat.current?.target.repo.name ?? "the conversation"), value: String(text.prefix(1200))))
    }

    func refreshChanges() {
        let repo = store.activeWorkingCopy
        Task { @MainActor in
            guard self.store.activeWorkingCopy == repo else { return }
            await files.refresh(repo)
            guard self.store.activeWorkingCopy == repo else { return }
            // A new repo's refresh forgets the open path; the reader still knows it.
            self.syncOpenPath()
            self.editor.groups.refreshDecorations()
            let behind = await Self.behind(repo)
            if self.store.activeWorkingCopy == repo { self.status.behind = behind }
        }
    }

    /// Commits on the remote branch that are not here yet.
    private static func behind(_ repo: Repo?) async -> Int {
        guard let repo else { return 0 }
        let result = await Shell.run("git", ["rev-list", "--count", "HEAD..@{upstream}"], in: repo.url)
        return result.ok ? Int(result.output.trimmingCharacters(in: .whitespacesAndNewlines)) ?? 0 : 0
    }

    func open(conversation id: String) {
        guard let record = chat.sessions.record(id) else { return }
        window?.makeKeyAndOrderFront(nil)
        openSession(record)
    }

    /// Any conversation started, stopped, began waiting, or came into or out of view.
    func activityChanged() {
        syncNeedsYou()
    }

    func shutdown() {
        editor.scratch.flush()
        editor.groups.saveNow()
        keepFoldsForQuit()
        chat.terminateAll()
        // The app is about to go: the runs' child processes are found and ended now, not after it has gone.
        runs.stopAll(beforeQuitting: true)
    }

    // MARK: Reader

    private func wireReader() {
        NotificationCenter.default.addObserver(forName: .openFile, object: nil, queue: .main) { [weak self] note in
            guard let self, let file = note.object as? URL else { return }
            let info = note.userInfo ?? [:]
            self.openInReader(.file, path: file.path, keep: info["keep"] as? Bool ?? false, line: info["line"] as? Int, anchor: info["anchor"] as? String,
                              column: info["column"] as? Int)
        }
        // Diffs come with a path inside the active repo.
        NotificationCenter.default.addObserver(forName: .openDiff, object: nil, queue: .main) { [weak self] note in
            guard let self, let path = note.object as? String, let repo = self.store.activeWorkingCopy else { return }
            self.openInReader(.diff, path: repo.url.appendingPathComponent(path).path, keep: note.userInfo?["keep"] as? Bool ?? false)
        }
        NotificationCenter.default.addObserver(forName: .revealInFiles, object: nil, queue: .main) { [weak self] _ in
            guard let self else { return }
            self.showTool(.files)
            self.syncOpenPath()
        }
        reader.onPath = { [weak self] path in
            self?.readerPath = path
            self?.updateFileStatus()
        }
        reader.onChange = { [weak self] in
            self?.editor.update()
            self?.main.update()
            self?.followFile()
            self?.syncOpenPath()
            self?.syncSessionTreeSelection()
        }
        main.onVisibilityChange = { [weak self] in
            self?.syncSessionTreeSelection()
            self?.updateConversationChip()
            self?.updateFileStatus()
        }
        reader.onStatus = { [weak self] selection, language in
            self?.readerSelection = selection
            self?.readerLanguage = language
            self?.updateFileStatus()
        }
        chat.composer.onShareEditor = { [weak self] in
            guard let self, let conversation = self.chat.current, let folder = self.store.editorFolder,
                  self.reader.repo?.id == folder.id, conversation.target.workingCopy.path == folder.id else { return }
            let panes = self.editor.groups.groups.enumerated().map { index, group in
                var snapshot = group.toolSnapshot(of: folder).relative(to: folder.id)
                if group !== self.reader { snapshot.selection = nil; snapshot.cursor = nil }
                let heading = "Pane \(index + 1)" + (group === self.reader ? " (focused)" : "")
                return heading + "\n" + InitdToolText.openFiles(snapshot)
            }
            var item = ContextItem(kind: .quote, value: panes.joined(separator: "\n\n"), title: "Editor snapshot")
            item.editorSnapshot = true
            conversation.attachments.removeAll(where: \.editorSnapshot)
            self.chat.attach(item)
        }
        reader.onAsk = { [weak self] prefix in
            guard let self else { return }
            self.main.reveal(.conversation)
            self.attachFromReader(prefix)
            self.chat.focusComposer()
        }
        reader.onPin = { [weak self] file in self?.pin(Pin(kind: .file, title: file.lastPathComponent, value: file.path)) }
        // Edits left unsaved by a crash came back: open the editor on them rather than leave them folded away.
        reader.onRestoredEdits = { [weak self] in self?.main.reveal(.reader) }
        reader.onShowConversation = { [weak self] in
            self?.main.reveal(.conversation)
            self?.chat.focusComposer()
        }
        reader.gitLetter = { [weak self] path in
            guard let self, let repo = self.files.repo, let relative = ReaderPaths.relative(path, to: repo.id),
                  self.store.owner(of: path)?.id == repo.id else { return nil }
            return self.files.status(of: relative)?.status
        }
        reader.onLocalLink = { [weak self] url in self?.openInSideBrowser(url) }
        wirePullRequestTabs() // MainWindowController+PullRequests.swift
        wireObservedSessions() // MainWindowController+SessionTree.swift
        wireHistory() // a file's commits: MainWindowController+History.swift
        wireMerge() // conflicted files and the merge view: MainWindowController+Merge.swift
        wireNavigation() // go to definition, usages, symbols, recent places (after the reader's own hooks): MainWindowController+Navigation.swift
        wireRename() // Refactor ▸ Rename: MainWindowController+Rename.swift
    }

    /// Tabs are keyed by absolute path inside one folder session.
    func openInReader(_ kind: ReaderTab.Kind, path: String, keep: Bool, line: Int? = nil, anchor: String? = nil, column: Int? = nil) {
        guard let folder = store.editorFolder else { return }
        main.reveal(.reader)
        reader.open(kind, path: ReaderPaths.normal(path), in: folder, keep: keep, line: line, anchor: anchor, column: column)
    }

    /// The tree uses the folder-relative path. Commit uses the worktree-relative path.
    private func syncOpenPath() {
        let tab = reader.active
        func path(in root: Repo?) -> String? {
            guard let tab, tab.followsDisk, let root, let path = ReaderPaths.relative(tab.path, to: root.id) else { return nil }
            return tab.kind == .diff ? "diff:" + path : path
        }
        let tree = path(in: store.editorFolder), git = path(in: store.activeWorkingCopy)
        if files.treeOpenPath != tree { files.treeOpenPath = tree }
        if files.openPath != git { files.openPath = git }
    }

    /// The conversation in front or its visibility changed: that may be the user reading a result, and the reader's
    /// chip follows what Claude is doing.
    func updateConversationChip() {
        syncNeedsYou()
    }

    /// The file side of the status bar speaks for the reader only while it is in view.
    func updateFileStatus() {
        let showing = main.overlay == nil && main.visible.reader
        status.selection = showing ? readerSelection : nil
        status.language = showing ? readerLanguage : nil
        let path = showing ? readerPath : []
        if status.path != path { status.path = path }
    }

    // MARK: Status bar

    /// `-statusBar NO` hides the bar for one launch; View ▸ Show Status Bar keeps the choice.
    private static var statusBarWanted: Bool {
        let arguments = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)
        if let value = arguments["statusBar"] { return (value as? String).map { $0 != "NO" && $0 != "0" && $0.lowercased() != "false" } ?? (value as? Bool ?? true) }
        return UserDefaults.standard.object(forKey: "showStatusBar") as? Bool ?? true
    }

    private func wireStatusBar() {
        branches.onChange = { [weak self] in
            guard let self else { return }
            self.status.branch = self.branches.title
            self.status.branchIsReadOnly = self.branches.isViewingReadOnly
        }
        status.onBranch = { [weak self] view in self?.branches.popUp(above: view) }
        status.onCrumb = { [weak self] index, view in self?.reader.folderMenu(crumb: index)?.popUp(above: view) }
        status.onChanges = { [weak self] in self?.showChanges() }
        status.onRuns = { [weak self] view in self?.scriptsMenu().popUp(above: view) }
        files.$changes.receive(on: RunLoop.main).sink { [weak self] in self?.status.changes = $0.count }.store(in: &bag)
        files.$unpushed.receive(on: RunLoop.main).sink { [weak self] in self?.status.ahead = $0 }.store(in: &bag)
        files.$hasUpstream.receive(on: RunLoop.main).sink { [weak self] in self?.status.hasUpstream = $0 }.store(in: &bag)
        // The sync and changes popovers ask git about the repo the bar shows.
        files.$changes.receive(on: RunLoop.main).sink { [weak self] _ in self?.status.repoURL = self?.files.repo?.url }.store(in: &bag)
        runs.onChange = { [weak self] in
            guard let self else { return }
            self.refreshChanges()
            self.runOutput.refreshTabs()
        }
        runs.$list.receive(on: RunLoop.main).sink { [weak self] in self?.status.scripts = $0 }.store(in: &bag)
    }

    /// The changes live in the Commit tool window.
    private func showChanges() {
        showTool(.changes)
    }

    // MARK: Actions (reached through the responder chain from menus and toolbar)

    @objc func showFiles(_ sender: Any?) { showTool(.files) }

    @objc func toggleBrowser(_ sender: Any?) {
        toggleTool(.browser)
    }

    /// View ▸ Toggle Sidebar: the left tool window, back as it was.
    @objc func toggleSidebarPane(_ sender: Any?) {
        tools.layout.toggle(side: .left)
    }

    /// View ▸ Show or Hide Skipped Folders: .git, node_modules, virtual environments and build output in the file list.
    @objc func toggleIgnoredFiles(_ sender: Any?) {
        UserDefaults.standard.set(!UserDefaults.standard.bool(forKey: "showIgnoredFiles"), forKey: "showIgnoredFiles")
        store.mode = .files
    }

    @objc func reloadBrowser(_ sender: Any?) {
        browser.reload()
    }

    /// Moving focus never shares a file or selection.
    @objc func focusComposer(_ sender: Any?) {
        main.reveal(.conversation)
        chat.focusComposer()
    }

    /// Session ▸ New Session (⌘N): the sheet that asks for the first message, the model and whether it gets a branch.
    @objc func newSession(_ sender: Any?) {
        presentNewSession()
    }

    /// Session ▸ Split Off Session: a new session that starts knowing the one in front.
    @objc func splitOffSession(_ sender: Any?) {
        guard let record = chat.current?.record else { return }
        presentNewSession(parent: record)
    }

    /// Session ▸ Finish Session: puts a session on its own branch aside, its worktree too when nothing would be lost.
    @objc func finishSessionInFront(_ sender: Any?) {
        guard let record = chat.current?.record else { return }
        finishSession(record)
    }

    /// Session ▸ Archive Session: puts the session in front aside, under Earlier Sessions, as its tab's ✕ does.
    @objc func archiveSession(_ sender: Any?) {
        guard let record = chat.current?.record else { return }
        archive(record)
    }

    @objc func stopSession(_ sender: Any?) {
        chat.stop()
    }

    @objc func stopRuns(_ sender: Any?) {
        runs.stopAll()
    }

    // MARK: Toolbar

    static let repoToolbarItem = NSToolbarItem.Identifier("repo")
    static let searchToolbarItem = NSToolbarItem.Identifier("search")
    static let runToolbarItem = NSToolbarItem.Identifier("run")

    /// JetBrains' main toolbar: repo and branch at the leading end, search everywhere in the middle, run at the end.
    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [Self.repoToolbarItem, .flexibleSpace, Self.searchToolbarItem, .flexibleSpace, Self.runToolbarItem]
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarDefaultItemIdentifiers(toolbar)
    }

    func toolbar(_ toolbar: NSToolbar, itemForItemIdentifier id: NSToolbarItem.Identifier, willBeInsertedIntoToolbar flag: Bool) -> NSToolbarItem? {
        let item = NSToolbarItem(itemIdentifier: id)
        item.isBordered = false
        switch id {
        case Self.repoToolbarItem:
            item.label = "Repo and branch"
            item.view = ToolbarHostingView(rootView: ToolbarLeading(model: toolbarModel))
        case Self.searchToolbarItem:
            item.label = "Search everywhere"
            item.view = ToolbarHostingView(rootView: SearchEverywhereField(model: toolbarModel))
        case Self.runToolbarItem:
            item.label = "Run"
            item.view = ToolbarHostingView(rootView: RunWidget(model: toolbarModel))
        default:
            return nil
        }
        return item
    }
}

/// Lets the strips, built before the window controller exists, call into it.
final class StripActions {
    var toggle: ((ToolWindow) -> Void)?
}

/// The window's panes as islands: the dividers are the frame showing through a gap, not lines.
final class FlatSplitView: NSSplitView {
    override var dividerColor: NSColor { Theme.border }
    override var dividerThickness: CGFloat { Stroke.hairline }
    override func drawDivider(in rect: NSRect) {
        dividerColor.setFill()
        rect.fill()
    }
}

/// Hides the gap beside a collapsed pane, so a closed sidebar or right pane leaves no double frame at the edge.
final class IslandSplitViewController: NSSplitViewController {
    override func splitView(_ splitView: NSSplitView, shouldHideDividerAt dividerIndex: Int) -> Bool {
        let items = splitViewItems
        guard items.indices.contains(dividerIndex), items.indices.contains(dividerIndex + 1) else { return false }
        return items[dividerIndex].isCollapsed || items[dividerIndex + 1].isCollapsed
    }
}
