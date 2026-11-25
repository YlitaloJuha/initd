import AppKit

/// ⌘K: the one place to search and to ask.
extension MainWindowController {
    func paletteItems() -> [PaletteItem] {
        var items: [PaletteItem] = []
        do {
            for item in branches.toolbarItem.menu.items where item.action != nil {
                guard let branch = item.representedObject as? Branch else { continue }
                items.append(PaletteItem(kind: "branch", title: branch.shortName, subtitle: item.subtitle ?? "") {
                    _ = item.target?.perform(item.action, with: item)
                })
            }
        }
        for repo in store.repos {
            items.append(PaletteItem(kind: "repo", title: repo.name, subtitle: repo.branch ?? "") { [weak self] in self?.store.selectedID = repo.id })
        }
        items.append(PaletteItem(kind: "go", title: "Catch-up", subtitle: "what changed while you were away") { [weak self] in
            self?.showCatchUp(nil)
        })
        items.append(PaletteItem(kind: "go", title: "Pull requests", subtitle: "across your repos") { [weak self] in
            self?.showPullRequests(nil)
        })
        // Every menu command, so the palette and the menu bar can never drift apart.
        for top in NSApp.mainMenu?.items.dropFirst() ?? [] {
            for item in top.submenu?.items ?? [] where item.action != nil && !item.title.isEmpty && item.action != #selector(showPalette(_:)) {
                items.append(PaletteItem(kind: "action", title: item.title, subtitle: top.submenu?.title ?? "") {
                    NSApp.sendAction(item.action!, to: item.target, from: item)
                })
            }
        }
        return items
    }

    @objc func showPalette(_ sender: Any?) {
        palette.toggle(over: window)
    }

    func paletteLaunchAction(_ name: String, _ argument: String) -> Bool {
        guard name == "palette" else { return false }
        palette.toggle(over: window, query: argument)
        return true
    }
}
