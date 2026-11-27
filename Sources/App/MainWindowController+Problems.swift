import AppKit

/// Repo checks in the Problems tool window: what fails in the repo in front, its fix prompt, and launch actions.
///
///   -open problems              the Problems tool window, the repo in front checked (or `problems:<repo name>`)
///   -open healthfix:<id>        put that check's fix prompt in the composer without sending it
///   -open hide:<id> / unhide    mark a check "Not useful" for the repo in front / show its hidden checks again
///   -plcSafetyFolders Safety    which folders of a TwinCAT repo hold safety code (normally Settings ▸ Checks)
extension MainWindowController {
    /// The window controller that shows this workspace. SwiftUI views use it to reach these actions, since a
    /// nil-targeted action does not arrive while the app is in the background.
    static func owning(workspace: WorkspaceStore) -> MainWindowController? {
        NSApp.windows.lazy.compactMap { $0.windowController as? MainWindowController }.first { $0.store === workspace }
    }

    /// Go ▸ Problems: the Problems tool window, with the repo in front checked again.
    @objc func showProblems(_ sender: Any?) {
        guard let repo = store.activeRepo else { return }
        showProblems(of: repo)
    }

    func showProblems(of repo: Repo) {
        HealthStore.shared.check(repo)
        if store.selectedID != repo.id { store.selectedID = repo.id }
        showTool(.problems)
    }

    /// "Ask Claude to fix": the check's fix prompt, sent to the repo's own conversation. Never while Claude is busy
    /// there; the prompt always asks for a proposal first.
    func askHealthFix(_ result: HealthResult, in repo: Repo) {
        guard let prompt = HealthChecks.prompt(for: result), !isClaudeWorking(in: repo) else { return }
        if store.selectedID != repo.id { store.selectedID = repo.id }
        ask(prompt)
    }

    func problemsLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "problems":
            let named = store.repos.first { $0.name == argument }
            guard let repo = named ?? store.activeRepo else { return true }
            showProblems(of: repo)
        case "hide", "unhide":
            // What "Not useful" and "Show again" do, for pictures of those states. Persisted like the buttons.
            guard let repo = store.activeRepo else { return true }
            if name == "hide" { HealthStore.shared.hide(argument, in: repo.id) } else { HealthStore.shared.showAll(in: repo.id) }
        case "healthfix":
            guard let repo = store.activeRepo else { return true }
            let url = repo.url
            let options = HealthSettings.options
            Task.detached(priority: .userInitiated) {
                let report = HealthChecks.run(GitRepoFiles(root: url), options: options)
                await MainActor.run {
                    guard let result = report.result(argument), let prompt = HealthChecks.prompt(for: result) else { return }
                    if self.store.selectedID != repo.id { self.store.selectedID = repo.id }
                    self.files.openPath = nil
                    self.showSelection()
                    self.chat.previewComposer(prompt)
                }
            }
        default:
            return false
        }
        return true
    }
}
