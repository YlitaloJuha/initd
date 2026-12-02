import AppKit
import SwiftUI
import Combine
import Carbon.HIToolbox

/// One window, JetBrains Air style: the main toolbar (repo, branch, search everywhere, run) above; tool-window strips
/// on both edges; the conversation island (the repo's sessions as tabs, then the conversation or an overview screen)
/// with one tool window on each side of it (left: project, commit, branches, pull requests; right: the editor, pins,
/// browser; below: run, problems); the status bar along the foot.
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
    /// The right tool window (usually the editor) gets its width the first time it opens in a launch.
    var rightSized = false
    /// The left tool window gets its width the first time it opens in a launch, too (it may start hidden).
    var leftSized = false
    /// Saves the dragged sizes once a drag or a window resize settles (MainWindowController+ToolWindows.swift).
    var sizeSave: DispatchWorkItem?
    /// The open file's path, kept while the reader is out of view so the status bar can show it again.
    var readerPath: [Crumb] = []
    /// The centre: the conversation, or an overview screen over it.
    let main: MainAreaViewController
    /// The editor tool window: the reader, or the ways in while no file is open.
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

        // Before there are repos: first launch, or "no repos" (WorkspaceGate, FirstLaunch.swift).
        let welcome = PaneHost(rootView: WorkspaceGate(workspace: store) { Color.themeBackground })
        let reader = ReaderViewController()
        let sessionTabs = SessionTabStrip()
        let main = MainAreaViewController(reader: reader, sessionTabs: sessionTabs, conversation: chat, overlays: [.welcome: welcome])
        let mainItem = NSSplitViewItem(viewController: main)
        mainItem.minimumThickness = Metric.paneMinWidth
        mainItem.holdingPriority = .defaultLow - 1
        let editor = EditorViewController(reader: reader)

        // Below the conversation: run output and problems.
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

        // The conversation above the bottom tool window, as one column between the left and right ones.
        let centre = IslandSplitViewController()
        centre.splitView = FlatSplitView()
        centre.splitView.isVertical = false
        centre.splitView.dividerStyle = .thick
        centre.splitViewItems = [mainItem, bottomItem]
        let centreItem = NSSplitViewItem(viewController: centre)
        centreItem.minimumThickness = Metric.paneMinWidth
        centreItem.holdingPriority = .defaultLow - 1

        // Right of the conversation: the editor, pins and the browser.
        let pins = PinStore()
        let pinned = PaneHost(rootView: PinsPanel(
            store: pins,
            openFile: { NotificationCenter.default.post(name: .openFile, object: $0) },
            openPage: { [weak browser] in browser?.load($0) }
        ))
        let rightPanel = ToolPanelHost([.editor: editor, .pins: pinned, .browser: browser])
        let rightItem = NSSplitViewItem(viewController: rightPanel)
        rightItem.minimumThickness = Metric.rightPanelMin
        rightItem.canCollapse = true
        rightItem.holdingPriority = .defaultLow + 1

        let split = IslandSplitViewController()
        split.splitView = FlatSplitView()
        split.splitView.isVertical = true
        split.splitView.dividerStyle = .thick
        split.splitViewItems = [sidebarItem, centreItem, rightItem]
        for item in [sidebarItem, mainItem, bottomItem, rightItem] { item.viewController.view.makeIsland() }

        let tools = ToolWindowState()
        // The tool windows as the last launch left them (sizes follow in `wireToolWindows`).
        if Self.remembersLayout { tools.layout = Self.savedToolWindows.layout.forLaunch() }
        let stripActions = StripActions()
        let leftStrip = PaneHost(rootView: ToolStrip(state: tools, top: [.sessions, .files, .findInFiles, .changes, .branches, .pullRequests], bottom: [.run, .problems, .usages, .history],
                                                     toggle: { stripActions.toggle?($0) }))
        let rightStrip = PaneHost(rootView: ToolStrip(state: tools, top: [.editor, .pins, .browser], toggle: { stripActions.toggle?($0) }))
        let root = WindowRootViewController(split: split, leftStrip: leftStrip.view, rightStrip: rightStrip.view, status: status)
        let window = NSWindow(contentViewController: root)
        // Flat black chrome: the toolbar on the frame. The title stays out of it so the widgets never move; the repo
        // is the toolbar's first widget.
        window.appearance = Theme.appearance
        window.titlebarAppearsTransparent = true
        // The frame is frosted glass (`FrostedFrame`), under the toolbar too: the content runs under the title bar,
        // laid out below it by the safe area, and the window itself is clear.
        window.styleMask.insert(.fullSizeContentView)
        window.isOpaque = false
        window.backgroundColor = .clear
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

        store.$selectedID
            .combineLatest(store.$repos)
            .receive(on: RunLoop.main)
            .sink { [weak self] _, _ in self?.showSelection() }
            .store(in: &bag)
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
                self.showSelection()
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
            DispatchQueue.main.async { self.chat.send(text) }
        }
        wireClaudeStatus() // composer controls, pins sent, Claude's status slots: MainWindowController+Status.swift
        wireFirstLaunch() // the requirement checks: MainWindowController+FirstLaunch.swift
        wireSessions() // the session tabs and the repo menu: MainWindowController+Sessions.swift
        wireInitdTools() // the tools sessions use to see open files and run scripts: MainWindowController+InitdTools.swift
        wireRunProblems() // errors and warnings runs print: MainWindowController+RunProblems.swift
    }

    func showSelection() {
        // First launch, or a folder with no repos: the welcome says what to do (FirstLaunch.swift).
        switch store.state {
        case .noWorkspace, .noRepos:
            showOverview(.welcome, title: "initd")
            return
        case .scanning, .ready:
            break
        }
        // Conversations saved before sessions come over once the repos are known (a no-op after the first time).
        chat.migrateSessions(repos: store.repos, pins: pins)
        let repo = store.selected
        window?.title = repo?.name ?? "initd"
        // The session first: whether it has a worktree of its own decides where files, changes and git are read.
        if let repo, let id = store.pendingSessionID, let record = chat.sessions.record(id), record.repo == repo.id {
            store.pendingSessionID = nil
            chat.show(session: record, repo: repo)
        } else if let repo {
            chat.showRepo(repo)
        } else {
            chat.showNothing()
        }
        store.sessionWorkingCopy = Self.ownWorkingCopy(of: chat.current, showingRepo: repo != nil)
        let place = repo == nil ? nil : store.activeWorkingCopy
        branches.show(place)
        editor.groups.show(repo: place) // both editor groups
        // The repo's symbol index, the one saved at the last launch or a new build, in the background before the first
        // ⌘B or ⌘-hover asks for it: MainWindowController+Navigation.swift.
        refreshSymbolIndex(maxAge: 10)
        main.show(nil)
        syncSessionTabs()
        refreshChanges()
        pins.activeKey = chat.current?.target.id
        syncOpenPath()
        updateFileStatus()
        if repo != nil, let prompt = pendingPrompt {
            pendingPrompt = nil
            chat.send(prompt)
        }
    }

    /// The worktree of a session on its own branch, as a repo for the reader, Files and git; nil otherwise.
    static func ownWorkingCopy(of conversation: Conversation?, showingRepo: Bool) -> Repo? {
        guard showingRepo, let conversation, conversation.record.hasOwnWorkingCopy else { return nil }
        let url = conversation.target.workingCopy
        return Repo(url: url, branch: RepoScan.branch(of: url) ?? conversation.record.branch, nameOverride: conversation.target.repo.name)
    }

    /// The session in front changed without the repo changing (⌘N, a reopened or archived session): files, changes
    /// and git move to its working copy if it has its own.
    func followWorkingCopy() {
        guard let repo = store.selected else { return }
        let place = Self.ownWorkingCopy(of: chat.current, showingRepo: true)
        guard place != store.sessionWorkingCopy else { return }
        store.sessionWorkingCopy = place
        let target = place ?? repo
        branches.show(target)
        editor.groups.show(repo: target) // both editor groups
        refreshChanges()
        syncOpenPath()
        updateFileStatus()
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

    /// Sends a prompt to Claude in the active repo and brings that conversation forward.
    func ask(_ prompt: String, remote: Bool = false) {
        guard let repo = store.activeRepo else { return }
        if store.selectedID != repo.id { store.selectedID = repo.id }
        main.reveal(.conversation)
        DispatchQueue.main.async {
            self.showSelection()
            self.chat.send(prompt, remote: remote)
        }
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
            await files.refresh(repo)
            // A new repo's refresh forgets the open path; the reader still knows it.
            self.syncOpenPath()
            self.editor.groups.refreshDecorations()
            self.status.behind = await Self.behind(repo)
        }
    }

    /// Commits on the remote branch that are not here yet.
    private static func behind(_ repo: Repo?) async -> Int {
        guard let repo else { return 0 }
        let result = await Shell.run("git", ["rev-list", "--count", "HEAD..@{upstream}"], in: repo.url)
        return result.ok ? Int(result.output.trimmingCharacters(in: .whitespacesAndNewlines)) ?? 0 : 0
    }

    func open(conversation id: String) {
        guard let record = chat.sessions.record(id), let repo = store.repos.first(where: { $0.id == record.repo }) else { return }
        window?.makeKeyAndOrderFront(nil)
        store.selectedID = repo.id
        main.reveal(.conversation)
        DispatchQueue.main.async { self.chat.show(session: record, repo: repo) }
    }

    /// Any conversation started, stopped, began waiting, or came into or out of view.
    func activityChanged() {
        syncNeedsYou()
    }

    func shutdown() {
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
        reader.onAsk = { [weak self] prefix in
            guard let self else { return }
            if self.store.selected == nil, let repo = self.store.activeRepo { self.store.selectedID = repo.id }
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
        reader.gitLetter = { [weak self] path in self?.files.status(of: path)?.status }
        reader.onLocalLink = { [weak self] url in self?.openInSideBrowser(url) }
        wirePullRequestTabs() // MainWindowController+PullRequests.swift
        wireObservedSessions() // MainWindowController+SessionTree.swift
        wireHistory() // a file's commits: MainWindowController+History.swift
        wireMerge() // conflicted files and the merge view: MainWindowController+Merge.swift
        wireNavigation() // go to definition, usages, symbols, recent places (after the reader's own hooks): MainWindowController+Navigation.swift
        wireRename() // Refactor ▸ Rename: MainWindowController+Rename.swift
    }

    /// Opens a file or diff in the repo that holds it, selecting that repo first (a file opened from a pin may
    /// live in another one). A file in no repo opens among the active repo's tabs.
    func openInReader(_ kind: ReaderTab.Kind, path: String, keep: Bool, line: Int? = nil, anchor: String? = nil, column: Int? = nil) {
        let path = ReaderPaths.normal(path)
        // A file in the session's own worktree opens there; the repo it belongs to is already the one showing.
        if let own = store.sessionWorkingCopy, ReaderPaths.relative(path, to: ReaderPaths.normal(own.url.path)) != nil {
            main.reveal(.reader)
            reader.open(kind, path: path, in: own, keep: keep, line: line, anchor: anchor, column: column)
            return
        }
        let roots = store.repos.map { (root: ReaderPaths.normal($0.url.path), repo: $0) }
        let owner = ReaderPaths.owner(of: path, among: roots.map(\.root)).flatMap { root in roots.first { $0.root == root }?.repo }
        guard let repo = owner ?? store.activeWorkingCopy else { return }
        if store.selectedID != repo.id, store.repos.contains(where: { $0.id == repo.id }) { store.selectedID = repo.id }
        main.reveal(.reader)
        reader.open(kind, path: path, in: repo, keep: keep, line: line, anchor: anchor, column: column)
    }

    /// The tree and the changes list highlight what the reader has in front.
    private func syncOpenPath() {
        // A pull request's version of a file is not the file in the tree.
        guard let tab = reader.active, tab.kind != .compare, let repo = reader.repo, repo.id == store.activeWorkingCopy?.id, let root = reader.rootPath,
              let inside = ReaderPaths.relative(tab.path, to: root)
        else {
            if files.openPath != nil { files.openPath = nil }
            return
        }
        let path = tab.kind == .diff ? "diff:" + inside : inside
        if files.openPath != path { files.openPath = path }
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

    /// Session ▸ Message Claude (⌘L). With lines of code selected in the reader, the message starts by pointing
    /// at them ("About `src/cart.ts:4-7`: "), so Claude gets the exact place rather than pasted text.
    @objc func focusComposer(_ sender: Any?) {
        let prefix = reader.messagePrefix()
        main.reveal(.conversation)
        if let prefix { attachFromReader(prefix) }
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
    override var dividerColor: NSColor { .clear }
    override var dividerThickness: CGFloat { Metric.islandGap }

    /// Nothing: the frosted frame behind shows through the gap, and there is no grip dot.
    override func drawDivider(in rect: NSRect) {}
}

/// Hides the gap beside a collapsed pane, so a closed sidebar or right pane leaves no double frame at the edge.
final class IslandSplitViewController: NSSplitViewController {
    override func splitView(_ splitView: NSSplitView, shouldHideDividerAt dividerIndex: Int) -> Bool {
        let items = splitViewItems
        guard items.indices.contains(dividerIndex), items.indices.contains(dividerIndex + 1) else { return false }
        return items[dividerIndex].isCollapsed || items[dividerIndex + 1].isCollapsed
    }
}

extension NSView {
    /// Rounds a pane into an island on the frame (`Radius.island`).
    func makeIsland() {
        wantsLayer = true
        layer?.cornerRadius = Radius.island
        // Circular, as the glass edge's path is, so the mask never shaves the edge at the corners.
        layer?.cornerCurve = .circular
        layer?.masksToBounds = true
        addGlassEdge(radius: Radius.island)
    }
}
