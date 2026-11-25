import AppKit

/// Repo health and teaching: the health document in the middle pane, its fix prompts, and launch actions.
///
///   -open health              the health of the repo in front (or `health:<repo name>`)
///   -open why:<check id>      also open that check's "Why?" (`-open "health;why:S2"`)
///   -open passing             also list the passing checks of every group
///   -open term:<term>         explain a glossary term in its panel (`term:lockfile`)
///   -open healthfix:<id>      put that check's fix prompt in the composer without sending it
///   -open hide:<id> / unhide  mark a check "Not useful" for the repo in front / show its hidden checks again
///   -open healthask:<id>      press "Ask Claude to fix" (a real turn), then show Health again while it runs
///   -plcSafetyFolders Safety  which folders of a TwinCAT repo hold safety code (normally Settings ▸ Teaching)
extension MainWindowController {
    /// The health pane, for the middle pane's overlays.
    static func makeHealthPane(workspace: WorkspaceStore, activity: ActivityModel) -> NSViewController {
        PaneHost(rootView: HealthView(workspace: workspace, activity: activity))
    }

    /// The window controller that shows this workspace. SwiftUI views use it to reach health actions, since a
    /// nil-targeted action does not arrive while the app is in the background.
    static func owning(workspace: WorkspaceStore) -> MainWindowController? {
        NSApp.windows.lazy.compactMap { $0.windowController as? MainWindowController }.first { $0.store === workspace }
    }

    /// Go ▸ Repo Health and ⌘K: the health of the repo in front.
    @objc func showHealth(_ sender: Any?) {
        guard let repo = store.activeRepo else { return }
        showHealth(of: repo)
    }

    func showHealth(of repo: Repo) {
        let health = HealthStore.shared
        health.shownRepoID = repo.id
        health.check(repo)
        files.openPath = nil
        let reveal = { [weak self] in
            guard let self else { return }
            self.main.show(.health)
            self.window?.title = repo.name
            self.window?.subtitle = "Health"
            self.updateFileStatus() // no file is in front: the status bar's file slots go blank
        }
        if store.selectedID == repo.id {
            reveal()
        } else {
            // Selecting the repo schedules `showSelection` on the main run loop; queue behind it so health stays in front.
            store.selectedID = repo.id
            RunLoop.main.perform(reveal)
        }
    }

    /// Back to the repo's conversation.
    func closeHealth() {
        showSelection()
    }

    /// "Ask Claude to fix": the check's fix prompt, sent to the repo's own conversation. Never while Claude is busy
    /// there; the prompt always asks for a proposal first.
    func askHealthFix(_ result: HealthResult, in repo: Repo) {
        guard let prompt = HealthChecks.prompt(for: result), !isClaudeWorking(in: repo) else { return }
        if store.selectedID != repo.id { store.selectedID = repo.id }
        ask(prompt)
    }

    /// Entries for ⌘K: the health of the repo in front, and every glossary term (choosing one explains it).
    func healthPaletteItems() -> [PaletteItem] {
        var items: [PaletteItem] = []
        if let repo = store.activeRepo {
            items.append(PaletteItem(id: "health:" + repo.id, section: .screens, title: "Health of \(repo.name)", subtitle: "checks that teach", icon: .symbol("stethoscope")) { [weak self] in
                self?.showHealth(of: repo)
            })
        }
        for term in GlossaryStore.shared.terms {
            items.append(PaletteItem(id: "term:" + term.term, section: .commands, title: term.term, subtitle: term.definition, icon: .symbol("character.book.closed")) { [weak self] in
                self?.explain(term)
            })
        }
        return items
    }

    /// Shows a term's explanation near the top of the window, for ⌘K and launch actions.
    func explain(_ term: GlossaryTerm) {
        guard let frame = window?.frame else { return }
        TermPopover.shared.show(term, at: NSPoint(x: frame.midX - Metric.emptyStateWidth / 2, y: frame.maxY - Space.x5 * 3), in: window)
    }

    func healthLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "health":
            let named = store.repos.first { $0.name == argument }
            guard let repo = named ?? store.activeRepo else { return true }
            showHealth(of: repo)
        case "why":
            HealthStore.shared.openWhy.insert(argument)
        case "passing":
            HealthStore.shared.expandedPassing = Set(HealthGroup.allCases.map(\.title))
        case "term":
            if let term = Glossary.term(named: argument, in: GlossaryStore.shared.terms) { explain(term) }
        case "hide", "unhide":
            // What "Not useful" and "Show again" do, for pictures of those states. Persisted like the buttons.
            guard let repo = store.activeRepo else { return true }
            if name == "hide" { HealthStore.shared.hide(argument, in: repo.id) } else { HealthStore.shared.showAll(in: repo.id) }
        case "healthask":
            // Presses "Ask Claude to fix" for one check (a real, paid turn), then comes back to Health while the turn
            // runs, to show the button waiting. Use with -model haiku -ownPermissionPrompts YES.
            guard let repo = store.activeRepo else { return true }
            let url = repo.url
            let options = TeachingSettings.healthOptions
            Task.detached(priority: .userInitiated) {
                let report = HealthChecks.run(GitRepoFiles(root: url), options: options)
                await MainActor.run {
                    guard let result = report.result(argument) else { return }
                    self.askHealthFix(result, in: repo)
                    DispatchQueue.main.asyncAfter(deadline: .now() + 6) { self.showHealth(of: repo) }
                }
            }
        case "healthfix":
            guard let repo = store.activeRepo else { return true }
            let url = repo.url
            let options = TeachingSettings.healthOptions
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
