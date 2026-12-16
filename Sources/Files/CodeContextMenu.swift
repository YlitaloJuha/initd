import AppKit

/// The editor's right-click menu, in JetBrains' order: Claude first (Edit with Claude, Ask Claude about the lines),
/// then going to the code (declaration, usages, rename), the clipboard, the line commands, and the file's git views.
/// Ask Claude attaches context explicitly. The other actions inherit the main menu's shortcuts.
enum CodeContextMenu {
    /// The commands, by group; a group's missing commands (a menu bar without them) are left out.
    static let groups: [[Selector]] = [
        [#selector(MainWindowController.editWithClaude(_:)), #selector(MainWindowController.askAboutReader(_:))],
        [#selector(MainWindowController.goToDeclaration(_:)), #selector(MainWindowController.findUsages(_:)),
         #selector(MainWindowController.renameSymbol(_:))],
        [#selector(NSText.cut(_:)), #selector(NSText.copy(_:)), #selector(NSText.paste(_:))],
        [#selector(MainWindowController.toggleLineComment(_:)), #selector(MainWindowController.duplicateLineOrSelection(_:)),
         #selector(MainWindowController.selectAllOccurrences(_:))],
        [#selector(MainWindowController.toggleBlame(_:)), #selector(MainWindowController.showFileHistory(_:)),
         #selector(MainWindowController.splitEditorRight(_:))],
    ]

    static func menu() -> NSMenu {
        let menu = NSMenu(title: "Editor")
        for group in groups {
            let items = group.compactMap(item)
            guard !items.isEmpty else { continue }
            if !menu.items.isEmpty { menu.addItem(.separator()) }
            items.forEach(menu.addItem)
        }
        return menu
    }

    /// A copy of the main menu's item for `action`: its title, keys and tag, sent up the responder chain.
    private static func item(_ action: Selector) -> NSMenuItem? {
        if action == #selector(MainWindowController.askAboutReader(_:)) {
            return NSMenuItem(title: "Ask in Chat About Selection or File", action: action, keyEquivalent: "")
        }
        guard let source = find(action, in: NSApp.mainMenu) else { return nil }
        let item = NSMenuItem(title: source.title, action: action, keyEquivalent: source.keyEquivalent)
        item.keyEquivalentModifierMask = source.keyEquivalentModifierMask
        item.tag = source.tag
        // Line commands only hold their keys while the editor has the keyboard (`MainMenu.editorKeys`); a menu
        // that shows here is opened from the editor, so it shows them.
        if item.keyEquivalent.isEmpty, let key = MainMenu.editorKey(for: source) { item.keyEquivalent = key }
        return item
    }

    private static func find(_ action: Selector, in menu: NSMenu?) -> NSMenuItem? {
        for item in menu?.items ?? [] {
            if item.action == action, !item.isHidden { return item }
            if let found = find(action, in: item.submenu) { return found }
        }
        return nil
    }
}

extension CodeTextView {
    /// The right-click menu. A click outside the selection moves the caret there first, as in JetBrains IDEs, so the
    /// commands act on the name that was clicked.
    func contextMenu(for event: NSEvent) -> NSMenu {
        let point = convert(event.locationInWindow, from: nil)
        let index = characterIndexForInsertion(at: point)
        let inside = selectedRanges.map(\.rangeValue).contains { $0.length > 0 && NSLocationInRange(index, $0) }
        if !inside, index != NSNotFound, index <= (string as NSString).length {
            setSelectedRange(NSRange(location: index, length: 0))
        }
        return CodeContextMenu.menu()
    }
}
