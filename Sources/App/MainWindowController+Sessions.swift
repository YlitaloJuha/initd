import AppKit
import SwiftUI

/// The session tabs above the conversation: opening, renaming, splitting off and putting aside sessions, the menu of
/// every session at the strip's end, the new-session sheet, the menu of repos, and the secrets scan that used to run
/// from the repo rows. Which sessions are tabs, in what order and what they say is `SessionTabs` (Sources/Core).
extension MainWindowController {
    func wireSessions() {
        sessionTabs.onSelect = { [weak self] id in self?.selectSessionTab(id) }
        sessionTabs.onClose = { [weak self] id in
            guard let self, let record = self.chat.sessions.record(id) else { return }
            self.archive(record)
        }
        sessionTabs.onMenu = { [weak self] id in self?.sessionTabMenu(id) }
        sessionTabs.onNew = { [weak self] in self?.presentNewSession() }
        sessionTabs.onMore = { [weak self] anchor in self?.sessionsMenu().popUp(below: anchor) }
        // Another session in front without the repo changing: files, changes and git follow its working copy.
        chat.sessions.$currentID
            .removeDuplicates()
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.followWorkingCopy() }
            .store(in: &bag)
        // The tabs follow the sessions (started, renamed, put aside, reopened), the one in front and every state.
        chat.sessions.$records.map { _ in () }
            .merge(with: chat.sessions.$currentID.map { _ in () }, activity.$conversations.map { _ in () })
            .receive(on: RunLoop.main)
            .sink { [weak self] in self?.syncSessionTabs() }
            .store(in: &bag)
        // Scope repository checks to the Git target instead of launching work for the whole tree.
        store.$selectedID.removeDuplicates().receive(on: RunLoop.main)
            .sink { [weak self] _ in
                if let repo = self?.store.activeRepo { HealthStore.shared.scanSecrets(repo) }
            }.store(in: &bag)
    }

    // MARK: The tabs

    /// Puts the repo's open sessions on the strip, each with its state; the one in front is the active tab unless a
    /// screen (pull requests) covers the conversation. No tabs on the welcome, or before there is a repo.
    func syncSessionTabs() {
        let repo = main.overlay == .welcome ? nil : chat.current?.target.repo
        let states = Dictionary(activity.conversations.map { ($0.id, $0.state) }, uniquingKeysWith: { first, _ in first })
        let tabs = repo.map { SessionTabs.tabs(chat.sessions.records, repo: $0.id, current: chat.sessions.currentID, states: states) } ?? []
        sessionTabs.update(tabs, active: main.overlay == nil ? chat.sessions.currentID : nil)
        if main.showsSessionTabs != !tabs.isEmpty { main.showsSessionTabs = !tabs.isEmpty }
        updateGlim() // a screen over the conversation (or none) decides whether the status bar says "Waiting for you"
    }

    /// A tab was clicked: its session comes forward, as a notification or Next That Needs You brings one.
    func selectSessionTab(_ id: String) {
        guard let record = chat.sessions.record(id) else { return }
        if chat.current?.target.id == id, main.overlay == nil {
            main.reveal(.conversation)
            return
        }
        openSession(record)
    }

    /// A tab's right-click menu: rename, split off, finish (a session on its own branch), put aside.
    func sessionTabMenu(_ id: String) -> NSMenu? {
        guard let record = chat.sessions.record(id) else { return nil }
        let menu = NSMenu()
        menu.autoenablesItems = false
        if !record.isEmpty {
            addAction(to: menu, "Rename…") { [weak self] in self?.rename(record) }
            if !record.isReadOnly { addAction(to: menu, "Split Off…") { [weak self] in self?.presentNewSession(parent: record) } }
            if record.hasOwnWorkingCopy { addAction(to: menu, "Finish…") { [weak self] in self?.finishSession(record) } }
            menu.addItem(.separator())
        }
        addAction(to: menu, "Put Aside") { [weak self] in self?.archive(record) }
        return menu
    }

    /// The menu at the end of the strip: every open session (a tick on the one in front, its state or branch
    /// underneath), then the ones put aside, most recently used first, to reopen. Earlier sessions are also in
    /// Session ▸ Earlier Sessions.
    func sessionsMenu() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        guard let repo = chat.current?.target.repo else { return menu }
        let states = Dictionary(activity.conversations.map { ($0.id, $0.state) }, uniquingKeysWith: { first, _ in first })
        menu.addItem(.sectionHeader(title: "Open"))
        for record in SessionTabs.open(chat.sessions.records, repo: repo.id, current: chat.sessions.currentID) {
            let state = states[record.id] ?? .idle
            let item = addAction(to: menu, record.displayTitle) { [weak self] in self?.selectSessionTab(record.id) }
            item.state = main.overlay == nil && record.id == chat.sessions.currentID ? .on : .off
            item.subtitle = !state.line.isEmpty ? state.line
                : record.hasOwnWorkingCopy ? record.branch : record.readOnlyRef.map { "Read-only: \($0)" }
            item.image = Self.menuMark(state, alarm: false)
            item.setAccessibilityLabel(SessionTabs.label(record, state: state))
        }
        menu.addItem(.separator())
        menu.addItem(.sectionHeader(title: "Earlier"))
        let earlier = SessionTabs.putAside(chat.sessions.records, repo: repo.id)
        if earlier.isEmpty {
            addAction(to: menu, "None put aside") {}.isEnabled = false
        }
        for record in earlier {
            let item = addAction(to: menu, record.displayTitle) { [weak self] in self?.reopenSession(record) }
            item.subtitle = record.detail()
            item.setAccessibilityLabel("Reopen " + record.displayTitle)
        }
        return menu
    }

    /// `-open tabreport:<file>`: the strip as text, since a tooltip can't be pictured: whether it shows, then one tab
    /// a line (">" for the active one, "tab" or "menu" for where it shows, its mark, kind, title and tooltip).
    func writeTabReport(to path: String) {
        syncSessionTabs()
        let lines = sessionTabs.tabs.map { tab in
            [tab.id == sessionTabs.active ? ">" : " ", sessionTabs.shown.contains(tab.id) ? "tab" : "menu", tab.mark.rawValue, "\(tab.kind)", tab.title,
             tab.tooltip.replacingOccurrences(of: "\n", with: " / ")]
                .joined(separator: " | ")
        }
        let shown = "strip " + (main.showsSessionTabs ? "shown" : "hidden") + ", screen " + (main.overlay.map { "\($0)" } ?? "none")
        try? (([shown] + lines).joined(separator: "\n") + "\n").write(toFile: path, atomically: true, encoding: .utf8)
    }

    /// A legacy repo thread can be selected explicitly without switching folder tabs.
    func openSession(_ record: SessionRecord) {
        guard let repo = store.sessionLocations.first(where: { $0.id == record.repo }) else { return }
        main.reveal(.conversation)
        chat.show(session: record, repo: repo)
        followWorkingCopy()
    }

    // MARK: New session

    /// ⌘N, the strip's + and Split Off: the sheet that asks how the session starts, for the repo in the toolbar (also
    /// while a screen is in front). With a `parent`, the session is split off from it and starts knowing its
    /// conversation.
    func presentNewSession(parent: SessionRecord? = nil) {
        guard let window, window.attachedSheet == nil,
              let repo = parent.flatMap({ parent in store.sessionLocations.first { $0.id == parent.repo } }) ?? store.folder else { return }
        if !store.repos.contains(where: { $0.id == repo.id }) {
            main.reveal(.conversation)
            chat.showRepo(repo)
            chat.newSession()
            chat.focusComposer()
            return
        }
        Task { @MainActor in
            let (mine, theirs) = await BranchController.load(repo)
            let local = mine.filter { !$0.isRemote }.map(\.name)
            let base = await Self.defaultBase(of: repo, local: local)
            let taken = Set(local + (mine + theirs).filter(\.isRemote).map(\.shortName))
            let bases = [base] + local.filter { $0 != base }
            let model = NewSessionModel(repo: repo, parent: parent, bases: bases, base: base, taken: taken)
            let host = NSHostingController(rootView: NewSessionSheet(model: model))
            host.sizingOptions = [.preferredContentSize]
            let sheet = NSWindow(contentViewController: host)
            sheet.appearance = Theme.appearance
            sheet.backgroundColor = Theme.raised
            model.cancel = { [weak window, weak sheet] in if let sheet { window?.endSheet(sheet) } }
            model.start = { [weak self, weak window, weak sheet, weak model] request in
                guard let self, let model else { return }
                model.working = true
                Task { @MainActor in
                    if let problem = await self.startSession(request) {
                        model.working = false
                        model.problem = problem
                        return
                    }
                    if let sheet { window?.endSheet(sheet) }
                }
            }
            window.beginSheet(sheet, completionHandler: nil)
        }
    }

    /// What a new branch starts from: the repo's main line when it is a local branch, else what is checked out.
    private static func defaultBase(of repo: Repo, local: [String]) async -> String {
        let base = await BranchController.baseBranch(of: repo)
        let name = base.hasPrefix("origin/") ? String(base.dropFirst("origin/".count)) : base
        if local.contains(name) { return name }
        return repo.branch ?? local.first ?? "HEAD"
    }

    /// Makes the session: its worktree and branch first when it has one, then the record, then the first message.
    /// Returns what went wrong, in git's words, or nil.
    func startSession(_ request: NewSessionModel.Request) async -> String? {
        var record = SessionRecord(repo: request.repo.id, parentID: request.parent?.id, agent: request.parent?.agent ?? request.provider.rawValue, model: request.model, effort: request.effort)
        record.forkFrom = request.parent?.cliSessionID
        if let branch = request.branch {
            let path = SessionWorktree.path(repo: request.repo.id, branch: branch.name)
            Self.excludeWorktrees(in: request.repo)
            let result = await Shell.run("git", SessionWorktree.addArguments(branch: branch.name, path: path, base: branch.base), in: request.repo.url)
            guard result.ok else {
                return result.error.split(whereSeparator: \.isNewline).first.map(String.init) ?? "Git couldn't make the worktree."
            }
            record.workingCopy = path
            record.branch = branch.name
            record.base = branch.base
        }
        chat.sessions.update(record)
        openSession(record)
        if let parent = request.parent, let conversation = chat.current, conversation.record.id == record.id {
            chat.add(.note(kind: .info, text: record.forkFrom == nil
                ? "Split off from “\(parent.displayTitle)”, which hasn't run yet: this session starts fresh."
                : "Split off from “\(parent.displayTitle)”: Claude starts with that conversation."), to: conversation, forceScroll: true)
        }
        if !request.message.isEmpty { chat.send(request.message) }
        return nil
    }

    /// Keeps `.claude/worktrees/` out of the repo's own status, in its local exclude file (never shared).
    private static func excludeWorktrees(in repo: Repo) {
        let gitFolder = repo.url.appendingPathComponent(".git")
        var isFolder: ObjCBool = false
        guard FileManager.default.fileExists(atPath: gitFolder.path, isDirectory: &isFolder), isFolder.boolValue else { return }
        let exclude = gitFolder.appendingPathComponent("info/exclude")
        let existing = (try? String(contentsOf: exclude, encoding: .utf8)) ?? ""
        guard let updated = SessionWorktree.excluding(existing) else { return }
        try? FileManager.default.createDirectory(at: exclude.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? updated.write(to: exclude, atomically: true, encoding: .utf8)
    }

    // MARK: Finishing a branch session

    /// Puts a session on its own branch aside, and removes its worktree when nothing would be lost: the worktree is
    /// clean and the branch is merged or pushed. The branch itself always stays.
    func finishSession(_ record: SessionRecord) {
        guard record.hasOwnWorkingCopy, let branch = record.branch, let window,
              let repo = store.repos.first(where: { $0.id == record.repo }) else { return }
        let folder = URL(fileURLWithPath: record.workingCopy)
        Task { @MainActor in
            let status = await Shell.run("git", ["status", "--porcelain"], in: folder)
            let merged = await Shell.run("git", ["branch", "--merged", record.base ?? "HEAD", "--format=%(refname:short)"], in: repo.url)
            let ahead = await Shell.run("git", ["rev-list", "--count", "@{upstream}..HEAD"], in: folder)
            let clean = status.ok && status.output.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            let isMerged = merged.ok && merged.output.split(whereSeparator: \.isNewline).contains { $0 == branch }
            let isPushed = ahead.ok && ahead.output.trimmingCharacters(in: .whitespacesAndNewlines) == "0"
            let alert = NSAlert()
            alert.messageText = "Finish “\(record.displayTitle)”?"
            let removable = clean && (isMerged || isPushed)
            if removable {
                alert.informativeText = "\(branch) is \(isMerged ? "merged" : "pushed") and its folder has no changes. The worktree folder goes; the branch stays, and the session moves to Earlier."
                alert.addButton(withTitle: "Remove Worktree")
                alert.addButton(withTitle: "Keep Worktree")
            } else {
                alert.informativeText = clean
                    ? "\(branch) isn't merged or pushed yet, so its worktree stays. The session moves to Earlier."
                    : "Its folder has changes that aren't committed, so the worktree stays. The session moves to Earlier."
                alert.addButton(withTitle: "Move to Earlier")
            }
            alert.addButton(withTitle: "Cancel")
            alert.beginSheetModal(for: window) { [weak self] response in
                guard let self else { return }
                let remove = removable && response == .alertFirstButtonReturn
                let keep = removable ? response == .alertSecondButtonReturn : response == .alertFirstButtonReturn
                guard remove || keep else { return }
                Task { @MainActor in
                    if remove {
                        let result = await Shell.run("git", SessionWorktree.removeArguments(path: record.workingCopy), in: repo.url)
                        if result.ok { self.chat.worktreeRemoved(record.id) }
                    }
                    self.archive(record)
                }
            }
        }
    }

    /// Puts a session aside (its tab's ✕, Session ▸ Archive Session): it moves to Earlier and its process ends. When
    /// it was in front, the tab beside it comes forward; the last one leaves a new session. A session on its own
    /// branch keeps its worktree (Finish… is the way to remove it).
    func archive(_ record: SessionRecord) {
        guard chat.current?.target.id == record.id else { return chat.archive(record) }
        let tabs = sessionTabs.tabs.map(\.id)
        let next = SessionTabs.neighbour(of: record.id, in: tabs).flatMap { chat.sessions.record($0) }
        chat.archiveCurrent(showing: next)
    }

    func reopenSession(_ record: SessionRecord) {
        guard let repo = store.sessionLocations.first(where: { $0.id == record.repo }) else { return }
        main.reveal(.conversation)
        chat.showRepo(repo)
        chat.reopen(record)
    }

    /// Asks for a new name in a sheet; an empty name gives the session back its first message as title.
    func rename(_ record: SessionRecord) {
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

    /// Every repo, each with its most urgent session state; the one showing is ticked. Then the repo's problems and
    /// the repos folder. It opens below the toolbar's repo widget.
    func popRepoMenu(below anchor: NSView) {
        repoMenu().popUp(below: anchor)
    }

    /// `-open repomenu:<file>`: the repo menu as text.
    func writeRepoMenuReport(to path: String) {
        Self.writeMenuReport(repoMenu(), to: path)
    }

    /// A menu as text, one item a line ("✓" for a ticked one, then its title, subtitle, whether it has a mark and
    /// whether it is disabled; "## title" for a section's header), since an open menu can't be pictured.
    static func writeMenuReport(_ menu: NSMenu, to path: String) {
        let lines = menu.items.map { item -> String in
            if item.isSeparatorItem { return "---" }
            if item.isSectionHeader { return "## " + item.title }
            return [item.state == .on ? "✓" : " ", item.title, item.subtitle ?? "", item.image == nil ? "" : "[mark]", item.isEnabled ? "" : "(disabled)"]
                .filter { !$0.isEmpty }.joined(separator: " | ")
        }
        try? (lines.joined(separator: "\n") + "\n").write(toFile: path, atomically: true, encoding: .utf8)
    }

    private func repoMenu() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        for repo in store.repos.sorted(by: { $0.name.lowercased() < $1.name.lowercased() }) {
            let state = activity.states[repo.id]?.state ?? .idle
            let title = store.root.flatMap { ReaderPaths.relative(repo.id, to: $0.path) } ?? repo.name
            let item = addAction(to: menu, title) { [weak self] in self?.pickRepo(repo) }
            item.state = repo.id == store.activeRepo?.id ? .on : .off
            var notes: [String] = []
            if let line = Self.menuLine(state) { notes.append(line) }
            if let place = HealthStore.shared.alarms[repo.id] { notes.append("Secret may be committed (\(place))") }
            item.subtitle = notes.isEmpty ? repo.branch : notes.joined(separator: " · ")
            item.image = Self.menuMark(state, alarm: HealthStore.shared.alarms[repo.id] != nil)
            item.setAccessibilityLabel(repo.name + (notes.isEmpty ? "" : ", " + notes.joined(separator: ", ")))
        }
        menu.addItem(.separator())
        if let repo = store.activeRepo {
            addAction(to: menu, "\(repo.name) Problems") { [weak self] in self?.showProblems(of: repo) }
        }
        addAction(to: menu, "Open File or Folder…") { NSApp.sendAction(#selector(AppDelegate.openWorkspace(_:)), to: nil, from: nil) }
        return menu
    }

    private func pickRepo(_ repo: Repo) {
        store.selectedID = repo.id
        showTool(.files)
        if let root = store.editorFolder, let path = ReaderPaths.relative(repo.id, to: root.id) {
            fileTree.reveal(path)
        }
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
}
