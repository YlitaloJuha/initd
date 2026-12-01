import AppKit

/// Merge conflicts: the merge view as an editor tab (`ReaderTab.Kind.merge`, drawn by `MergeView`), opened from the
/// Commit tool window's Merge conflicts or the bar above a conflicted file; F7 in it (MainWindowController+Reader.swift);
/// Mark resolved staging the file and saying what is left; and their launch actions.
extension MainWindowController {
    func wireMerge() {
        reader.document.mergeView = { [weak self] path in self?.mergeView(for: path) }
        NotificationCenter.default.addObserver(forName: .resolveConflicts, object: nil, queue: .main) { [weak self] note in
            guard let path = note.object as? String else { return }
            MainActor.assumeIsolated { self?.openMerge(path) }
        }
        NotificationCenter.default.addObserver(forName: .markConflictResolved, object: nil, queue: .main) { [weak self] note in
            guard let path = note.object as? String else { return }
            MainActor.assumeIsolated {
                guard let self else { return }
                Task { @MainActor in
                    await self.files.markResolved(path)
                    self.afterResolving()
                }
            }
        }
    }

    /// The merge view in front, if the editor shows one.
    var mergeInFront: MergeView? {
        guard main.overlay == nil, main.visible.reader, let tab = reader.active, tab.kind == .merge else { return nil }
        return merges.view(at: tab.path)
    }

    /// Opens a conflicted file (relative to the active repo) in the merge view, as a kept tab in the editor.
    func openMerge(_ relative: String) {
        guard let repo = store.activeWorkingCopy else { return }
        let path = ReaderPaths.normal(repo.url.appendingPathComponent(relative).path)
        main.reveal(.reader)
        reader.open(.merge, path: path, in: repo, keep: true)
    }

    /// The tab's view: the one already made for the file (its work kept while the app runs), or a new one.
    private func mergeView(for path: String) -> NSView? {
        guard let repo = reader.repo, let relative = ReaderPaths.relative(path, to: ReaderPaths.normal(repo.url.path)) else { return nil }
        return merges.view(at: path) {
            let files = self.files
            let view = MergeView(repo: repo.url, path: relative) { [weak files] in
                (files?.operation, repo.branch, await files?.incomingName())
            }
            view.onWritten = { [weak self] view in self?.stage(view) }
            view.onOpenFile = { view in
                NotificationCenter.default.post(name: .openFile, object: view.repo.appendingPathComponent(view.path), userInfo: ["keep": true])
            }
            return view
        }
    }

    /// After Mark resolved wrote the file: `git add`, then the merge tab gives way to the file, and the user is told
    /// what is left. Nothing is committed and no merge or rebase is continued.
    private func stage(_ view: MergeView) {
        Task { @MainActor in
            guard await files.markResolved(view.path) else {
                view.failed(files.conflictNote?.text ?? "Couldn't stage it.")
                return
            }
            let path = ReaderPaths.normal(view.repo.appendingPathComponent(view.path).path)
            merges.forget(path)
            if let index = reader.state.index(of: .merge, path: path) { reader.close { $0.close(index) } }
            NotificationCenter.default.post(name: .openFile, object: URL(fileURLWithPath: path), userInfo: ["keep": true])
            afterResolving()
        }
    }

    /// What is left goes where it is seen: the editor's bar for a moment, and the Commit tool window, which comes
    /// forward once nothing conflicts any more (committing is the next step there).
    private func afterResolving() {
        refreshChanges()
        if let note = files.conflictNote?.text { DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.reader.crumbs.showNote(note) } }
        if files.conflicts.isEmpty { showTool(.changes) }
    }

    // MARK: Launch actions

    /// `mergestart:<branch>` runs `git merge --no-edit <branch>` in the active repo (with `INITD_FIXTURE=merge` and a
    /// fresh `INITD_WS`, the fixture's fix/cart-tax stops on three conflicts in src/cart.ts). `mergeconflicts` shows
    /// the Commit tool window with its Merge conflicts; `resolve:<path>` opens a file's merge view.
    /// `mergeaccept:<n>|left|right|both` takes a side (or both) into the n-th conflict; `mergeapplyall` presses Apply
    /// non-conflicting; `mergeclaude` asks Claude (`-mergeClaudeFixture <file.json>` answers instead); `mergeacceptclaude`
    /// accepts Claude's answers; `mergenext` presses F7; `mergescroll:<yours|result|theirs>|<y>` scrolls one column (the
    /// others follow); `mergedone[:leave]` presses Mark resolved (changes not applied
    /// are applied, or left out); `mergereport:<file>[|<seconds>]` writes what the merge view shows.
    func mergeLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "mergestart":
            guard let repo = store.activeWorkingCopy, !argument.isEmpty else { break }
            Task { @MainActor in
                let result = await Shell.run("git", ["merge", "--no-edit", argument], in: repo.url)
                if !result.ok, result.output.contains("CONFLICT") == false { NSLog("initd: mergestart: %@", result.error) }
                self.refreshChanges()
            }
        case "mergeconflicts":
            refreshChanges()
            showTool(.changes)
        case "resolve":
            whenConflicted(argument) { [weak self] in self?.openMerge(argument) }
        case "mergeaccept":
            let parts = argument.split(separator: "|").map(String.init)
            guard let number = parts.first.flatMap(Int.init) else { break }
            let choice: MergeChoice = switch parts.count > 1 ? parts[1] : "left" {
            case "right", "theirs": .theirs
            case "both": .both
            default: .yours
            }
            whenMergeLoaded { $0.accept(choice, conflict: number - 1) }
        case "mergeapplyall": whenMergeLoaded { $0.applyPressed() }
        case "mergeclaude": whenMergeLoaded { $0.askPressed() }
        case "mergeacceptclaude": // once Claude's answers are in
            whenMergeLoaded(until: { ($0.session?.proposedCount ?? 0) > 0 }) { $0.session?.acceptProposal(nil) }
        case "mergenext": // F7, through Go ▸ Next Change as its key would
            whenMergeLoaded { [weak self] _ in self?.nextChange(nil) }
        case "mergescroll": // "mergescroll:<yours|result|theirs>|<y>": one column scrolled, as a trackpad would
            let parts = argument.split(separator: "|").map(String.init)
            guard parts.count == 2, let y = Double(parts[1]) else { break }
            whenMergeLoaded { $0.scroll(parts[0], to: CGFloat(y)) }
        case "mergedone": // once nothing is left undecided (Claude's answers may still be coming)
            whenMergeLoaded(until: { $0.session?.canMarkResolved == true }) { $0.finish(pending: argument == "leave" ? .leave : .apply) }
        case "mergereport":
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            guard let file = parts.first else { break }
            DispatchQueue.main.asyncAfter(deadline: .now() + (parts.count > 1 ? Double(parts[1]) ?? 0 : 0)) { [weak self] in
                guard let self else { return }
                var report = self.mergeInFront?.report ?? "no merge view in front\n"
                report += "\n--- commit tool window\n"
                report += "operation: \(self.files.operation?.rawValue ?? "none")\n"
                report += "conflicts: \(self.files.conflicts.map { "\($0.path) (\($0.summary))" }.joined(separator: ", "))\n"
                report += "note: \(self.files.conflictNote?.text ?? MergeConflicts.progress(self.files.operation, conflictsLeft: self.files.conflicts.count))\n"
                try? report.write(toFile: file, atomically: true, encoding: .utf8)
            }
        default: return false
        }
        return true
    }

    /// Runs `step` once the Commit tool window knows the file is conflicted (the merge may have just started), or
    /// after ten seconds.
    private func whenConflicted(_ path: String, waited: TimeInterval = 0, _ step: @escaping () -> Void) {
        guard files.conflicts.contains(where: { $0.path == path }) || waited >= 10 else {
            if waited.truncatingRemainder(dividingBy: 1) == 0 { refreshChanges() }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in self?.whenConflicted(path, waited: waited + 0.25, step) }
            return
        }
        step()
    }

    /// Runs `step` on the merge view in front once its versions are read (and `until` holds), or gives up after ten
    /// seconds.
    private func whenMergeLoaded(waited: TimeInterval = 0, until: @escaping (MergeView) -> Bool = { _ in true }, _ step: @escaping (MergeView) -> Void) {
        if let view = mergeInFront, view.session != nil, until(view) { return step(view) }
        guard waited < 10 else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in self?.whenMergeLoaded(waited: waited + 0.25, until: until, step) }
    }
}
