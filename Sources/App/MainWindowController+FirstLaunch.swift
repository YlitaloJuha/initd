import AppKit

/// First launch and the empty states: the requirement checks and Go ▸ Home.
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
    }

    /// Go ▸ Home (⌘9): the home repo, or setting one up.
    @objc func showHomeScreen(_ sender: Any?) {
        store.mode = .repos
        store.selectedID = WorkspaceStore.homeScreenID
    }

    func firstLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "recheck": RequirementsModel.shared.check()
        default: return false
        }
        return true
    }
}
