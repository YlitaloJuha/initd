import AppKit
import SwiftUI

/// The screens above a single repo: catch-up, pull requests, home.
extension MainWindowController {
    func overviewLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        // The desk's own options are read by `PullRequestStore`: `-prFixture YES` shows `<workspaceRoot>/prs.json`
        // (written by scripts/fixture.sh) and never calls gh; `-prFixture loading|empty|signedOut|missing|error`
        // shows that state; `-prState closed` lists recently closed PRs instead.
        case "prs": showPullRequests(nil)
        // "screen:home" is Home (what needs you, every repo); "screen:homerepo" the home repo's page.
        case "screen": store.selectedID = argument == "homerepo" ? WorkspaceStore.homeScreenID : WorkspaceStore.catchUpID
        // "remember:<text>" opens the Remember sheet with that text, for the repo shown (`-repo demo`).
        case "remember": showRemember(argument)
        // "retro": Home, with the retro run for the repo shown (`-repo demo`). With `-retroFixture <folder>` it reads
        // that folder's conversations and answer.json, so no model is called (scripts/fixtures/retro).
        case "retro":
            store.selectedID = WorkspaceStore.homeScreenID
            guard let repo = store.activeRepo ?? store.repos.first else { return true }
            RetroModel.shared.repoID = repo.id
            let home = store.home?.url
            Task { await RetroModel.shared.run(repo: repo, home: home) }
        // Needs-you states, the Dock count and Next That Needs You: see MainWindowController+NeedsYou.swift.
        case "needs", "needsreport", "next": return needsYouLaunchAction(name, argument)
        default: return false
        }
        return true
    }

    /// Opens the Remember sheet: the exact lesson line and the file it goes to. Nothing is written until the user
    /// presses Add to lessons. The conversation's Remember command calls this with the selected text.
    func showRemember(_ text: String) {
        let id = NSUserInterfaceItemIdentifier("initd.remember")
        guard let content = window?.contentView, !content.subviews.contains(where: { $0.identifier == id }) else { return }
        let home = store.home?.url
        let repo = store.activeRepo.flatMap { $0.id == store.home?.id ? nil : $0.name }
        let host = NSHostingView(rootView: RememberOverlay(sheet: RememberSheet(home: home, repo: repo, close: {}, text: "")))
        host.rootView = RememberOverlay(sheet: RememberSheet(home: home, repo: repo, close: { [weak host] in host?.removeFromSuperview() },
                                                             text: String(text.prefix(Lessons.maxLength))))
        host.identifier = id
        host.translatesAutoresizingMaskIntoConstraints = false
        content.addSubview(host)
        NSLayoutConstraint.activate([
            host.leadingAnchor.constraint(equalTo: content.leadingAnchor), host.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            host.topAnchor.constraint(equalTo: content.topAnchor), host.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        ])
    }
}
