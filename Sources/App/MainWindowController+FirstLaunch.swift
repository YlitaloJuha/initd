import AppKit

/// First launch and the empty states: the requirement checks, the Team row's visibility, Go ▸ Home and Go ▸ Team.
///
/// Launch options for screenshots (none of them touch saved settings):
///   -noWorkspace YES                 first launch: ignore the stored workspace folder
///   -noHome YES                      behave as if there were no home repo
///   -ghStatus missing|signedOut      fake the GitHub CLI's answer
///   -claudeStatus missing|signedOut  fake Claude Code's answer (or -claudeExecutable /no/such/path)
///   -open recheck                    run the requirement checks again
extension MainWindowController {
    func wireFirstLaunch() {
        RequirementsModel.shared.checkOnce()
        // Whether anyone else has a branch on a remote decides if the Team row shows. Local refs only: no fetch.
        store.$repos
            .receive(on: RunLoop.main)
            .sink { [weak self] repos in self?.probeColleagues(repos) }
            .store(in: &bag)
    }

    private func probeColleagues(_ repos: [Repo]) {
        guard !repos.isEmpty else { return }
        let store = self.store
        Task { @MainActor in
            let found = await withTaskGroup(of: Bool.self) { group in
                for repo in repos { group.addTask { await !BranchController.load(repo).1.isEmpty } }
                return await group.contains(true)
            }
            if store.repos == repos { store.hasColleagues = found }
        }
    }

    /// Go ▸ Home (⌘9): the home repo, or setting one up.
    @objc func showHomeScreen(_ sender: Any?) {
        store.mode = .repos
        store.selectedID = WorkspaceStore.homeScreenID
    }

    /// Go ▸ Team (⌘3): reachable even while the sidebar hides the row.
    @objc func showTeam(_ sender: Any?) {
        store.mode = .repos
        store.selectedID = WorkspaceStore.teamID
    }

    func firstLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "recheck": RequirementsModel.shared.check()
        default: return false
        }
        return true
    }
}
