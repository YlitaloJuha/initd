import AppKit

/// The menu bar. Every action in the app is listed here once, with its shortcut; actions travel the responder
/// chain, so the same selectors serve the toolbar, the status bar and the ⌘K palette (which lists every titled item).
///
/// Each menu is filled by its own function below. To add an item, add one line to that menu's function with
/// `add(…)`; a second shortcut for the same command is a `hidden(…)` line (it works but is not shown, and stays
/// out of the palette). Enabling and check marks are decided in `validateMenuItem` (MainWindowController+Git.swift).
enum MainMenu {
    static func build() -> NSMenu {
        let main = NSMenu()
        main.addItem(submenu("initd", app))
        main.addItem(submenu("File", file))
        main.addItem(submenu("Edit", edit))
        main.addItem(submenu("View", view))
        main.addItem(submenu("Go", go))
        main.addItem(submenu("Session", session))

        let windowMenu = NSMenu(title: "Window")
        add(windowMenu, "Minimize", #selector(NSWindow.performMiniaturize(_:)), "m")
        add(windowMenu, "Zoom", #selector(NSWindow.performZoom(_:)))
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

    // MARK: Menus

    private static func app(_ m: NSMenu) {
        add(m, "About initd", #selector(AppDelegate.showAbout(_:)))
        m.addItem(.separator())
        add(m, "Settings…", #selector(AppDelegate.showSettings(_:)), ",")
        m.addItem(.separator())
        add(m, "Hide initd", #selector(NSApplication.hide(_:)), "h")
        add(m, "Hide Others", #selector(NSApplication.hideOtherApplications(_:)), "h", [.command, .option])
        add(m, "Show All", #selector(NSApplication.unhideAllApplications(_:)))
        m.addItem(.separator())
        add(m, "Quit initd", #selector(NSApplication.terminate(_:)), "q")
    }

    private static func file(_ m: NSMenu) {
        add(m, "Open Workspace…", #selector(AppDelegate.openWorkspace(_:)), "o")
        m.addItem(.separator())
        // The file selected in the explorer.
        add(m, "Run", #selector(MainWindowController.runSelectedFile(_:)), "r", [.command, .shift])
        add(m, "Run with Parameters…", #selector(MainWindowController.runSelectedFileWithParameters(_:)), "r", [.command, .shift, .option])
        // The toolbar's run widget: the chosen run configuration (⌃R, as in JetBrains IDEs).
        add(m, "Run Configuration", #selector(MainWindowController.runConfiguration(_:)), "r", [.control])
        add(m, "Quick Look", #selector(MainWindowController.quickLookSelectedFile(_:)), "y")
        m.addItem(.separator())
        add(m, "Reopen Closed Tab", #selector(MainWindowController.reopenClosedReaderTab(_:)), "t", [.command, .shift])
        add(m, "Keep Tab Open", #selector(MainWindowController.keepReaderTabOpen(_:)))
        m.addItem(.separator())
        add(m, "Save", #selector(MainWindowController.saveReaderTab(_:)), "s")
        m.addItem(.separator())
        add(m, "Close Tab", #selector(MainWindowController.closeReaderTab(_:)), "w")
        add(m, "Close Other Tabs", #selector(MainWindowController.closeOtherReaderTabs(_:)), "w", [.command, .option])
        add(m, "Close Window", #selector(NSWindow.performClose(_:)), "w", [.command, .shift])
    }

    private static func edit(_ m: NSMenu) {
        add(m, "Undo", Selector(("undo:")), "z")
        add(m, "Redo", Selector(("redo:")), "z", [.command, .shift])
        m.addItem(.separator())
        add(m, "Cut", #selector(NSText.cut(_:)), "x")
        add(m, "Copy", #selector(NSText.copy(_:)), "c")
        add(m, "Paste", #selector(NSText.paste(_:)), "v")
        add(m, "Select All", #selector(NSText.selectAll(_:)), "a")
        codeEditing(m)
        m.addItem(.separator())
        // The find bar of whatever has focus: the conversation, a file in the reader. Each item's tag is its action.
        let finds: [(String, NSTextFinder.Action, String, NSEvent.ModifierFlags)] = [
            ("Find…", .showFindInterface, "f", [.command]),
            ("Find and Replace…", .showReplaceInterface, "f", [.command, .option]), // in a file being edited
            ("Find Next", .nextMatch, "g", [.command]),
            ("Find Previous", .previousMatch, "g", [.command, .shift]),
            ("Use Selection for Find", .setSearchString, "e", [.command]),
        ]
        for (title, action, key, modifiers) in finds {
            add(m, title, #selector(NSTextView.performFindPanelAction(_:)), key, modifiers).tag = action.rawValue
        }
    }

    /// Shortcuts that mean something else in other text: ⌘⌫ deletes to the line start, ⌥⇧↑ ↓ select to a
    /// paragraph's edge. A disabled menu item still takes its key, so these are on their items only while a file
    /// being edited has the keyboard (`CodeTextView.keyboardChanged`).
    private static var editorKeys: [(item: NSMenuItem, key: String)] = []

    /// Editing the file in front, with JetBrains' shortcuts: ⌘/, ⌘D, ⌘⌫, ⌥⇧↑ ↓, ⌃G, ⌃⌘G; VS Code's ⌥⌘↑ ↓ adds a caret.
    private static func codeEditing(_ m: NSMenu) {
        m.addItem(.separator())
        add(m, "Toggle Line Comment", #selector(MainWindowController.toggleLineComment(_:)), "/")
        add(m, "Duplicate Line or Selection", #selector(MainWindowController.duplicateLineOrSelection(_:)), "d")
        let editorOnly = [
            add(m, "Delete Line", #selector(MainWindowController.deleteLines(_:)), "\u{7F}"), // ⌫, what the Delete key types
            add(m, "Move Line Up", #selector(MainWindowController.moveLinesUp(_:)), "\u{F700}", [.option, .shift]),
            add(m, "Move Line Down", #selector(MainWindowController.moveLinesDown(_:)), "\u{F701}", [.option, .shift]),
        ]
        editorKeys = editorOnly.map { ($0, $0.keyEquivalent) }
        editorOnly.forEach { $0.keyEquivalent = "" }
        NotificationCenter.default.addObserver(forName: CodeTextView.keyboardChanged, object: nil, queue: .main) { note in
            let on = (note.object as? CodeTextView)?.hasKeyboard == true
            for (item, key) in editorKeys { item.keyEquivalent = on ? key : "" }
        }
        m.addItem(.separator())
        add(m, "Add Next Occurrence", #selector(MainWindowController.addNextOccurrence(_:)), "g", [.control])
        add(m, "Select All Occurrences", #selector(MainWindowController.selectAllOccurrences(_:)), "g", [.control, .command])
        add(m, "Add Caret Above", #selector(MainWindowController.addCaretAbove(_:)), "\u{F700}", [.option, .command])
        add(m, "Add Caret Below", #selector(MainWindowController.addCaretBelow(_:)), "\u{F701}", [.option, .command])
    }

    private static func view(_ m: NSMenu) {
        add(m, "Toggle Sidebar", #selector(MainWindowController.toggleSidebarPane(_:)), "s", [.command, .control])
        add(m, "Toggle Browser", #selector(MainWindowController.toggleBrowser(_:)), "b", [.command, .shift])
        // ⌘ and a number shows a tool window, or hides its side when it already shows, as in JetBrains IDEs.
        m.addItem(submenu("Tool Windows") { tools in
            for tool in ToolWindow.allCases {
                add(tools, tool.title, MainWindowController.toggleAction(for: tool), tool.shortcut)
            }
        })
        add(m, "Reader Only", #selector(MainWindowController.toggleReaderOnly(_:)), "r", [.command, .option])
        add(m, "Show Status Bar", #selector(MainWindowController.toggleStatusBar(_:)))
        add(m, "Show or Hide Skipped Folders", #selector(MainWindowController.toggleIgnoredFiles(_:)))
        add(m, "Collapse All Folders", #selector(MainWindowController.collapseAllFolders(_:)))
        add(m, "Reload Browser", #selector(MainWindowController.reloadBrowser(_:)), "r")
        m.addItem(.separator())
        add(m, "Word Wrap", #selector(MainWindowController.toggleWordWrap(_:)), "z", [.option]) // ⌥Z, as in VS Code
        add(m, "Markdown Source", #selector(MainWindowController.toggleMarkdownSource(_:)))
        m.addItem(.separator())
        add(m, "Enter Full Screen", #selector(NSWindow.toggleFullScreen(_:)), "f", [.command, .control])
    }

    private static func go(_ m: NSMenu) {
        add(m, "Search or Ask…", #selector(MainWindowController.showPalette(_:)), "k")
        m.addItem(.separator())
        add(m, "Back", #selector(MainWindowController.goBackInReader(_:)), "[")
        hidden(m, #selector(MainWindowController.goBackInReader(_:)), "-", [.control]) // ⌃-, as in VS Code
        add(m, "Forward", #selector(MainWindowController.goForwardInReader(_:)), "]")
        hidden(m, #selector(MainWindowController.goForwardInReader(_:)), "_", [.control]) // ⌃⇧-
        add(m, "Next Tab", #selector(MainWindowController.showNextReaderTab(_:)), "}") // ⇧⌘]
        hidden(m, #selector(MainWindowController.showNextReaderTab(_:)), "\t", [.control]) // ⌃⇥
        add(m, "Previous Tab", #selector(MainWindowController.showPreviousReaderTab(_:)), "{") // ⇧⌘[
        hidden(m, #selector(MainWindowController.showPreviousReaderTab(_:)), "\u{19}", [.control, .shift]) // ⌃⇧⇥
        // ⌃⇧⌘← and →: no text view or system shortcut uses them. Dragging a tab does the same.
        add(m, "Move Tab Left", #selector(MainWindowController.moveReaderTabLeft(_:)), "\u{F702}", [.command, .shift, .control])
        add(m, "Move Tab Right", #selector(MainWindowController.moveReaderTabRight(_:)), "\u{F703}", [.command, .shift, .control])
        add(m, "Reveal Open File", #selector(MainWindowController.revealOpenFile(_:)))
        m.addItem(.separator())
        add(m, "Next That Needs You", #selector(MainWindowController.showNextNeedingYou(_:)), "j") // ⌘J
        m.addItem(.separator())
        add(m, "Files", #selector(MainWindowController.focusFileTree(_:))) // ⌘2 is Pins now (View ▸ Tool Windows)
        add(m, "Pull Requests", #selector(MainWindowController.showPullRequests(_:)), "p", [.command, .shift])
        add(m, "Problems", #selector(MainWindowController.showProblems(_:)), "h", [.command, .shift])
    }

    private static func session(_ m: NSMenu) {
        add(m, "Message Claude", #selector(MainWindowController.focusComposer(_:)), "l")
        add(m, "New Session…", #selector(MainWindowController.newSession(_:)), "n") // the one in front stays in the list
        add(m, "Split Off Session…", #selector(MainWindowController.splitOffSession(_:)))
        add(m, "Finish Session…", #selector(MainWindowController.finishSessionInFront(_:)))
        add(m, "Archive Session", #selector(MainWindowController.archiveSession(_:)))
        m.addItem(withTitle: "Earlier Sessions", action: nil, keyEquivalent: "").submenu = EarlierConversationsMenu()
        add(m, "Pin Selection", #selector(MainWindowController.pinSelection(_:)), "p", [.command, .control])
        m.addItem(.separator())
        add(m, "Choose Model…", #selector(MainWindowController.chooseModelFromMenu(_:)))
        add(m, "Choose Effort…", #selector(MainWindowController.chooseEffortFromMenu(_:)))
        add(m, "Plan First", #selector(MainWindowController.togglePlanFirst(_:)))
        m.addItem(.separator())
        add(m, "Commit", #selector(MainWindowController.commitChanges(_:)), "c", [.command, .option])
        add(m, "Push", #selector(MainWindowController.pushBranch(_:)), "p", [.command, .option])
        add(m, "Open Pull Request", #selector(MainWindowController.openPullRequest(_:)))
        m.addItem(.separator())
        add(m, "Review Last Turn", #selector(MainWindowController.reviewLastTurn(_:)))
        add(m, "Undo Last Turn", #selector(MainWindowController.undoLastTurn(_:)), "z", [.command, .option])
        m.addItem(.separator())
        // F7 and ⇧F7, as in JetBrains IDEs: a diff's next and previous change.
        add(m, "Next Change", #selector(MainWindowController.nextChange(_:)), String(UnicodeScalar(NSF7FunctionKey)!), [])
        add(m, "Previous Change", #selector(MainWindowController.previousChange(_:)), String(UnicodeScalar(NSF7FunctionKey)!), [.shift])
        m.addItem(.separator())
        add(m, "Show Decisions", #selector(MainWindowController.showDecisions(_:)))
        m.addItem(.separator())
        add(m, "Stop Claude", #selector(MainWindowController.stopSession(_:)), ".")
        add(m, "Stop Running Scripts", #selector(MainWindowController.stopRuns(_:)), ".", [.command, .shift])
    }

    // MARK: Helpers

    /// Adds an item. With no key there is no shortcut; the modifiers default to ⌘.
    @discardableResult
    private static func add(_ menu: NSMenu, _ title: String, _ action: Selector, _ key: String = "", _ modifiers: NSEvent.ModifierFlags = [.command]) -> NSMenuItem {
        let item = menu.addItem(withTitle: title, action: action, keyEquivalent: key)
        if !key.isEmpty { item.keyEquivalentModifierMask = modifiers }
        return item
    }

    /// A second shortcut for a command: an untitled item that is never shown but still answers its keys.
    private static func hidden(_ menu: NSMenu, _ action: Selector, _ key: String, _ modifiers: NSEvent.ModifierFlags) {
        let item = add(menu, "", action, key, modifiers)
        item.isHidden = true
        item.allowsKeyEquivalentWhenHidden = true
    }

    private static func submenu(_ title: String, _ fill: (NSMenu) -> Void) -> NSMenuItem {
        let menu = NSMenu(title: title)
        fill(menu)
        let item = NSMenuItem()
        item.submenu = menu
        return item
    }
}
