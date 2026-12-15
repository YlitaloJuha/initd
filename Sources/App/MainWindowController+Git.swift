import AppKit

/// Commit, push, pull request and branches.
extension MainWindowController {
    @objc func commitChanges(_ sender: Any?) { ask(GitPolicy.commit) }
    @objc func openPullRequest(_ sender: Any?) { ask(GitPolicy.pullRequest, remote: true) }

    /// Session ▸ Push and the sidebar's Push button. Pushing is fully decided by the repo's state, so git runs here,
    /// in code: no Claude turn, no permission prompt. The outcome is a note in the repo's conversation.
    @objc func pushBranch(_ sender: Any?) {
        guard let place = store.activeWorkingCopy, let target = chat.current?.target else { return }
        main.reveal(.conversation)
        DispatchQueue.main.async {
            guard self.store.activeWorkingCopy?.id == place.id else { return }
            guard !self.isClaudeWorking(in: place) else {
                self.note("Not pushed: Claude is working here. Push when it has finished.", in: target)
                return
            }
            guard PushState.shared.begin(place.id) else { return } // already pushing
            Task { @MainActor in
                let outcome = await GitPush.run(in: place.url)
                PushState.shared.end(place.id)
                if !outcome.ok { IntentFeedback.failed(.push) }
                self.note(outcome.text, in: target)
                self.refreshChanges()
            }
        }
    }

    /// True while a session working in this folder (a repo's own, or a session's worktree) has a turn running, or is
    /// waiting for an answer.
    func isClaudeWorking(in repo: Repo) -> Bool {
        chat.conversations.values.contains { $0.isRunning && ReaderPaths.contains($0.target.workingCopy.path, repo.id) }
    }

    /// A note in the repo's own conversation, even if another one has come to the front in the meantime.
    private func note(_ text: String, in target: ChatTarget) {
        if chat.current?.target.id == target.id {
            chat.appendNote(text)
        } else if let conversation = chat.conversations[target.id] {
            chat.appendNote(text, to: conversation)
        }
    }

    /// The window controller that shows this files model. The sidebar's Push button uses it to reach `pushBranch`
    /// and to know whether Claude is working, since a nil-targeted action does not arrive while the app is in the
    /// background.
    static func owning(_ files: FilesModel) -> MainWindowController? {
        NSApp.windows.lazy.compactMap { $0.windowController as? MainWindowController }.first { $0.files === files }
    }

    func gitLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "commit": commitChanges(nil)
        case "push": pushBranch(nil)
        case "pushmenu": // the menu bar cannot be pictured: say whether Session ▸ Push would be enabled now
            let item = NSMenuItem(title: "Push", action: #selector(pushBranch(_:)), keyEquivalent: "")
            chat.appendNote("Session ▸ Push is " + (validateMenuItem(item) ? "enabled" : "disabled") + ".")
        // The Commit tool window without a mouse: "commitmessage:<text>" writes the message, "committick:<path>"
        // flips a file's tick, "commitnow" presses Commit once the changes are read (a second on).
        case "commitmessage": files.message = argument.replacingOccurrences(of: "\\n", with: "\n")
        case "committick":
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [files] in
                if files.ticked.contains(argument) { files.ticked.remove(argument) } else { files.ticked.insert(argument) }
            }
        case "commitnow":
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
                guard let self else { return }
                Task { await self.files.commit(andPush: false) {} }
            }
        case "switch": branches.pick(named: argument)
        case "branches": branches.popUp(in: window)
        // The Branches tool window without a mouse (`tool:branches` shows it). Each waits for the git of the one
        // before it. "branchfilter:<text>" types into its search field; "branchaction:<branch>|<action>" does what
        // the branch's menu does (`BranchesModel.launch`: checkout, new=<name>, commits, compare, rename=<name>,
        // delete, delete=go, delete=force, push, update; and for diffs commit=<hash or n>, commitfile=<hash or n>:<path>,
        // comparefile=<path>); "branchnew" or "branchnew:<name>" is the toolbar's New
        // branch…; "branchfetch" its Fetch; "branchreport:<file>" writes the groups and the last note as text.
        case "branchfilter":
            let model = BranchesModel.of(store)
            model.enqueue { model.filter = argument }
        case "branchaction":
            let bits = argument.split(separator: "|", maxSplits: 1).map(String.init)
            guard bits.count == 2 else { return false }
            let model = BranchesModel.of(store)
            model.enqueue { await model.launch(bits[1], on: bits[0]) }
        case "branchnew":
            let model = BranchesModel.of(store)
            model.enqueue {
                if !model.loaded { await model.reload() }
                if argument.isEmpty { model.askNewBranch(from: nil) } else { await model.create(argument, from: model.currentName, checkout: true) }
            }
        case "branchfetch":
            let model = BranchesModel.of(store)
            model.enqueue { await model.fetch() }
        case "branchreport":
            let model = BranchesModel.of(store)
            model.enqueue {
                if !model.loaded { await model.reload() }
                try? model.report().write(toFile: argument, atomically: true, encoding: .utf8)
            }
        case "branchsession": previewBranchSession(argument)
        case "branchwait": // "branchwait:<seconds>": the next branch action waits, for another area's action to finish
            let model = BranchesModel.of(store)
            let seconds = Double(argument) ?? 1
            model.enqueue { try? await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000)) }
        case "branchworking": // as if a turn ran in the repo, until the next conversation event: what waits says why
            let model = BranchesModel.of(store)
            model.enqueue {
                if let repo = self.store.activeRepo { self.activity.repos[repo.id] = false }
            }
        default: return false
        }
        return true
    }

    /// The Branches tool window changed the repo's branches: the branch menu, Commit and the status bar read them
    /// again, and after a switch the toolbar's branch too (the repos are scanned again, as the branch menu does).
    func branchesChanged(switched: Bool) {
        if switched { store.refresh() }
        branches.reload()
        refreshChanges()
    }

    /// `-open "branchsession:<branch>|<title>"`: a worktree on a new branch with a session in it, as starting a
    /// session on that branch makes, without bringing it to the front and without a turn. Only with
    /// `-freshConversation YES`, so the made-up session is never saved.
    private func previewBranchSession(_ argument: String) {
        let bits = argument.split(separator: "|", maxSplits: 1).map(String.init)
        guard chat.sessions.isFresh, let repo = store.activeRepo, let branch = bits.first, !branch.isEmpty else {
            NSLog("initd: branchsession needs -freshConversation YES and a branch name")
            return
        }
        let model = BranchesModel.of(store)
        model.enqueue {
            let path = SessionWorktree.path(repo: repo.id, branch: branch)
            // Out of the repo's own status, as for a real session's worktree.
            let exclude = repo.url.appendingPathComponent(".git/info/exclude")
            if let updated = SessionWorktree.excluding((try? String(contentsOf: exclude, encoding: .utf8)) ?? "") {
                try? FileManager.default.createDirectory(at: exclude.deletingLastPathComponent(), withIntermediateDirectories: true)
                try? updated.write(to: exclude, atomically: true, encoding: .utf8)
            }
            let result = await Shell.run("git", SessionWorktree.addArguments(branch: branch, path: path, base: repo.branch ?? "HEAD"), in: repo.url)
            guard result.ok else {
                NSLog("initd: branchsession: %@", result.error)
                return
            }
            var record = SessionRecord(repo: repo.id, workingCopy: path, branch: branch, base: repo.branch)
            record.noteSent(bits.count > 1 ? bits[1] : branch)
            self.chat.sessions.update(record)
            await model.reload()
        }
    }
}

extension MainWindowController: NSMenuItemValidation {
    /// Session ▸ Push waits while Claude works in the repo (it may be half-way through a commit) and while a push runs.
    /// Every other item stays enabled, as it was before this check existed.
    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if let decided = validateReaderMenuItem(item) { return decided }
        if let decided = validateCodeEditingMenuItem(item) { return decided }
        if let decided = validateFilesMenuItem(item) { return decided }
        if let decided = validateToolWindowMenuItem(item) { return decided }
        if let decided = validateEditorToolsMenuItem(item) { return decided } // Find in Files, Git Blame
        if let decided = validateRunProblemsMenuItem(item) { return decided }
        if let decided = validateEditorGroupsMenuItem(item) { return decided }
        if let decided = validateInlineEditMenuItem(item) { return decided }
        if let decided = validateHistoryMenuItem(item) { return decided }
        if let decided = validateNavigationMenuItem(item) { return decided }
        if let decided = validateRenameMenuItem(item) { return decided }
        if let decided = validateFoldingMenuItem(item) { return decided }
        // Go ▸ Next That Needs You: only when some other conversation waits, failed or has an unread result.
        if item.action == #selector(showNextNeedingYou(_:)) { return nextNeedingYou != nil }
        if item.action == #selector(togglePlanFirst(_:)) {
            item.state = chat.composer.planFirst ? .on : .off
            return chat.composer.planFirstAvailable && !chat.composer.isHidden
        }
        if item.action == #selector(chooseModelFromMenu(_:)) || item.action == #selector(chooseEffortFromMenu(_:)) {
            return !chat.composer.isHidden && chat.composer.window != nil
        }
        // Undo Last Turn: only the latest turn, not while one runs, and only while its Claude session is open.
        if item.action == #selector(undoLastTurn(_:)) { return main.overlay == nil && chat.canUndoLastTurn }
        if item.action == #selector(archiveSession(_:)) { return main.overlay == nil && chat.current.map { !$0.record.isEmpty } == true }
        if item.action == #selector(splitOffSession(_:)) {
            return main.overlay == nil && chat.current.map { !$0.record.isEmpty && !$0.target.isReadOnly } == true
        }
        if item.action == #selector(finishSessionInFront(_:)) { return main.overlay == nil && chat.current?.record.hasOwnWorkingCopy == true }
        if item.action == #selector(reviewLastTurn(_:)) || item.action == #selector(showDecisions(_:)) { return main.overlay == nil && chat.current != nil }
        if item.action == #selector(commitChanges(_:)) || item.action == #selector(openPullRequest(_:)) {
            guard let repo = store.activeWorkingCopy, let workingCopy = chat.current?.target.workingCopy else { return false }
            return ReaderPaths.contains(workingCopy.path, repo.id)
        }
        guard item.action == #selector(pushBranch(_:)) else { return true }
        guard let repo = store.activeWorkingCopy else { return false }
        return !isClaudeWorking(in: repo) && !PushState.shared.pushing.contains(repo.id)
    }
}
