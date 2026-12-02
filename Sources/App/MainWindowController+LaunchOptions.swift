import AppKit

/// Launch options for scripts and screenshots (see `scripts/shot.sh`). They are how a state that is hard to reach
/// by hand gets shown without touching the keyboard or the mouse.
///
///   -sidebar files            start on the Files tab
///   -windowSize 1100x720      size of the window's content, in points
///   -open "<action>;<action>" one or more actions, run two seconds after launch, each `name` or `name:argument`
///
/// Each area of the app handles its own actions in its own `MainWindowController+<Area>.swift` file, so work on
/// different areas never edits the same lines. To add an action, add a `case` to your area's function.
extension MainWindowController {
    func applyLaunchOptions() {
        let arguments = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)
        if arguments["sidebar"] as? String == "files" { store.mode = .files }
        if let size = arguments["windowSize"] as? String {
            let parts = size.lowercased().split(separator: "x").compactMap { Double($0) }
            if parts.count == 2 { window?.setContentSize(NSSize(width: parts[0], height: parts[1])) }
        }
        guard let open = arguments["open"] as? String else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
            for action in open.split(separator: ";") {
                let parts = action.split(separator: ":", maxSplits: 1).map(String.init)
                guard let name = parts.first else { continue }
                self?.runLaunchAction(name, parts.count > 1 ? parts[1] : "")
            }
        }
    }

    /// The first area that knows the action takes it.
    private func runLaunchAction(_ name: String, _ argument: String) {
        // "settings", or "settings:<pane>" (look, agents, workspace, checks, keymap) to open on that pane.
        if name == "settings" {
            if !argument.isEmpty { UserDefaults.standard.set(argument, forKey: Settings.pane) }
            NSApp.sendAction(#selector(AppDelegate.showSettings(_:)), to: nil, from: nil)
            return
        }
        // Find in Files, Git Blame and Settings ▸ Keymap, each in its own file.
        if findInFilesLaunchAction(name, argument) || blameLaunchAction(name, argument) || keymapLaunchAction(name, argument) { return }
        let areas = [chatLaunchAction, filesLaunchAction, readerLaunchAction, gitLaunchAction, overviewLaunchAction, paletteLaunchAction, problemsLaunchAction, glimLaunchAction, firstLaunchAction, toolWindowLaunchAction,
                     pullRequestsLaunchAction, sessionTreeLaunchAction, detailsLaunchAction, composerLaunchAction]
            + [runProblemsLaunchAction, editorGroupsLaunchAction, inlineEditLaunchAction, navigationLaunchAction, codeEditingLaunchAction, historyLaunchAction]
            + [foldingLaunchAction, mergeLaunchAction, renameLaunchAction]
        for area in areas where area(name, argument) { return }
        NSLog("initd: unknown launch action %@", name)
    }
}
