import AppKit
import SwiftUI

/// The file tree and running scripts.
extension MainWindowController {
    var fileTree: FileTreeController { FileTreeController.shared(for: files) }

    /// Go ▸ Files (or its own item): show the Files tab and give the tree keyboard focus.
    @objc func focusFileTree(_ sender: Any?) {
        let tree = fileTree
        guard store.mode != .files || tree.outline.window == nil else { return tree.focus() }
        store.mode = .files
        // The tab's views are built on the next pass; focus once the tree is in the window and listed.
        DispatchQueue.main.async { tree.script { tree.focus() } }
    }

    /// Go ▸ Reveal Open File: show the open file's row in the tree.
    @objc func revealOpenFile(_ sender: Any?) {
        guard var path = files.openPath else { return }
        if path.hasPrefix("diff:") { path = String(path.dropFirst("diff:".count)) }
        store.mode = .files
        DispatchQueue.main.async { self.fileTree.reveal(path) }
    }

    /// View ▸ Collapse All Folders.
    @objc func collapseAllFolders(_ sender: Any?) {
        fileTree.collapseAll()
    }

    /// File ▸ Run: runs the file selected in the tree with its last values.
    @objc func runSelectedFile(_ sender: Any?) {
        guard let item = fileTree.selectedItem else { return }
        fileTree.runFile(item)
    }

    /// File ▸ Run with Parameters…: the selected file's parameter form.
    @objc func runSelectedFileWithParameters(_ sender: Any?) {
        guard let item = fileTree.selectedItem else { return }
        fileTree.showParameters(item)
    }

    /// File ▸ Quick Look: the file selected in the tree.
    @objc func quickLookSelectedFile(_ sender: Any?) {
        guard fileTree.selectedItem?.kind == .file else { return }
        fileTree.toggleQuickLook()
    }

    /// "Ask Claude About This File" in the tree's menu: the repo's conversation, with the composer started.
    func askAbout(_ relativePath: String) {
        if store.selected == nil, let repo = store.activeRepo { store.selectedID = repo.id }
        showSelection()
        chat.previewComposer("About \(relativePath): ")
        chat.focusComposer()
    }

    /// Launch actions for the tree. Keys cannot be pressed in a screenshot run, so `treekey:` sends the same values
    /// the key handler does (`TreeKey` names: up, down, left, right, home, end, pageup, pagedown, space, open,
    /// collapseall), and `treetype:` types a name's first letters. Tree steps run in order, each after the folders the
    /// one before asked for are listed. They show the Files tab first.
    func filesLaunchAction(_ name: String, _ argument: String) -> Bool {
        let tree = fileTree
        let treeActions: Set = ["params", "expand", "reveal", "select", "treefocus", "treekey", "treetype", "collapseall", "hover", "guides", "quicklook", "treemenu", "treedrag"]
        if treeActions.contains(name) { store.mode = .files }
        switch name {
        case "params": // "params:<path>": the parameter form beside the file's row
            guard !argument.isEmpty else { break }
            tree.script { tree.reveal(argument) { tree.showParameters($0) } }
        case "run": // "run:<path> <arguments…>"
            guard !argument.isEmpty, let repo = store.activeRepo else { break }
            let words = argument.split(separator: " ").map(String.init)
            let file = repo.url.appendingPathComponent(words[0])
            guard let runnable = Runnable(file: file) else { break }
            runs.run(title: file.lastPathComponent, command: runnable.baseCommand(repo: repo.url) + words.dropFirst(), in: runnable.directory)
        case "expand": // "expand:<folder>": open it (and its parents), and log how long it took
            tree.script { tree.expand(argument, measured: true) }
        case "reveal", "select": // "reveal:<path>": select a row without opening it
            tree.script { tree.reveal(argument) }
        case "treefocus": tree.script { [weak self] in self?.focusFileTree(nil) }
        case "treekey":
            guard let key = TreeKey(rawValue: argument.lowercased()) else { break }
            tree.script { tree.perform(key) }
        case "treetype": tree.script { tree.typeAhead(argument) }
        case "collapseall": tree.script { tree.collapseAll() }
        case "hover": // "hover:<path>": that row as if the pointer were on it, with the indent guides showing
            tree.script {
                tree.guidesAlways = true
                tree.reveal(argument) { item in
                    tree.outline.deselectAll(nil)
                    tree.setHovered(item)
                }
            }
        case "guides": tree.script { tree.guidesAlways = argument != "off" }
        case "quicklook": // "quicklook:<path>"
            tree.script { tree.reveal(argument) { _ in tree.toggleQuickLook() } }
        case "treemenu":
            // "treemenu:<path>": the row's menu, written into the conversation (menus cannot be pictured).
            // "treemenu:<path>|<item title>": chooses that item, through the same action the menu sends.
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            guard let path = parts.first else { break }
            tree.script {
                tree.reveal(path) { [weak self] item in
                    guard let menu = tree.menu(forRow: tree.outline.row(forItem: item)) else { return }
                    if parts.count > 1 {
                        guard let entry = menu.items.first(where: { $0.title == parts[1] }), let action = entry.action else { return }
                        NSApp.sendAction(action, to: entry.target, from: entry)
                    } else {
                        let titles = menu.items.map { $0.isSeparatorItem ? "—" : $0.title }
                        self?.chat.appendNote("Menu for \(path): " + titles.joined(separator: " · "))
                    }
                }
            }
        case "treedrag": // "treedrag:<path>": what dragging that row out would carry, written into the conversation
            tree.script {
                tree.reveal(argument) { [weak self] item in
                    guard let writer = tree.outlineView(tree.outline, pasteboardWriterForItem: item) as? NSPasteboardItem else { return }
                    let lines = writer.types.map { "\($0.rawValue) = \(writer.string(forType: $0) ?? "")" }
                    self?.chat.appendNote("Dragging \(argument) carries " + lines.joined(separator: "; "))
                }
            }
        case "treetimes": // the tree's measurements so far, written into the conversation
            tree.script { [weak self] in
                self?.chat.appendNote("Tree timings: " + (tree.timings.isEmpty ? "none yet" : tree.timings.joined(separator: "; ")))
            }
        default: return false
        }
        return true
    }
}
