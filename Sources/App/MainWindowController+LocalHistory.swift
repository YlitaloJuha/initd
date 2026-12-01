import AppKit

/// Local history in the window: the recorder is told which repos are open, the History tool window lists a file's
/// local versions beside its commits and the repo's Recent changes, and a version is put back through the editor's
/// save rules. Recording is `LocalHistoryRecorder`; the rules are `Core/LocalHistory.swift`.
///
/// Launch actions:
///   -open localhistory:<path>                  the file's history with its local versions (a path inside the repo)
///   -open localpick:<n>                         the n-th local version clicked (1 the newest); in Recent changes the
///                                               n-th file's change
///   -open localrevert:<n>[|before]              the n-th local version's Revert to This Version; in Recent changes the
///                                               n-th file's (`before`: Revert to Before This Change)
///   -open recentchanges                         View ▸ Recent Changes for the repo in front
///   -open localreport:<file>[|<seconds>]        the History window as text, and what the store keeps
///   -open localwait:<seconds>                   holds the local-history actions after it (pick, revert, report)
///   -open localsave:<path>|<text>               writes the file as the editor's save would, kept as "Saved"
///   -open localedit:<who>|<path>|<text>[|<minutes ago>]  a version made by `claude=<title>`, `outside`,
///                                               `replace=<detail>`, `revert=<detail>` or `saved`, dated that long ago
/// In `<text>`, `\n` is a new line. Versions made this way are real: they go into the Debug build's own store.
extension MainWindowController {
    func wireLocalHistory() {
        history.revert = { [weak self] version in self?.revertToLocalVersion(version) }
        history.modeChanged = { [weak self] mode in
            guard let self else { return }
            if mode == .recent { self.showRecentChanges(nil) } else { self.history.mode = .file }
        }
        history.showFile = { [weak self] path in
            guard let self, let repo = self.history.recentRepo else { return }
            self.showHistory(of: repo.url.appendingPathComponent(path))
        }
        // Which repo a saved file belongs to: the repos and the session's own worktree.
        store.$repos.combineLatest(store.$sessionWorkingCopy)
            .sink { repos, own in LocalHistoryRecorder.shared.setRoots((repos + (own.map { [$0] } ?? [])).map(\.url.path)) }
            .store(in: &bag)
        NotificationCenter.default.addObserver(forName: .localHistoryChanged, object: nil, queue: .main) { [weak self] note in
            self?.localHistoryChanged(note.object as? String)
        }
    }

    /// Something new was kept: the History window shows it, a moment later (a turn keeps many files at once).
    private func localHistoryChanged(_ root: String?) {
        Self.pendingLocalReload?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self, let root else { return }
            if self.history.mode == .recent, let repo = self.history.recentRepo, LocalHistoryStore.normal(repo.url.path) == root {
                self.loadRecentChanges()
            } else if self.history.path != nil, let repo = self.historyRepo, LocalHistoryStore.normal(repo.url.path) == root {
                self.loadLocalVersions()
            }
        }
        Self.pendingLocalReload = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.localReloadDelay, execute: work)
    }

    private static var pendingLocalReload: DispatchWorkItem?
    private static let localReloadDelay: TimeInterval = 0.3

    /// The file's local versions, read off the main thread.
    func loadLocalVersions() {
        guard let path = history.path, let repo = historyRepo else { return }
        LocalHistoryRecorder.shared.versions(of: path, root: repo.url.path) { [weak self] versions in
            self?.history.finishLocal(versions, for: path)
        }
    }

    // MARK: Recent changes

    /// View ▸ Recent Changes: what changed in the repo lately, a change at a time, in the History tool window.
    @objc func showRecentChanges(_ sender: Any?) {
        guard let repo = store.activeWorkingCopy else { return }
        history.beginRecent(repo)
        showTool(.history)
        loadRecentChanges()
    }

    func loadRecentChanges() {
        guard let repo = history.recentRepo else { return }
        LocalHistoryRecorder.shared.recent(root: repo.url.path) { [weak self] groups in
            guard let self, self.history.recentRepo?.id == repo.id else { return }
            self.history.finishRecent(groups)
        }
    }

    // MARK: Reverting

    /// Revert to This Version. A file open in the editor takes the version into its text as one undo step (and is
    /// saved when it had nothing unsaved); any other file is written as a save would write it. Either way the revert
    /// is kept as a version of its own, so it can be undone from here too.
    func revertToLocalVersion(_ version: LocalVersion) {
        guard let blob = version.blob, let repo = history.mode == .recent ? history.recentRepo : historyRepo else { return }
        let url = repo.url.appendingPathComponent(version.path)
        let path = ReaderPaths.normal(url.path)
        let action = LocalAction(kind: .revert, detail: LocalHistory.revertDetail(to: version))
        LocalHistoryRecorder.shared.content(blob) { [weak self] data in
            guard let self else { return }
            guard let data else { return self.cannotRevert(url, "That version is no longer kept in local history.") }
            if let buffer = self.reader.buffers[path] {
                switch self.reader.revertInBuffer(buffer, to: data, as: action) {
                case .saved, .same: break
                case .unsaved: self.openInReader(.file, path: path, keep: true) // the change is in its tab, unsaved
                case .notText: self.cannotRevert(url, "That version is not text the editor can put back exactly as it was.")
                case .notSaved: self.openInReader(.file, path: path, keep: true) // the bar says the disk changed meanwhile
                }
                return
            }
            DispatchQueue.global(qos: .userInitiated).async { [weak self] in
                let before = try? Data(contentsOf: url)
                do {
                    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                    try FileSave.write(data, to: url)
                } catch {
                    DispatchQueue.main.async { self?.cannotRevert(url, error.localizedDescription) }
                    return
                }
                LocalHistoryRecorder.shared.record(url.path, action, before: before, after: data, root: repo.url.path)
                // Tabs and the index read the file again at once, as after Claude's edits.
                DispatchQueue.main.async { NotificationCenter.default.post(name: .claudeChangedFiles, object: [url]) }
            }
        }
    }

    private func cannotRevert(_ url: URL, _ why: String) {
        reader.alert("Couldn't revert “\(url.lastPathComponent)”", why, buttons: ["OK"]) { _ in }
    }

    // MARK: Launch actions

    /// Writes in the order asked, off the main thread.
    private static let fixtureWrites = DispatchQueue(label: "initd.local-history-fixture")

    func localHistoryLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "localhistory":
            guard let repo = store.activeWorkingCopy, !argument.isEmpty else { return true }
            showHistory(of: repo.url.appendingPathComponent(argument))
        case "recentchanges":
            showRecentChanges(nil)
        case "localwait":
            Self.turnAt = max(Date(), Self.turnAt).addingTimeInterval(Double(argument) ?? 1)
        case "localpick", "localrevert":
            let parts = argument.split(separator: "|").map(String.init)
            guard let n = parts.first.flatMap(Int.init), n > 0 else { return true }
            inTurn { $0.afterLocalLoads { [weak self] in
                guard let self else { return }
                if self.history.mode == .recent {
                    let files = self.history.recentFiles
                    guard files.indices.contains(n - 1) else { return }
                    let (group, file) = files[n - 1]
                    if name == "localpick" { self.history.pickRecent(group, file); return }
                    if let target = parts.count > 1 && parts[1] == "before" ? file.previous : file.version { self.revertToLocalVersion(target) }
                    return
                }
                let local = self.history.local
                guard local.indices.contains(n - 1) else { return }
                if name == "localpick" { self.history.pick(.local(local[n - 1])) } else { self.revertToLocalVersion(local[n - 1]) }
            } }
        case "localreport":
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            guard let file = parts.first else { return true }
            let wait = parts.count > 1 ? Double(parts[1]) ?? 2 : 2
            inTurn { controller in
                DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak controller] in
                    guard let controller else { return }
                    let rows = controller.history.reportText()
                    LocalHistoryRecorder.shared.usage { usage in
                        let kept = "kept: \(usage.versions) versions, \(usage.blobs) blobs, \(usage.bytes) bytes\n"
                        try? (rows + kept).write(toFile: file, atomically: true, encoding: .utf8)
                    }
                }
            }
        case "localsave", "localedit":
            var parts = argument.components(separatedBy: "|")
            let who = name == "localsave" ? "saved" : parts.isEmpty ? "" : parts.removeFirst()
            guard parts.count >= 2, let repo = store.activeWorkingCopy, let action = Self.fixtureAction(who) else { return true }
            let url = repo.url.appendingPathComponent(parts[0])
            let text = Data(parts[1].replacingOccurrences(of: "\\n", with: "\n").utf8)
            let date = Date().addingTimeInterval(-60 * (parts.count > 2 ? Double(parts[2]) ?? 0 : 0))
            Self.fixtureWrites.async {
                let before = try? Data(contentsOf: url)
                try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                guard (try? FileSave.write(text, to: url)) != nil else { return }
                LocalHistoryRecorder.shared.record(url.path, action, before: before, after: text, date: date, root: repo.url.path)
            }
        default:
            return false
        }
        return true
    }

    /// `claude=<title>`, `outside`, `replace=<detail>`, `revert=<detail>`, `saved`.
    private static func fixtureAction(_ who: String) -> LocalAction? {
        let parts = who.split(separator: "=", maxSplits: 1).map(String.init)
        guard let kind = parts.first.flatMap(LocalVersion.Kind.init(rawValue:)) else { return nil }
        return LocalAction(kind: kind, detail: parts.count > 1 ? parts[1] : nil)
    }

    /// When the next local-history launch action may run: `localwait:<seconds>` holds the ones after it (to let a
    /// navigation step type into a file first, say).
    private static var turnAt = Date.distantPast

    private func inTurn(_ step: @escaping (MainWindowController) -> Void) {
        let at = max(Date(), Self.turnAt)
        Self.turnAt = at
        DispatchQueue.main.asyncAfter(deadline: .now() + at.timeIntervalSinceNow) { [weak self] in
            guard let self else { return }
            step(self)
        }
    }

    /// Runs once the history and its local versions have been read (launch actions come in a row, faster than both).
    private func afterLocalLoads(_ step: @escaping () -> Void, tries: Int = 50) {
        guard !history.loading && !history.recentLoading || tries == 0 else {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in self?.afterLocalLoads(step, tries: tries - 1) }
            return
        }
        // The local versions come off the recorder's queue, which may still be writing a fixture's versions.
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.localReloadDelay * 2, execute: step)
    }
}
