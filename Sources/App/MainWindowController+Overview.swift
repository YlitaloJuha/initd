import AppKit

/// The screens above a single repo: catch-up, pull requests, team, home.
extension MainWindowController {
    func overviewLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "prs": showPullRequests(nil)
        case "screen": store.selectedID = argument == "team" ? WorkspaceStore.teamID : WorkspaceStore.homeScreenID
        default: return false
        }
        return true
    }
}
