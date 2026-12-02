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
        main.addItem(submenu("Refactor", refactor))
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

        MainActor.assumeIsolated { KeymapStore.shared.install(on: main) } // the user's own shortcuts (Settings ▸ Keymap)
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
        // The file selected in the explorer: ⌃⇧R, JetBrains' run-what-is-selected (⇧⌘R is Replace in Files).
        add(m, "Run", #selector(MainWindowController.runSelectedFile(_:)), "r", [.control, .shift])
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
            ("Use Selection for Find", .setSearchString, "", [.command]), // ⌘E is Recent Files, as in JetBrains IDEs
        ]
        for (title, action, key, modifiers) in finds {
            add(m, title, #selector(NSTextView.performFindPanelAction(_:)), key, modifiers).tag = action.rawValue
        }
        m.addItem(.separator())
        // Every file of the repo, in the Find in Files tool window: ⇧⌘F and ⇧⌘R, as in JetBrains IDEs.
        add(m, "Find in Files…", #selector(MainWindowController.findInFiles(_:)), "f", [.command, .shift])
        add(m, "Replace in Files…", #selector(MainWindowController.replaceInFiles(_:)), "r", [.command, .shift])
        // ⌘I, as VS Code's inline chat: ⌘K is the palette here.
        add(m, "Edit with Claude…", #selector(MainWindowController.editWithClaude(_:)), "i")
    }

    /// Shortcuts that mean something else in other text: ⌘⌫ deletes to the line start, ⌥⇧↑ ↓ select to a
    /// paragraph's edge. A disabled menu item still takes its key, so these are on their items only while a file
    /// being edited has the keyboard (`CodeTextView.keyboardChanged`).
    private static var editorKeys: [(item: NSMenuItem, key: String)] = []

    /// The key an editor-only item holds while the editor has the keyboard (for the editor's right-click menu).
    static func editorKey(for item: NSMenuItem) -> String? {
        editorKeys.first { $0.item === item }?.key
    }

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
        // No keys by default: ⌥⌘↑ ↓ are Previous and Next Usage, as in JetBrains (whose caret keys, ⌥⌥↑ ↓, a menu can't
        // hold). Settings ▸ Keymap can give them some.
        add(m, "Add Caret Above", #selector(MainWindowController.addCaretAbove(_:)), "")
        add(m, "Add Caret Below", #selector(MainWindowController.addCaretBelow(_:)), "")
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
        add(m, "Git Blame", #selector(MainWindowController.toggleBlame(_:))) // JetBrains' Annotate with Git Blame
        add(m, "Show File History", #selector(MainWindowController.showFileHistory(_:))) // JetBrains' Git ▸ Show History
        // JetBrains' Recent Changes (⌥⇧C there): no key here, since ⌥⇧C types Ç in the composer.
        add(m, "Recent Changes", #selector(MainWindowController.showRecentChanges(_:)))
        m.addItem(submenu("Folding", folding))
        m.addItem(.separator())
        // Editor groups: ⌘\ as in VS Code; ⌃⌘← and → move the tab in front across (⌃⇧⌘ moves it along its strip).
        add(m, "Split Right", #selector(MainWindowController.splitEditorRight(_:)), "\\")
        add(m, "Move Tab to Right Group", #selector(MainWindowController.moveTabToRightGroup(_:)), "\u{F703}", [.command, .control])
        add(m, "Move Tab to Left Group", #selector(MainWindowController.moveTabToLeftGroup(_:)), "\u{F702}", [.command, .control])
        add(m, "Focus Other Group", #selector(MainWindowController.focusOtherEditorGroup(_:)))
        add(m, "Close Group", #selector(MainWindowController.closeEditorGroup(_:)))
        m.addItem(.separator())
        add(m, "Enter Full Screen", #selector(NSWindow.toggleFullScreen(_:)), "f", [.command, .control])
    }

    /// Code folding in the file in front (MainWindowController+Folding.swift): VS Code's ⌥⌘[ and ⌥⌘], ⌥⇧⌘[ and ⌥⇧⌘]
    /// for all; JetBrains' ⌘- ⌘= ⇧⌘- ⇧⌘= as second keys.
    private static func folding(_ m: NSMenu) {
        add(m, "Fold", #selector(MainWindowController.foldRegion(_:)), "[", [.command, .option])
        hidden(m, #selector(MainWindowController.foldRegion(_:)), "-", [.command])
        add(m, "Unfold", #selector(MainWindowController.unfoldRegion(_:)), "]", [.command, .option])
        hidden(m, #selector(MainWindowController.unfoldRegion(_:)), "=", [.command])
        add(m, "Fold All", #selector(MainWindowController.foldAllRegions(_:)), "{", [.command, .option]) // ⌥⇧⌘[
        hidden(m, #selector(MainWindowController.foldAllRegions(_:)), "_", [.command]) // ⇧⌘-
        add(m, "Unfold All", #selector(MainWindowController.unfoldAllRegions(_:)), "}", [.command, .option]) // ⌥⇧⌘]
        hidden(m, #selector(MainWindowController.unfoldAllRegions(_:)), "+", [.command]) // ⇧⌘=
        m.addItem(.separator())
        for level in 1...5 {
            add(m, "Fold Level \(level)", #selector(MainWindowController.foldToLevel(_:))).tag = level
        }
    }

    private static func go(_ m: NSMenu) {
        add(m, "Search or Ask…", #selector(MainWindowController.showPalette(_:)), "k")
        m.addItem(.separator())
        navigate(m)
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
        // F2 and ⇧F2, as in JetBrains IDEs: the errors and warnings a run printed about the file in front.
        add(m, "Next Problem", #selector(MainWindowController.nextProblem(_:)), String(UnicodeScalar(NSF2FunctionKey)!), [])
        add(m, "Previous Problem", #selector(MainWindowController.previousProblem(_:)), String(UnicodeScalar(NSF2FunctionKey)!), [.shift])
    }

    /// Code navigation, with JetBrains' keys (MainWindowController+Navigation.swift). Back and Forward (⌘[ ⌘]) undo
    /// every jump.
    private static func navigate(_ m: NSMenu) {
        add(m, "Go to Declaration", #selector(MainWindowController.goToDeclaration(_:)), "b") // ⌘B; ⌘-click too
        hidden(m, #selector(MainWindowController.goToDeclaration(_:)), String(UnicodeScalar(NSF12FunctionKey)!), []) // F12, as in VS Code
        add(m, "Find Usages", #selector(MainWindowController.findUsages(_:)), String(UnicodeScalar(NSF7FunctionKey)!), [.option])
        add(m, "Show Usages", #selector(MainWindowController.showUsagesPopup(_:)), String(UnicodeScalar(NSF7FunctionKey)!), [.option, .command])
        add(m, "Next Usage", #selector(MainWindowController.nextUsage(_:)), "\u{F701}", [.option, .command]) // ⌥⌘↓
        add(m, "Previous Usage", #selector(MainWindowController.previousUsage(_:)), "\u{F700}", [.option, .command]) // ⌥⌘↑
        add(m, "Go to Symbol…", #selector(MainWindowController.goToSymbol(_:)), "o", [.option, .command])
        add(m, "Recent Files", #selector(MainWindowController.showRecentFiles(_:)), "e")
        add(m, "Recent Locations", #selector(MainWindowController.showRecentLocations(_:)), "e", [.command, .shift])
    }

    /// JetBrains' Refactor menu, with its keys: Rename (⇧F6) checks its places with Claude and previews them in the
    /// Usages tool window before anything is written (MainWindowController+Rename.swift).
    private static func refactor(_ m: NSMenu) {
        add(m, "Rename…", #selector(MainWindowController.renameSymbol(_:)), String(UnicodeScalar(NSF6FunctionKey)!), [.shift])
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
