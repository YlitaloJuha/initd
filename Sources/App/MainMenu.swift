import AppKit

/// The menu bar. Every action in the app is listed here once, with its shortcut;
/// actions travel the responder chain, so the same selectors serve toolbar and palette later.
enum MainMenu {
    static func build() -> NSMenu {
        let main = NSMenu()

        main.addItem(submenu("initd") { m in
            m.addItem(withTitle: "About initd", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)), keyEquivalent: "")
            m.addItem(.separator())
            m.addItem(withTitle: "Settings…", action: #selector(AppDelegate.showSettings(_:)), keyEquivalent: ",")
            m.addItem(.separator())
            m.addItem(withTitle: "Hide initd", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
            let others = m.addItem(withTitle: "Hide Others", action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h")
            others.keyEquivalentModifierMask = [.command, .option]
            m.addItem(withTitle: "Show All", action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: "")
            m.addItem(.separator())
            m.addItem(withTitle: "Quit initd", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        })

        main.addItem(submenu("File") { m in
            let open = m.addItem(withTitle: "Open Workspace…", action: #selector(AppDelegate.openWorkspace(_:)), keyEquivalent: "o")
            open.keyEquivalentModifierMask = [.command]
            m.addItem(withTitle: "Use Selected Repo as Home", action: #selector(MainWindowController.toggleHome(_:)), keyEquivalent: "")
            m.addItem(.separator())
            m.addItem(withTitle: "Close Window", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        })

        main.addItem(submenu("Edit") { m in
            m.addItem(withTitle: "Undo", action: Selector(("undo:")), keyEquivalent: "z")
            let redo = m.addItem(withTitle: "Redo", action: Selector(("redo:")), keyEquivalent: "z")
            redo.keyEquivalentModifierMask = [.command, .shift]
            m.addItem(.separator())
            m.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
            m.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
            m.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
            m.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
            m.addItem(.separator())
            let find = m.addItem(withTitle: "Find…", action: #selector(NSTextView.performFindPanelAction(_:)), keyEquivalent: "f")
            find.tag = Int(NSTextFinder.Action.showFindInterface.rawValue)
        })

        main.addItem(submenu("View") { m in
            let sidebar = m.addItem(withTitle: "Toggle Sidebar", action: #selector(MainWindowController.toggleSidebarPane(_:)), keyEquivalent: "s")
            sidebar.keyEquivalentModifierMask = [.command, .control]
            let browser = m.addItem(withTitle: "Toggle Browser", action: #selector(MainWindowController.toggleBrowser(_:)), keyEquivalent: "b")
            browser.keyEquivalentModifierMask = [.command, .shift]
            m.addItem(withTitle: "Show or Hide Skipped Folders", action: #selector(MainWindowController.toggleIgnoredFiles(_:)), keyEquivalent: "")
            m.addItem(withTitle: "Reload Browser", action: #selector(MainWindowController.reloadBrowser(_:)), keyEquivalent: "r")
            m.addItem(.separator())
            let full = m.addItem(withTitle: "Enter Full Screen", action: #selector(NSWindow.toggleFullScreen(_:)), keyEquivalent: "f")
            full.keyEquivalentModifierMask = [.command, .control]
        })

        main.addItem(submenu("Go") { m in
            m.addItem(withTitle: "Search or Ask…", action: #selector(MainWindowController.showPalette(_:)), keyEquivalent: "k")
            m.addItem(.separator())
            m.addItem(withTitle: "Catch-up", action: #selector(MainWindowController.showCatchUp(_:)), keyEquivalent: "0")
            m.addItem(withTitle: "Repos", action: #selector(MainWindowController.showRepos(_:)), keyEquivalent: "1")
            m.addItem(withTitle: "Files", action: #selector(MainWindowController.showFiles(_:)), keyEquivalent: "2")
            let prs = m.addItem(withTitle: "Pull Requests", action: #selector(MainWindowController.showPullRequests(_:)), keyEquivalent: "p")
            prs.keyEquivalentModifierMask = [.command, .shift]
        })

        main.addItem(submenu("Session") { m in
            m.addItem(withTitle: "Message Claude", action: #selector(MainWindowController.focusComposer(_:)), keyEquivalent: "l")
            m.addItem(withTitle: "New Session", action: #selector(MainWindowController.newSession(_:)), keyEquivalent: "n")
            let pin = m.addItem(withTitle: "Pin Selection", action: #selector(MainWindowController.pinSelection(_:)), keyEquivalent: "p")
            pin.keyEquivalentModifierMask = [.command, .control]
            m.addItem(.separator())
            let commit = m.addItem(withTitle: "Commit", action: #selector(MainWindowController.commitChanges(_:)), keyEquivalent: "c")
            commit.keyEquivalentModifierMask = [.command, .option]
            let push = m.addItem(withTitle: "Push", action: #selector(MainWindowController.pushBranch(_:)), keyEquivalent: "p")
            push.keyEquivalentModifierMask = [.command, .option]
            m.addItem(withTitle: "Open Pull Request", action: #selector(MainWindowController.openPullRequest(_:)), keyEquivalent: "")
            m.addItem(.separator())
            m.addItem(withTitle: "Stop Claude", action: #selector(MainWindowController.stopSession(_:)), keyEquivalent: ".")
            let runs = m.addItem(withTitle: "Stop Running Scripts", action: #selector(MainWindowController.stopRuns(_:)), keyEquivalent: ".")
            runs.keyEquivalentModifierMask = [.command, .shift]
        })

        let windowMenu = NSMenu(title: "Window")
        windowMenu.addItem(withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        windowMenu.addItem(withTitle: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: "")
        let windowItem = NSMenuItem()
        windowItem.submenu = windowMenu
        main.addItem(windowItem)
        NSApp.windowsMenu = windowMenu

        let helpMenu = NSMenu(title: "Help")
        let helpItem = NSMenuItem()
        helpItem.submenu = helpMenu
        main.addItem(helpItem)
        NSApp.helpMenu = helpMenu // gives the built-in search over every menu item

        return main
    }

    private static func submenu(_ title: String, _ fill: (NSMenu) -> Void) -> NSMenuItem {
        let menu = NSMenu(title: title)
        fill(menu)
        let item = NSMenuItem()
        item.submenu = menu
        return item
    }
}
