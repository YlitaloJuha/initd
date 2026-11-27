import AppKit

/// Commit, push, pull request and branches.
extension MainWindowController {
    @objc func commitChanges(_ sender: Any?) { ask(GitPolicy.commit) }
    @objc func openPullRequest(_ sender: Any?) { ask(GitPolicy.pullRequest, remote: true) }

    /// Session ▸ Push and the sidebar's Push button. Pushing is fully decided by the repo's state, so git runs here,
    /// in code: no Claude turn, no permission prompt. The outcome is a note in the repo's conversation.
    @objc func pushBranch(_ sender: Any?) {
        guard let repo = store.activeRepo else { return }
        // Bring the repo's conversation forward, as the other git actions do, so the note is seen where it lands.
        files.openPath = nil
        if store.selectedID != repo.id { store.selectedID = repo.id }
        DispatchQueue.main.async {
            self.showSelection()
            // The session's own branch when it has one: its worktree is where that branch is checked out.
            guard let target = self.chat.current?.target, let place = self.store.activeWorkingCopy else { return }
            guard !self.isClaudeWorking(in: place) else {
                self.note("Not pushed: Claude is working here. Push when it has finished.", in: target)
                return
            }
            guard PushState.shared.begin(place.id) else { return } // already pushing
            Task { @MainActor in
                let outcome = await GitPush.run(in: place.url)
                PushState.shared.end(place.id)
                self.note(outcome.text, in: target)
                self.refreshChanges()
            }
        }
    }

    /// True while a session working in this folder (a repo's own, or a session's worktree) has a turn running, or is
    /// waiting for an answer.
    func isClaudeWorking(in repo: Repo) -> Bool {
        chat.conversations.values.contains { $0.target.workingCopy.path == repo.url.path && $0.isRunning }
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
        default: return false
        }
        return true
    }
}

extension MainWindowController: NSMenuItemValidation {
    /// Session ▸ Push waits while Claude works in the repo (it may be half-way through a commit) and while a push runs.
    /// Every other item stays enabled, as it was before this check existed.
    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if let decided = validateReaderMenuItem(item) { return decided }
        if let decided = validateFilesMenuItem(item) { return decided }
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
        guard item.action == #selector(pushBranch(_:)) else { return true }
        guard let repo = store.activeWorkingCopy else { return false }
        return !isClaudeWorking(in: repo) && !PushState.shared.pushing.contains(repo.id)
    }
}
