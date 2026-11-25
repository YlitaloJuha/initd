import AppKit
import SwiftUI

/// The file tree and running scripts.
extension MainWindowController {
    var fileTree: FileTreeController { FileTreeController.shared(for: files) }

    /// Go ▸ Files (or its own item): show the Files tab and give the tree keyboard focus.
    @objc func focusFileTree(_ sender: Any?) {
        store.mode = .files
        // The tab's views are built on the next pass; focus once the tree is in the window.
        DispatchQueue.main.async { self.fileTree.focus() }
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
    /// collapseall), and `treetype:` types a name's first letters.
    func filesLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "params": // "params:<path>": the parameter form beside the file's row
            guard !argument.isEmpty else { break }
            store.mode = .files
            DispatchQueue.main.async { self.fileTree.reveal(argument) { self.fileTree.showParameters($0) } }
        case "run": // "run:<path> <arguments…>"
            guard !argument.isEmpty, let repo = store.activeRepo else { break }
            let words = argument.split(separator: " ").map(String.init)
            let file = repo.url.appendingPathComponent(words[0])
            guard let runnable = Runnable(file: file) else { break }
            runs.run(title: file.lastPathComponent, command: runnable.baseCommand(repo: repo.url) + words.dropFirst(), in: runnable.directory)
        case "expand": // "expand:<folder>": open it (and its parents), and log how long it took
            store.mode = .files
            DispatchQueue.main.async { self.fileTree.expand(argument, measured: true) }
        case "reveal", "select": // "reveal:<path>": select a row without opening it
            store.mode = .files
            DispatchQueue.main.async { self.fileTree.reveal(argument) }
        case "treefocus": focusFileTree(nil)
        case "treekey":
            guard let key = TreeKey(rawValue: argument.lowercased()) else { break }
            fileTree.perform(key)
        case "treetype": fileTree.typeAhead(argument)
        case "collapseall": collapseAllFolders(nil)
        case "hover": // "hover:<path>": that row as if the pointer were on it, with the indent guides showing
            fileTree.guidesAlways = true
            fileTree.reveal(argument) { [weak self] item in
                self?.fileTree.outline.deselectAll(nil)
                self?.fileTree.setHovered(item)
            }
        case "guides": fileTree.guidesAlways = argument != "off"
        case "quicklook": // "quicklook:<path>"
            fileTree.reveal(argument) { [weak self] _ in self?.fileTree.toggleQuickLook() }
        case "treemenu": // "treemenu:<path>": the row's menu, written into the conversation (menus cannot be pictured)
            fileTree.reveal(argument) { [weak self] item in
                guard let self else { return }
                let row = self.fileTree.outline.row(forItem: item)
                let titles = self.fileTree.menu(forRow: row)?.items.map { $0.isSeparatorItem ? "—" : $0.title } ?? []
                self.chat.appendNote("Menu for \(argument): " + titles.joined(separator: " · "))
            }
        case "treetimes": // the tree's measurements so far, written into the conversation
            chat.appendNote("Tree timings: " + (fileTree.timings.isEmpty ? "none yet" : fileTree.timings.joined(separator: "; ")))
        default: return false
        }
        return true
    }
}
