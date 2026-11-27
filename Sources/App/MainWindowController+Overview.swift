import AppKit

/// What spans every repo: pull requests, and what needs you.
extension MainWindowController {
    func overviewLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        // The Pull Requests tool window. Its data options are read by `PullRequestStore`: `-prFixture YES` reads the
        // files scripts/fixture.sh writes and never calls gh; `-prFixture loading|empty|signedOut|missing|error` shows
        // that state. Its other actions are in MainWindowController+PullRequests.swift.
        case "prs": showPullRequests(nil)
        // Needs-you states, the Dock count and Next That Needs You: see MainWindowController+NeedsYou.swift.
        case "needs", "tabneeds", "needsreport", "next": return needsYouLaunchAction(name, argument)
        default: return false
        }
        return true
    }
}
