import AppKit

extension Notification.Name {
    /// A file's Show History (the tree's and the editor tab's menus): the object is the file's URL.
    static let showFileHistory = Notification.Name("initd.showFileHistory")
}

/// The History tool window (`HistoryPanel`): one file's commits, read with `git log --follow` off the main thread.
/// Opened from View ▸ Show File History (the file in front), a file's right-click menu in the tree or on its tab.
///
/// Launch actions:
///   -open filehistory:<path>              the file's history, as Show History does (path inside the repo)
///   -open historyclick:<n>                the n-th row clicked (1 is the top; uncommitted changes count when shown)
///   -open historycompare:<n>              the n-th row ⌘-clicked: compared with the row picked before it
///   -open historycurrent:<n>              the n-th row's Compare with Current File
///   -open historyreport:<file>[|<seconds>] the rows as text
extension MainWindowController {
    func wireHistory() {
        history.open = { [weak self] subject in self?.openHistoryDiff(subject) }
        history.reload = { [weak self] in
            guard let self else { return }
            if self.history.mode == .recent { return self.loadRecentChanges() }
            guard let path = self.history.path, let repo = self.historyRepo else { return }
            self.loadHistory(path, in: repo)
        }
        wireLocalHistory() // local versions and recent changes: MainWindowController+LocalHistory.swift
        NotificationCenter.default.addObserver(forName: .showFileHistory, object: nil, queue: .main) { [weak self] note in
            guard let url = note.object as? URL else { return }
            self?.showHistory(of: url)
        }
    }

    /// View ▸ Show File History: the file in front in the editor.
    @objc func showFileHistory(_ sender: Any?) {
        guard let path = historyCandidate else { return }
        showHistory(of: URL(fileURLWithPath: path))
    }

    /// The file in front, when it is one of the repo's files (a diff of a file counts as the file).
    private var historyCandidate: String? {
        guard let tab = reader.state.active, [.file, .diff, .compare].contains(tab.kind), reader.rootPath != nil else { return nil }
        return tab.path
    }

    func validateHistoryMenuItem(_ item: NSMenuItem) -> Bool? {
        if item.action == #selector(showRecentChanges(_:)) { return store.activeWorkingCopy != nil }
        guard item.action == #selector(showFileHistory(_:)) else { return nil }
        return historyCandidate != nil
    }

    /// Shows a file's history: the repo it belongs to, its path inside it, the tool window brought forward.
    func showHistory(of url: URL) {
        let full = ReaderPaths.normal(url.path)
        let repo = (store.activeWorkingCopy.map { [$0] } ?? []) + store.repos
        guard let owner = repo.first(where: { ReaderPaths.relative(full, to: ReaderPaths.normal($0.url.path)) != nil }),
              let path = ReaderPaths.relative(full, to: ReaderPaths.normal(owner.url.path)) else { return }
        historyRepo = owner
        showTool(.history)
        loadHistory(path, in: owner)
    }

    private func loadHistory(_ path: String, in repo: Repo) {
        history.begin(path)
        loadLocalVersions()
        let folder = repo.url
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let log = Subprocess.run(["git"] + FileLog.arguments(path: path), in: folder)
            let status = Subprocess.run(["git", "status", "--porcelain", "--", path], in: folder)
            let revisions = log.status == 0 ? FileLog.revisions(String(decoding: log.output, as: UTF8.self), path: path) : nil
            let uncommitted = status.status == 0 && !String(decoding: status.output, as: UTF8.self)
                .trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            DispatchQueue.main.async {
                guard let self, self.history.path == path else { return }
                self.history.finish(revisions, uncommitted: uncommitted)
            }
        }
    }

    /// A row's diff in the editor, in the repo the history was read from. Uncommitted changes open as the file's own
    /// diff tab, which follows the disk; a commit or a comparison as a read-only revision tab.
    private func openHistoryDiff(_ subject: DiffSubject) {
        guard let repo = history.mode == .recent ? history.recentRepo : historyRepo else { return }
        if subject.sides == .workingTree {
            if store.selectedID != repo.id, store.repos.contains(where: { $0.id == repo.id }) { store.selectedID = repo.id }
            openInReader(.diff, path: repo.url.appendingPathComponent(subject.file).path, keep: false)
        } else {
            openRevisionDiff(subject, in: repo)
        }
    }

    /// The repo the History window's file belongs to.
    var historyRepo: Repo? {
        get { history.repo }
        set { history.repo = newValue }
    }

    func historyLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "filehistory":
            guard let repo = store.activeWorkingCopy, !argument.isEmpty else { return true }
            showHistory(of: repo.url.appendingPathComponent(argument))
        case "historyclick", "historycompare", "historycurrent":
            afterHistoryLoads { [weak self] in
                guard let self, let n = Int(argument), self.history.rows.indices.contains(n - 1) else { return }
                let row = self.history.rows[n - 1]
                switch name {
                case "historyclick": self.history.pick(row)
                case "historycompare": self.history.compare(with: row)
                default: if case .commit(let revision) = row { self.history.compareWithCurrent(revision) }
                }
            }
        case "historyreport":
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            guard let file = parts.first else { return true }
            let wait = parts.count > 1 ? Double(parts[1]) ?? 2 : 2
            DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
                try? self?.history.reportText().write(toFile: file, atomically: true, encoding: .utf8)
            }
        default:
            return localHistoryLaunchAction(name, argument)
        }
        return true
    }

    /// Runs once the history has been read (launch actions come in a row, faster than git).
    private func afterHistoryLoads(_ step: @escaping () -> Void, tries: Int = 50) {
        if !history.loading || tries == 0 { step(); return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in self?.afterHistoryLoads(step, tries: tries - 1) }
    }
}
