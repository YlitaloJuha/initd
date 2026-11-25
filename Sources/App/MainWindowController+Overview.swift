import AppKit

/// The screens above a single repo: catch-up, pull requests, team, home.
extension MainWindowController {
    func overviewLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        // The desk's own options are read by `PullRequestStore`: `-prFixture YES` shows `<workspaceRoot>/prs.json`
        // (written by scripts/fixture.sh) and never calls gh; `-prFixture loading|empty|signedOut|missing|error`
        // shows that state; `-prState closed` lists recently closed PRs instead.
        case "prs": showPullRequests(nil)
        case "screen": store.selectedID = argument == "team" ? WorkspaceStore.teamID : WorkspaceStore.homeScreenID
        default: return false
        }
        return true
    }
}
