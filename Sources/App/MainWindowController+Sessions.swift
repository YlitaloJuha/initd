import AppKit
import SwiftUI

/// The sessions sidebar and the repo picker at its foot: opening, renaming and putting aside sessions, the menu of
/// repos, and the secrets scan that used to run from the repo rows.
extension MainWindowController {
    func wireSessions() {
        sidebarActions.openSession = { [weak self] in self?.openSession($0) }
        sidebarActions.newSession = { [weak self] in self?.newSessionFromSidebar() }
        sidebarActions.archive = { [weak self] in self?.archive($0) }
        sidebarActions.rename = { [weak self] in self?.rename($0) }
        sidebarActions.reopen = { [weak self] in self?.reopenSession($0) }
        sidebarActions.splitOff = { [weak self] in self?.presentNewSession(parent: $0) }
        sidebarActions.finish = { [weak self] in self?.finishSession($0) }
        sidebarActions.repoMenu = { [weak self] in self?.popRepoMenu(above: $0) }
        // Another session in front without the repo changing: files, changes and git follow its working copy.
        chat.sessions.$currentID
            .removeDuplicates()
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.followWorkingCopy() }
            .store(in: &bag)
        // Each repo's secrets are scanned once when it is first seen; `syncNeedsYou` scans again when a turn ends.
        store.$repos
            .receive(on: RunLoop.main)
            .sink { repos in repos.forEach { HealthStore.shared.scanSecrets($0) } }
            .store(in: &bag)
    }

    /// Brings a session forward, picking its repo first when another one is showing.
    func openSession(_ record: SessionRecord) {
        guard let repo = store.repos.first(where: { $0.id == record.repo }) else { return }
        main.reveal(.conversation)
        store.pendingSessionID = record.id
        if store.selectedID == record.repo {
            showSelection()
        } else {
            // In front at once, so a message can follow; showSelection comes after and finds it there.
            chat.show(session: record, repo: repo, home: store.home?.url)
            store.selectedID = record.repo
        }
    }

    /// The sidebar's +: the new-session sheet for the repo picked at the bottom, even while a screen is in front.
    private func newSessionFromSidebar() {
        presentNewSession()
    }

    // MARK: New session

    /// ⌘N, the sidebar's + and Split Off: the sheet that asks how the session starts. With a `parent`, the session
    /// is split off from it and starts knowing its conversation.
    func presentNewSession(parent: SessionRecord? = nil) {
        guard let window, window.attachedSheet == nil,
              let repo = parent.flatMap({ parent in store.repos.first { $0.id == parent.repo } }) ?? store.activeRepo else { return }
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
        var record = SessionRecord(repo: request.repo.id, parentID: request.parent?.id, model: request.model, effort: request.effort)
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

    func archive(_ record: SessionRecord) {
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

    /// The same menu below the toolbar's repo widget.
    func popRepoMenu(below anchor: NSView) {
        repoMenu().popUp(below: anchor)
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
