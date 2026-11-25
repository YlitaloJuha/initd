import AppKit

/// ⌘K: the one place to search and to ask. The palette itself is in Palette.swift; this is what it finds in this window.
extension MainWindowController: PaletteHost {
    var paletteContext: PaletteContext {
        // A diff in the reader still has a file behind it, for `:42` and `@`.
        let open = files.openPath.map { $0.hasPrefix("diff:") ? String($0.dropFirst("diff:".count)) : $0 }
        let showAll = UserDefaults.standard.bool(forKey: "showIgnoredFiles")
        return PaletteContext(repo: store.activeRepo, openFile: open, skipping: showAll ? [] : SkippedFolders.names)
    }

    /// Everything that searches as you type. Add a new kind of result here (see PaletteSources.swift).
    func paletteSources() -> [PaletteSource] {
        [
            FileSource(),
            PullRequestSource(requests: pullRequests.groups.flatMap(\.rows).map(\.request)) { [weak self] _ in self?.showPullRequests(nil) },
        ]
    }

    /// ⌘Return. `-paletteAskPreview YES` puts the text in the composer instead of sending it, for pictures and tests.
    func paletteAsk(_ text: String) {
        guard UserDefaults.standard.bool(forKey: "paletteAskPreview") else {
            ask(text)
            return
        }
        guard let repo = store.activeRepo else { return }
        files.openPath = nil
        if store.selectedID != repo.id { store.selectedID = repo.id }
        DispatchQueue.main.async {
            self.showSelection()
            self.chat.previewComposer(text)
        }
    }

    /// The rows that are always there: screens, repos, the branches of this repo and every menu command.
    func paletteItems() -> [PaletteItem] {
        let menuKeys = commandKeys()
        var items: [PaletteItem] = []

        // Screens. Their menu shortcuts are shown here, and the menu commands that open them are not listed twice.
        func screen(_ id: String, _ title: String, _ symbol: String, _ action: Selector?, run: @escaping () -> Void) {
            items.append(PaletteItem(id: "screen:" + id, section: .screens, title: title, icon: .symbol(symbol),
                                     keys: action.flatMap { menuKeys[$0] } ?? [], run: run))
        }
        if store.home != nil {
            screen("home", "Home", "house", nil) { [weak self] in self?.store.selectedID = WorkspaceStore.homeScreenID }
        }
        screen("catch-up", "Catch-up", "sun.horizon", #selector(showCatchUp(_:))) { [weak self] in self?.showCatchUp(nil) }
        screen("team", "Team", "person.2", nil) { [weak self] in self?.store.selectedID = WorkspaceStore.teamID }
        screen("pull-requests", "Pull requests", "arrow.triangle.pull", #selector(showPullRequests(_:))) { [weak self] in self?.showPullRequests(nil) }
        screen("settings", "Settings", "gearshape", #selector(AppDelegate.showSettings(_:))) {
            NSApp.sendAction(#selector(AppDelegate.showSettings(_:)), to: nil, from: nil)
        }

        for repo in store.repos {
            items.append(PaletteItem(id: "repo:" + repo.id, section: .repos, title: repo.name, subtitle: repo.branch ?? "",
                                     icon: .symbol(repo.id == store.home?.id ? "house" : "square.stack"), monoSubtitle: true) { [weak self] in
                self?.store.selectedID = repo.id
            })
        }

        // Branches of the repo in front, as the branch menu has them (yours, then colleagues' read-only).
        let repoID = store.activeRepo?.id ?? ""
        for item in branches.menu.items where item.action != nil {
            guard let branch = item.representedObject as? Branch else { continue }
            items.append(PaletteItem(id: "branch:\(repoID):\(branch.ref)", section: .branches, title: item.title, subtitle: item.subtitle ?? "",
                                     icon: .symbol(item.image == nil ? "arrow.triangle.branch" : "lock"), style: .mono) {
                _ = item.target?.perform(item.action, with: item)
            })
        }

        items += healthPaletteItems()
        items += commands()
        return items
    }

    /// Every menu command, so the palette and the menu bar never drift apart, with its shortcut as keycaps.
    private func commands() -> [PaletteItem] {
        let skipped: Set<Selector> = [#selector(showPalette(_:)), #selector(showCatchUp(_:)), #selector(showPullRequests(_:)),
                                      #selector(AppDelegate.showSettings(_:)), #selector(NSWindow.makeKeyAndOrderFront(_:))]
        var items: [PaletteItem] = []
        // The app menu (About, Hide, Quit) last: it is the least likely to be wanted.
        let menus = Array((NSApp.mainMenu?.items ?? []).dropFirst()) + Array((NSApp.mainMenu?.items ?? []).prefix(1))
        for top in menus {
            guard let menu = top.submenu else { continue }
            menu.update() // asks each item whether it can run now
            // Alternates (Close All behind Close Window) appear only with ⌥ held; the palette lists what the menu shows.
            for item in menu.items where !item.isSeparatorItem && item.submenu == nil && !item.title.isEmpty && !item.isHidden && !item.isAlternate {
                guard let action = item.action, !skipped.contains(action) else { continue }
                let menuName = menu.title == "initd" || menu.title.isEmpty ? "initd" : menu.title
                // This window's own commands are checked by its own rule, whichever window is key; the rest as the menu has them.
                let enabled = item.target == nil && responds(to: action) ? validateMenuItem(item) : item.isEnabled
                items.append(PaletteItem(id: "command:\(menuName)/\(item.title)", section: .commands, title: item.title, subtitle: menuName,
                                         icon: .symbol("command"), keys: Self.keys(of: item), enabled: enabled) { [weak self] in
                    self?.perform(menuItem: item, action: action)
                })
            }
        }
        return items
    }

    /// The window controller's own commands run on it directly: once the palette closes, the window it sits over may
    /// not be key yet (or, in background runs, ever). Anything else goes up the responder chain as the menu would.
    private func perform(menuItem item: NSMenuItem, action: Selector) {
        if item.target == nil, responds(to: action) {
            _ = perform(action, with: item)
        } else {
            NSApp.sendAction(action, to: item.target, from: item)
        }
    }

    private func commandKeys() -> [Selector: [String]] {
        var keys: [Selector: [String]] = [:]
        for top in NSApp.mainMenu?.items ?? [] {
            for item in top.submenu?.items ?? [] {
                if let action = item.action, keys[action] == nil { keys[action] = Self.keys(of: item) }
            }
        }
        return keys
    }

    static func keys(of item: NSMenuItem) -> [String] {
        let flags = item.keyEquivalentModifierMask
        var modifiers: KeyShortcut.Modifiers = []
        if flags.contains(.control) { modifiers.insert(.control) }
        if flags.contains(.option) { modifiers.insert(.option) }
        if flags.contains(.shift) { modifiers.insert(.shift) }
        if flags.contains(.command) { modifiers.insert(.command) }
        return KeyShortcut.keys(item.keyEquivalent, modifiers)
    }

    @objc func showPalette(_ sender: Any?) {
        palette.toggle(over: window)
    }

    /// `-open "palette:<text>"` opens the palette with text typed (any mode: `palette:>`, `palette:#lineTotal`,
    /// `palette:README.md@`). Then, once its results are in, through the same code as the keys:
    ///   palettedown:<n> / paletteup:<n>   the arrow keys, n times
    ///   palettereturn                     Return: run the selected row
    ///   paletteask                        ⌘Return: send the text to Claude (with -paletteAskPreview YES it only fills the composer)
    ///   paletteclose                      Escape
    func paletteLaunchAction(_ name: String, _ argument: String) -> Bool {
        let times = max(1, Int(argument) ?? 1)
        switch name {
        case "palette":
            // A turn of the run loop first, so a file opened by an earlier launch action counts as the open file; and
            // after the search before it has finished, so "palette:a;palette:b" runs both, in order.
            DispatchQueue.main.async { self.palette.afterResults { self.palette.show(over: self.window, query: argument) } }
        case "palettedown", "paletteup":
            DispatchQueue.main.async {
                self.palette.afterResults { for _ in 0..<times { self.palette.perform(name == "palettedown" ? .down : .up) } }
            }
        case "palettereturn":
            DispatchQueue.main.async { self.palette.afterResults { self.palette.perform(.open) } }
        case "paletteask":
            DispatchQueue.main.async { self.palette.afterResults { self.palette.perform(.ask) } }
        case "paletteclose":
            DispatchQueue.main.async { self.palette.afterResults { self.palette.perform(.close) } }
        default:
            return false
        }
        return true
    }
}
