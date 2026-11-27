import AppKit

/// The screens above a single repo: pull requests.
extension MainWindowController {
    func overviewLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        // The desk's own options are read by `PullRequestStore`: `-prFixture YES` shows `<workspaceRoot>/prs.json`
        // (written by scripts/fixture.sh) and never calls gh; `-prFixture loading|empty|signedOut|missing|error`
        // shows that state; `-prState closed` lists recently closed PRs instead.
        case "prs": showPullRequests(nil)
        // Needs-you states, the Dock count and Next That Needs You: see MainWindowController+NeedsYou.swift.
        case "needs", "tabneeds", "needsreport", "next": return needsYouLaunchAction(name, argument)
        default: return false
        }
        return true
    }
}
