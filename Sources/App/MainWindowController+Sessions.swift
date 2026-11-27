import AppKit

/// The sessions sidebar and the repo picker at its foot: opening, renaming and putting aside sessions, the menu of
/// repos, and the secrets scan that used to run from the repo rows.
extension MainWindowController {
    func wireSessions() {
        sidebarActions.openSession = { [weak self] in self?.openSession($0) }
        sidebarActions.newSession = { [weak self] in self?.newSessionFromSidebar() }
        sidebarActions.archive = { [weak self] in self?.archive($0) }
        sidebarActions.rename = { [weak self] in self?.rename($0) }
        sidebarActions.reopen = { [weak self] in self?.reopenSession($0) }
        sidebarActions.repoMenu = { [weak self] in self?.popRepoMenu(above: $0) }
        // Each repo's secrets are scanned once when it is first seen; `syncNeedsYou` scans again when a turn ends.
        store.$repos
            .receive(on: RunLoop.main)
            .sink { repos in repos.forEach { HealthStore.shared.scanSecrets($0) } }
            .store(in: &bag)
    }

    /// Brings a session forward, picking its repo first when another one is showing.
    func openSession(_ record: SessionRecord) {
        guard store.repos.contains(where: { $0.id == record.repo }) else { return }
        main.reveal(.conversation)
        store.pendingSessionID = record.id
        if store.selectedID == record.repo {
            showSelection()
        } else {
            store.selectedID = record.repo // showSelection follows, and takes the pending session
        }
    }

    /// The sidebar's +: a new session in the repo picked at the bottom, even while a screen is in front.
    private func newSessionFromSidebar() {
        guard let repo = store.activeRepo else { return }
        if store.selectedID != repo.id { store.selectedID = repo.id }
        DispatchQueue.main.async { self.newSession(nil) }
    }

    private func archive(_ record: SessionRecord) {
        if chat.current?.target.id == record.id {
            chat.archiveCurrent()
        } else {
            chat.archive(record)
        }
    }

    private func reopenSession(_ record: SessionRecord) {
        guard let repo = store.repos.first(where: { $0.id == record.repo }) else { return }
        main.reveal(.conversation)
        if store.selectedID != repo.id { store.selectedID = repo.id }
        DispatchQueue.main.async { self.chat.reopen(record) }
    }

    /// Asks for a new name in a sheet; an empty name gives the session back its first message as title.
    private func rename(_ record: SessionRecord) {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = "Rename session"
        alert.addButton(withTitle: "Rename")
        alert.addButton(withTitle: "Cancel")
        let field = NSTextField(string: record.displayTitle)
        field.frame = NSRect(x: 0, y: 0, width: Metric.emptyStateWidth, height: Metric.field)
        field.setAccessibilityLabel("Session name")
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            self?.chat.rename(record.id, to: field.stringValue)
        }
    }

    // MARK: The repo menu

    /// Every repo, home first, each with its most urgent session state; the one showing is ticked. Then setting up
    /// a home repo (when there is none), the repo's health and the repos folder.
    func popRepoMenu(above anchor: NSView) {
        repoMenu().popUp(above: anchor)
    }

    /// `-open repomenu:<file>`: the repo menu as text, one item a line ("✓" for the one showing, then its title,
    /// subtitle and whether it has a mark), since an open menu can't be pictured.
    func writeRepoMenuReport(to path: String) {
        let lines = repoMenu().items.map { item -> String in
            if item.isSeparatorItem { return "---" }
            return [item.state == .on ? "✓" : " ", item.title, item.subtitle ?? "", item.image == nil ? "" : "[mark]"]
                .filter { !$0.isEmpty }.joined(separator: " | ")
        }
        try? (lines.joined(separator: "\n") + "\n").write(toFile: path, atomically: true, encoding: .utf8)
    }

    private func repoMenu() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        let repos = store.repos.sorted { a, b in
            (a.id == store.home?.id ? 0 : 1, a.name.lowercased()) < (b.id == store.home?.id ? 0 : 1, b.name.lowercased())
        }
        for repo in repos {
            let state = activity.states[repo.id]?.state ?? .idle
            let item = addAction(to: menu, repo.name) { [weak self] in self?.pickRepo(repo) }
            item.state = repo.id == store.activeRepo?.id ? .on : .off
            var notes: [String] = []
            if let line = Self.menuLine(state) { notes.append(line) }
            if let place = HealthStore.shared.alarms[repo.id] { notes.append("Secret may be committed (\(place))") }
            item.subtitle = notes.isEmpty ? repo.branch : notes.joined(separator: " · ")
            item.image = Self.menuMark(state, alarm: HealthStore.shared.alarms[repo.id] != nil)
            item.setAccessibilityLabel(repo.name + (notes.isEmpty ? "" : ", " + notes.joined(separator: ", ")))
        }
        menu.addItem(.separator())
        if store.home == nil, store.root != nil {
            addAction(to: menu, "Create Home Repo") { [weak self] in self?.createHomeRepo() }
        }
        if let repo = store.activeRepo {
            addAction(to: menu, "\(repo.name) Health") { [weak self] in self?.showHealth(of: repo) }
        }
        addAction(to: menu, "Repos Folder…") { NSApp.sendAction(#selector(AppDelegate.openWorkspace(_:)), to: nil, from: nil) }
        return menu
    }

    private func pickRepo(_ repo: Repo) {
        main.reveal(.conversation)
        store.selectedID = repo.id
    }

    /// One line on what a repo's sessions are doing, for the menu; quiet repos show their branch instead.
    private static func menuLine(_ state: NeedsYou.State) -> String? {
        switch state {
        case .waiting: return "Needs you"
        case .working: return "Working"
        case .ready: return "Ready for review"
        case .failed: return "Stopped with an error"
        case .idle, .stopped: return nil
        }
    }

    /// A small dot in the state's colour (the accent only for what needs you), or a warning mark for a secret.
    private static func menuMark(_ state: NeedsYou.State, alarm: Bool) -> NSImage? {
        if alarm {
            let image = NSImage(systemSymbolName: "exclamationmark.triangle.fill", accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .regular).applying(.init(paletteColors: [Theme.removed])))
            return image
        }
        let colour: NSColor
        switch state {
        case .waiting: colour = Theme.accent
        case .working: colour = Theme.muted
        case .ready: colour = Theme.text
        case .failed: colour = Theme.removed
        case .idle, .stopped: return nil
        }
        let side = IconSize.stateDot
        let image = NSImage(size: NSSize(width: side, height: side), flipped: false) { rect in
            colour.setFill()
            NSBezierPath(ovalIn: rect).fill()
            return true
        }
        image.isTemplate = false
        return image
    }

    /// Creates `<repos folder>/home` with the starting files and makes it the home repo.
    private func createHomeRepo() {
        guard let root = store.root else { return }
        let store = self.store
        Task.detached(priority: .userInitiated) {
            let outcome = HomeSetup.create(in: root)
            await MainActor.run {
                switch outcome {
                case .created(let home), .createdWithoutCommit(let home, _):
                    store.adoptHome(at: home)
                    store.selectedID = WorkspaceStore.homeScreenID
                case .refused:
                    store.selectedID = WorkspaceStore.homeScreenID // Home says why and offers the other way
                }
            }
        }
    }
}
