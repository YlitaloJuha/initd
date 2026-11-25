import AppKit
import SwiftUI
import Combine
import Carbon.HIToolbox

/// One window, three panes: sidebar (repos or files) · content (chat or pull requests) · browser.
final class MainWindowController: NSWindowController, NSToolbarDelegate {
    private let store: WorkspaceStore
    private let chat: ChatViewController
    private let browser: BrowserViewController
    private let browserItem: NSSplitViewItem
    private let sidebarItem: NSSplitViewItem
    private let content: ContentViewController
    private let runs: RunManager
    private let activity: ActivityModel
    private let pullRequests: PullRequestStore
    private let deskActions: DeskActions
    private let catchUp: CatchUpStore
    private let fileViewer: FileViewController
    private let files: FilesModel
    private let team: TeamStore
    private let pins: PinStore
    private let branches = BranchController(identifier: MainWindowController.branchToolbarItem)
    private let palette = PaletteController()
    private let attention = Attention()
    private var bag = Set<AnyCancellable>()
    private var pendingPrompt: String?
    private var hotKey: GlobalHotKey?

    private static let browserToolbarItem = NSToolbarItem.Identifier("browser")
    private static let sidebarToolbarItem = NSToolbarItem.Identifier("sidebar")
    private static let branchToolbarItem = NSToolbarItem.Identifier("branch")

    init(store: WorkspaceStore) {
        let chat = ChatViewController()
        let browser = BrowserViewController()
        let runs = RunManager()
        let activity = ActivityModel()
        let pullRequests = PullRequestStore()
        let deskActions = DeskActions()
        let catchUp = CatchUpStore()

        let files = FilesModel()
        let sidebar = NSHostingController(rootView: SidebarView(store: store, activity: activity, files: files) { title, command, directory in
            runs.run(title: title, command: command, in: directory)
        })
        sidebar.sizingOptions = [] // the window decides its size, not the SwiftUI content
        // A plain pane, not a system sidebar: no translucency, no wallpaper tint.
        let sidebarItem = NSSplitViewItem(viewController: sidebar)
        sidebarItem.minimumThickness = 220
        sidebarItem.maximumThickness = 380
        sidebarItem.canCollapse = true
        sidebarItem.holdingPriority = .defaultLow + 1

        let desk = NSHostingController(rootView: PullRequestDesk(store: pullRequests) { deskActions.discuss?($0) })
        desk.sizingOptions = []
        let home = NSHostingController(rootView: CatchUpView(
            store: catchUp, activity: activity,
            open: { deskActions.open?($0) }, rebase: { deskActions.rebase?($0) }, refresh: { deskActions.refresh?() }
        ))
        home.sizingOptions = []
        let fileViewer = FileViewController()
        let team = TeamStore()
        let teamScreen = NSHostingController(rootView: TeamView(store: team) { deskActions.openBranch?($0) })
        teamScreen.sizingOptions = []
        let homeRepo = NSHostingController(rootView: HomeView(store: store))
        homeRepo.sizingOptions = []
        let content = ContentViewController(chat: chat, overlays: [.desk: desk, .home: home, .file: fileViewer, .homeRepo: homeRepo, .team: teamScreen])
        let contentItem = NSSplitViewItem(viewController: content)
        contentItem.minimumThickness = 380

        let pins = PinStore()
        let pinned = NSHostingController(rootView: PinnedList(
            store: pins,
            openFile: { NotificationCenter.default.post(name: .openFile, object: $0) },
            openPage: { [weak browser] in browser?.load($0) }
        ))
        pinned.sizingOptions = [.intrinsicContentSize]
        let browserItem = NSSplitViewItem(viewController: RightPaneViewController(pins: pinned, browser: browser))
        browserItem.minimumThickness = 320
        browserItem.canCollapse = true
        browserItem.holdingPriority = .defaultLow - 1

        let split = NSSplitViewController()
        split.splitView = FlatSplitView()
        split.splitView.isVertical = true
        split.splitView.dividerStyle = .thin
        split.splitViewItems = [sidebarItem, contentItem, browserItem]
        split.splitView.autosaveName = "initd.split"

        let window = NSWindow(contentViewController: split)
        // Flat black chrome: one title bar strip in the sidebar colour across the whole window.
        window.appearance = Theme.appearance
        window.titlebarAppearsTransparent = true
        window.backgroundColor = Theme.side
        window.toolbarStyle = .unified
        window.title = "initd"
        window.minSize = NSSize(width: 860, height: 480)
        if !window.setFrameUsingName("initd.window") {
            window.setContentSize(NSSize(width: 1280, height: 800))
            window.center()
        }
        window.setFrameAutosaveName("initd.window")

        self.store = store
        self.chat = chat
        self.browser = browser
        self.browserItem = browserItem
        self.sidebarItem = sidebarItem
        self.content = content
        self.runs = runs
        self.activity = activity
        self.pullRequests = pullRequests
        self.deskActions = deskActions
        self.catchUp = catchUp
        self.fileViewer = fileViewer
        self.files = files
        self.team = team
        self.pins = pins
        super.init(window: window)

        let toolbar = NSToolbar(identifier: "initd.main")
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        window.toolbar = toolbar

        // `-browserURL http://localhost:5173` opens the pane on launch; otherwise it starts closed.
        if let url = UserDefaults.standard.string(forKey: "browserURL") {
            browser.load(url)
        } else {
            browserItem.isCollapsed = true
        }
        // `-initialPrompt "…"` sends a first message once a repo is selected (for scripts and testing).
        pendingPrompt = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)["initialPrompt"] as? String

        wire()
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
        deskActions.discuss = { [weak self] request in self?.discuss(request) }
        // Clicking a file in the sidebar shows it in the middle pane.
        NotificationCenter.default.addObserver(forName: .openFile, object: nil, queue: .main) { [weak self] note in
            guard let self, let file = note.object as? URL else { return }
            self.fileViewer.show(file, in: self.store.activeRepo)
            let root = self.store.activeRepo?.url.path ?? ""
            self.files.openPath = file.path.hasPrefix(root + "/") ? String(file.path.dropFirst(root.count + 1)) : nil
            self.content.show(.file)
            self.window?.subtitle = file.lastPathComponent
        }
        NotificationCenter.default.addObserver(forName: .openDiff, object: nil, queue: .main) { [weak self] note in
            guard let self, let path = note.object as? String, let repo = self.store.activeRepo else { return }
            self.fileViewer.showDiff(of: path, in: repo)
            self.files.openPath = "diff:" + path
            self.content.show(.file)
            self.window?.subtitle = "Changes in " + (path as NSString).lastPathComponent
        }
        NotificationCenter.default.addObserver(forName: .askClaude, object: nil, queue: .main) { [weak self] note in
            guard let prompt = note.object as? String else { return }
            self?.ask(prompt, remote: note.userInfo?["remote"] as? Bool ?? false)
        }
        // Shortcuts actions.
        NotificationCenter.default.addObserver(forName: .intentCatchUp, object: nil, queue: .main) { [weak self] _ in self?.showCatchUp(nil) }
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
        fileViewer.onPin = { [weak self] file in self?.pin(Pin(kind: .file, title: file.lastPathComponent, value: file.path)) }
        browser.onPin = { [weak self] address, title in self?.pin(Pin(kind: .page, title: title, value: address)) }
        fileViewer.onClose = { [weak self] in
            self?.files.openPath = nil
            self?.showSelection()
        }
        fileViewer.onAsk = { [weak self] path in
            guard let self else { return }
            if self.store.selected == nil, let repo = self.store.activeRepo { self.store.selectedID = repo.id }
            self.showSelection()
            self.chat.previewComposer("About \(path): ")
            self.chat.focusComposer()
        }
        deskActions.openBranch = { [weak self] item in
            guard let self else { return }
            self.store.selectedID = item.repo.id
            DispatchQueue.main.async {
                self.chat.show(ChatTarget(repo: item.repo, readOnlyRef: item.branch.name, author: item.branch.author, home: self.store.home?.url))
            }
        }
        deskActions.open = { [weak self] repo in self?.store.selectedID = repo.id }
        deskActions.refresh = { [weak self] in self?.loadCatchUp(fetch: false) }
        deskActions.rebase = { [weak self] item in
            guard let self else { return }
            self.store.selectedID = item.repo.id
            DispatchQueue.main.async {
                self.chat.send("Rebase this branch onto \(item.base). If there are conflicts, stop and explain each one before resolving anything.")
            }
        }

        chat.onStatus = { [weak self] status in
            guard let self, let repo = self.store.selected else { return }
            self.window?.subtitle = status.isEmpty ? repo.branch ?? "" : status
        }
        chat.onActivity = { [weak self] in
            self?.activityChanged()
            self?.refreshChanges() // Claude may have edited files
        }
        runs.onChange = { [weak self] in self?.refreshChanges() }
        store.$mode.receive(on: RunLoop.main).sink { [weak self] _ in self?.refreshChanges() }.store(in: &bag)
        chat.onAttention = { [weak self] title, body, id, isPermission in
            self?.attention.notify(title: title, body: body, conversationID: id, isPermission: isPermission)
        }

        attention.onAnswer = { [weak self] id, allow in self?.chat.answer(allow: allow, conversationID: id) }
        attention.onOpen = { [weak self] id in self?.open(conversation: id) }

        branches.onSwitched = { [weak self] in self?.store.refresh() }
        branches.onViewOwn = { [weak self] in
            guard let self, let repo = self.store.selected else { return }
            self.chat.show(ChatTarget(repo: repo, home: self.store.home?.url))
        }
        branches.onViewReadOnly = { [weak self] branch in
            guard let self, let repo = self.store.selected else { return }
            self.chat.show(ChatTarget(repo: repo, readOnlyRef: branch.name, author: branch.author, home: self.store.home?.url))
        }

        runs.onOutput = { [weak self] line in self?.chat.appendNote(line, monospaced: true) }
        runs.onLocalURL = { [weak self] url in
            guard let self else { return }
            self.browser.load(url)
            if self.browserItem.isCollapsed { self.browserItem.animator().isCollapsed = false }
        }

        palette.provider = { [weak self] in self?.paletteItems() ?? [] }
        palette.onAsk = { [weak self] text in
            guard let self else { return }
            if self.store.showingPullRequests, let repo = self.store.activeRepo { self.store.selectedID = repo.id }
            DispatchQueue.main.async { self.chat.send(text) }
        }
    }

    /// Launch options for scripts and tests: `-sidebar files`, `-open palette[:query]`, `-open prs`, `-open branches`, `-open "run:path args"`.
    private func applyLaunchOptions() {
        let arguments = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)
        if arguments["sidebar"] as? String == "files" { store.mode = .files }
        guard let open = arguments["open"] as? String else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
            guard let self else { return }
            let parts = open.split(separator: ":", maxSplits: 1).map(String.init)
            switch parts[0] {
            case "palette": self.palette.toggle(over: self.window, query: parts.count > 1 ? parts[1] : "")
            case "prs": self.showPullRequests(nil)
            case "commit": self.commitChanges(nil)
            case "push": self.pushBranch(nil)
            case "switch": self.branches.pick(named: parts.count > 1 ? parts[1] : "")
            case "branches": self.branches.popUp(in: self.window)
            case "screen":
                self.store.selectedID = parts.count > 1 && parts[1] == "team" ? WorkspaceStore.teamID : WorkspaceStore.homeScreenID
            case "settings": NSApp.sendAction(#selector(AppDelegate.showSettings(_:)), to: nil, from: nil)
            case "pins":
                self.pin(Pin(kind: .quote, title: "From house-rules.md", value: "Tests never sleep and never read the wall clock."))
                if let repo = self.store.activeRepo { self.pin(Pin(kind: .file, title: "README.md", value: repo.url.appendingPathComponent("README.md").path)) }
                self.pin(Pin(kind: .page, title: "CI run 88213", value: "http://localhost:8000/runs/88213"))
            case "permission": self.chat.previewPermission()
            case "steps": self.chat.previewSteps()
            case "compose": self.chat.previewComposer(parts.count > 1 ? parts[1] : "")
            case "file":
                guard parts.count > 1, let repo = self.store.activeRepo else { break }
                NotificationCenter.default.post(name: .openFile, object: repo.url.appendingPathComponent(parts[1]))
            case "diff":
                guard parts.count > 1 else { break }
                NotificationCenter.default.post(name: .openDiff, object: parts[1])
            case "params":
                guard parts.count > 1, let repo = self.store.activeRepo else { break }
                let node = FileNode(url: repo.url.appendingPathComponent(parts[1]), isDirectory: false)
                guard let runnable = node.runnable, let anchor = self.window?.contentView else { break }
                let popover = NSPopover()
                popover.contentViewController = NSHostingController(rootView: ParameterForm(node: node, runnable: runnable, repo: repo) { _ in })
                popover.show(relativeTo: NSRect(x: 230, y: anchor.bounds.height - 140, width: 1, height: 1), of: anchor, preferredEdge: .maxX)
            case "readonly": // "readonly:<ref>|<question>"
                guard parts.count > 1, let repo = self.store.selected else { break }
                let bits = parts[1].split(separator: "|", maxSplits: 1).map(String.init)
                self.chat.show(ChatTarget(repo: repo, readOnlyRef: bits[0], author: nil, home: self.store.home?.url))
                if bits.count > 1 { self.chat.send(bits[1]) }
            case "run":
                guard parts.count > 1, let repo = self.store.activeRepo else { break }
                let words = parts[1].split(separator: " ").map(String.init)
                let file = repo.url.appendingPathComponent(words[0])
                guard let runnable = Runnable(file: file) else { break }
                self.runs.run(title: file.lastPathComponent, command: runnable.baseCommand(repo: repo.url) + words.dropFirst(), in: runnable.directory)
            default: break
            }
        }
    }

    // MARK: Showing things

    private func showSelection() {
        if store.selectedID == WorkspaceStore.homeScreenID {
            content.show(.homeRepo)
            window?.title = "Home"
            window?.subtitle = store.home?.name ?? ""
            branches.show(nil)
            return
        }
        if store.selectedID == WorkspaceStore.teamID {
            content.show(.team)
            window?.title = "Team"
            window?.subtitle = "branches by other people"
            branches.show(nil)
            let repos = store.repos
            Task { await team.load(repos) }
            return
        }
        if store.showingCatchUp {
            content.show(.home)
            window?.title = "Catch-up"
            window?.subtitle = store.root?.lastPathComponent ?? ""
            branches.show(nil)
            loadCatchUp(fetch: catchUp.checked == nil)
            return
        }
        if store.showingPullRequests {
            content.show(.desk)
            window?.title = "Pull requests"
            window?.subtitle = "across your repos"
            branches.show(nil)
            return
        }
        content.show(nil)
        let repo = store.selected
        window?.title = repo?.name ?? "initd"
        branches.show(repo)
        refreshChanges()
        chat.show(repo.map { ChatTarget(repo: $0, home: store.home?.url) })
        pins.activeKey = chat.current?.target.id
        if repo != nil, let prompt = pendingPrompt {
            pendingPrompt = nil
            chat.send(prompt)
        }
    }

    /// Sends a prompt to Claude in the active repo and brings that conversation forward.
    private func ask(_ prompt: String, remote: Bool = false) {
        guard let repo = store.activeRepo else { return }
        files.openPath = nil
        if store.selectedID != repo.id { store.selectedID = repo.id }
        DispatchQueue.main.async {
            self.showSelection()
            self.chat.send(prompt, remote: remote)
        }
    }

    @objc func commitChanges(_ sender: Any?) { ask(GitPolicy.commit) }
    @objc func pushBranch(_ sender: Any?) { ask(GitPolicy.push, remote: true) }
    @objc func openPullRequest(_ sender: Any?) { ask(GitPolicy.pullRequest, remote: true) }

    /// Adds something to the pinned list of the conversation in front, and makes sure the pane is showing.
    private func pin(_ pin: Pin) {
        pins.activeKey = chat.current?.target.id ?? store.activeRepo.map { $0.id + "@" }
        pins.add(pin)
        if browserItem.isCollapsed { browserItem.animator().isCollapsed = false }
    }

    /// Session ▸ Pin Selection: keep the selected text of the conversation in view.
    @objc func pinSelection(_ sender: Any?) {
        let text = chat.selectedText
        guard !text.isEmpty else { return }
        pin(Pin(kind: .quote, title: "From " + (chat.current?.target.repo.name ?? "the conversation"), value: String(text.prefix(1200))))
    }

    private func refreshChanges() {
        let repo = store.activeRepo
        Task { await files.refresh(repo) }
    }

    private func loadCatchUp(fetch: Bool) {
        let repos = store.repos
        Task { await catchUp.load(repos, fetch: fetch) }
    }

    private func open(conversation id: String) {
        guard let target = chat.target(for: id) else { return }
        window?.makeKeyAndOrderFront(nil)
        store.selectedID = target.repo.id
        DispatchQueue.main.async { self.chat.show(target) }
    }

    private func discuss(_ request: PullRequest) {
        guard let repo = store.repos.first(where: { $0.name == request.repoName }) else {
            NSWorkspace.shared.open(request.url) // not cloned here: open it on GitHub instead
            return
        }
        store.selectedID = repo.id
        DispatchQueue.main.async {
            self.chat.send("Look at pull request #\(request.number) (\(request.title)) with gh. Tell me what it changes, any risks, and what I should check before it merges.")
        }
    }

    private func activityChanged() {
        var repos: [Repo.ID: Bool] = [:]
        var lines: [Attention.SessionLine] = []
        for conversation in chat.conversations.values where conversation.isRunning {
            let waiting = conversation.pending != nil
            repos[conversation.target.repo.id] = (repos[conversation.target.repo.id] ?? false) || waiting
            lines.append(.init(id: conversation.target.id, title: conversation.target.repo.name, waiting: waiting))
        }
        activity.repos = repos
        attention.update(lines)
    }

    func shutdown() {
        chat.terminateAll()
        runs.stopAll()
    }

    // MARK: ⌘K

    private func paletteItems() -> [PaletteItem] {
        var items: [PaletteItem] = []
        do {
            for item in branches.toolbarItem.menu.items where item.action != nil {
                guard let branch = item.representedObject as? Branch else { continue }
                items.append(PaletteItem(kind: "branch", title: branch.shortName, subtitle: item.subtitle ?? "") {
                    _ = item.target?.perform(item.action, with: item)
                })
            }
        }
        for repo in store.repos {
            items.append(PaletteItem(kind: "repo", title: repo.name, subtitle: repo.branch ?? "") { [weak self] in self?.store.selectedID = repo.id })
        }
        items.append(PaletteItem(kind: "go", title: "Catch-up", subtitle: "what changed while you were away") { [weak self] in
            self?.showCatchUp(nil)
        })
        items.append(PaletteItem(kind: "go", title: "Pull requests", subtitle: "across your repos") { [weak self] in
            self?.showPullRequests(nil)
        })
        // Every menu command, so the palette and the menu bar can never drift apart.
        for top in NSApp.mainMenu?.items.dropFirst() ?? [] {
            for item in top.submenu?.items ?? [] where item.action != nil && !item.title.isEmpty && item.action != #selector(showPalette(_:)) {
                items.append(PaletteItem(kind: "action", title: item.title, subtitle: top.submenu?.title ?? "") {
                    NSApp.sendAction(item.action!, to: item.target, from: item)
                })
            }
        }
        return items
    }

    // MARK: Actions (reached through the responder chain from menus and toolbar)

    @objc func showPalette(_ sender: Any?) {
        palette.toggle(over: window)
    }

    @objc func showPullRequests(_ sender: Any?) {
        store.mode = .repos
        store.selectedID = WorkspaceStore.pullRequestsID
        Task { await pullRequests.load() }
    }

    @objc func showCatchUp(_ sender: Any?) {
        store.mode = .repos
        store.selectedID = WorkspaceStore.catchUpID
    }

    /// File ▸ Use as Home Repo. New sessions pick up its house rules; running ones keep what they started with.
    @objc func toggleHome(_ sender: Any?) {
        guard let repo = store.selected else { return }
        store.toggleHome(repo)
    }

    @objc func showRepos(_ sender: Any?) { store.mode = .repos }
    @objc func showFiles(_ sender: Any?) { store.mode = .files }

    @objc func toggleBrowser(_ sender: Any?) {
        browserItem.animator().isCollapsed.toggle()
        NSHapticFeedbackManager.defaultPerformer.perform(.levelChange, performanceTime: .default) // a light tick as the pane lands
    }

    @objc func toggleSidebarPane(_ sender: Any?) {
        sidebarItem.animator().isCollapsed.toggle()
    }

    /// View ▸ Show or Hide Skipped Folders: .git, node_modules, virtual environments and build output in the file list.
    @objc func toggleIgnoredFiles(_ sender: Any?) {
        UserDefaults.standard.set(!UserDefaults.standard.bool(forKey: "showIgnoredFiles"), forKey: "showIgnoredFiles")
        store.mode = .files
    }

    @objc func reloadBrowser(_ sender: Any?) {
        browser.reload()
    }

    @objc func focusComposer(_ sender: Any?) {
        chat.focusComposer()
    }

    @objc func newSession(_ sender: Any?) {
        chat.newSession()
    }

    @objc func stopSession(_ sender: Any?) {
        chat.stop()
    }

    @objc func stopRuns(_ sender: Any?) {
        runs.stopAll()
    }

    // MARK: Toolbar

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [Self.sidebarToolbarItem, Self.branchToolbarItem, .flexibleSpace, Self.browserToolbarItem]
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarDefaultItemIdentifiers(toolbar)
    }

    func toolbar(_ toolbar: NSToolbar, itemForItemIdentifier id: NSToolbarItem.Identifier, willBeInsertedIntoToolbar flag: Bool) -> NSToolbarItem? {
        if id == Self.branchToolbarItem { return branches.toolbarItem }
        let item = NSToolbarItem(itemIdentifier: id)
        item.isBordered = false
        item.target = self
        switch id {
        case Self.browserToolbarItem:
            item.label = "Browser"
            item.toolTip = "Show or hide the browser (⇧⌘B)"
            item.image = NSImage(systemSymbolName: "sidebar.trailing", accessibilityDescription: "Browser")
            item.action = #selector(toggleBrowser(_:))
        case Self.sidebarToolbarItem:
            item.label = "Sidebar"
            item.toolTip = "Show or hide the sidebar (⌃⌘S)"
            item.image = NSImage(systemSymbolName: "sidebar.leading", accessibilityDescription: "Sidebar")
            item.action = #selector(toggleSidebarPane(_:))
        default:
            return nil
        }
        return item
    }
}

final class FlatSplitView: NSSplitView {
    override var dividerColor: NSColor { Theme.border }
}

/// Lets the SwiftUI desk call back into the window controller, which does not exist yet when the view is built.
final class DeskActions {
    var discuss: ((PullRequest) -> Void)?
    var open: ((Repo) -> Void)?
    var rebase: ((RepoNews) -> Void)?
    var refresh: (() -> Void)?
    var openBranch: ((TeamBranch) -> Void)?
}

/// The middle pane: the conversation, with the catch-up or the pull request desk laid over it.
final class ContentViewController: NSViewController {
    enum Overlay: Hashable { case desk, home, file, homeRepo, team }

    private let chat: ChatViewController
    private let overlays: [Overlay: NSViewController]

    init(chat: ChatViewController, overlays: [Overlay: NSViewController]) {
        self.chat = chat
        self.overlays = overlays
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let root = NSView()
        for child in [chat] + Array(overlays.values) {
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
        overlays.values.forEach { $0.view.isHidden = true }
        view = root
    }

    func show(_ overlay: Overlay?) {
        loadViewIfNeeded()
        for (kind, controller) in overlays { controller.view.isHidden = kind != overlay }
        chat.view.isHidden = overlay != nil
    }
}
