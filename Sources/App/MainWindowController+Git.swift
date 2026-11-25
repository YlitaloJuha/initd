import AppKit

/// Commit, push, pull request and branches.
extension MainWindowController {
    @objc func commitChanges(_ sender: Any?) { ask(GitPolicy.commit) }
    @objc func pushBranch(_ sender: Any?) { ask(GitPolicy.push, remote: true) }
    @objc func openPullRequest(_ sender: Any?) { ask(GitPolicy.pullRequest, remote: true) }

    func gitLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "commit": commitChanges(nil)
        case "push": pushBranch(nil)
        case "switch": branches.pick(named: argument)
        case "branches": branches.popUp(in: window)
        default: return false
        }
        return true
    }
}
