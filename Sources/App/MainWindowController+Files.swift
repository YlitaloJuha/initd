import AppKit
import SwiftUI

/// The file tree and running scripts.
extension MainWindowController {
    var fileTree: FileTreeController { FileTreeController.shared(for: files) }

    /// Go ▸ Files (or its own item): show the Files tab and give the tree keyboard focus.
    @objc func focusFileTree(_ sender: Any?) {
        let tree = fileTree
        let showing = tools.layout.isShown(.files)
        showTool(.files)
        guard !showing || tree.outline.window == nil else { return tree.focus() }
        // The tab's views are built on the next pass; focus once the tree is in the window and listed.
        DispatchQueue.main.async { tree.script { tree.focus() } }
    }

    /// Go ▸ Reveal Open File: the Files tab (and the sidebar, if it was hidden), with the open file's row selected.
    @objc func revealOpenFile(_ sender: Any?) {
        guard let tab = reader.active else { return }
        NotificationCenter.default.post(name: .revealInFiles, object: URL(fileURLWithPath: tab.path))
        // The tree follows the open file by itself only when it changes; reveal it now in case it has not.
        DispatchQueue.main.async {
            guard var path = self.files.openPath else { return }
            if path.hasPrefix("diff:") { path = String(path.dropFirst("diff:".count)) }
            self.fileTree.script { self.fileTree.reveal(path) }
        }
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

    /// The status bar's scripts menu: Stop for each running script with its clock, the last results, and the way to
    /// the Scripts section in the Files tab.
    func scriptsMenu() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        let list = runs.list, now = Date()
        for run in list.running {
            let item = menu.addItem(withTitle: "Stop \(run.label) · \(run.time(at: now))", action: #selector(stopScript(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = run.id
        }
        if list.running.count > 1 {
            menu.addItem(withTitle: "Stop All", action: #selector(stopRuns(_:)), keyEquivalent: "").target = self
        }
        if !list.ended.isEmpty {
            if !list.running.isEmpty { menu.addItem(.separator()) }
            for run in list.ended {
                menu.addItem(withTitle: "\(run.mark) \(run.label) · \(run.state.lowercased()) · \(run.time(at: now))", action: nil, keyEquivalent: "").isEnabled = false
            }
        }
        menu.addItem(.separator())
        menu.addItem(withTitle: "Show Scripts", action: #selector(showFiles(_:)), keyEquivalent: "").target = self
        if !list.ended.isEmpty {
            menu.addItem(withTitle: "Clear Finished", action: #selector(clearFinishedScripts(_:)), keyEquivalent: "").target = self
        }
        return menu
    }

    @objc func stopScript(_ sender: NSMenuItem) {
        if let id = sender.representedObject as? UUID { runs.stop(id) }
    }

    @objc func clearFinishedScripts(_ sender: Any?) {
        runs.clearEnded()
    }

    // MARK: Menu enabling

    /// The explorer's part of `validateMenuItem`; nil for items that are not the explorer's. Commands on the tree's
    /// selection work only while the Files tab is showing, so a key never acts on a row the user cannot see.
    func validateFilesMenuItem(_ item: NSMenuItem) -> Bool? {
        let treeShowing = tools.layout.isShown(.files) && main.overlay == nil
        switch item.action {
        case #selector(focusFileTree(_:)):
            return true
        case #selector(revealOpenFile(_:)):
            return main.overlay == nil && store.selected != nil && reader.active != nil
        case #selector(collapseAllFolders(_:)):
            return treeShowing
        case #selector(runSelectedFile(_:)):
            return treeShowing && fileTree.selectionState.runs
        case #selector(runSelectedFileWithParameters(_:)):
            return treeShowing && fileTree.selectionState.takesParameters
        case #selector(quickLookSelectedFile(_:)):
            return treeShowing && fileTree.selectedItem?.kind == .file
        case #selector(showProblems(_:)):
            return store.activeRepo != nil
        default:
            return nil
        }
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
        let treeActions: Set = ["params", "expand", "reveal", "select", "treefocus", "treekey", "treetype", "collapseall", "hover", "guides", "sticky", "quicklook", "treemenu", "treedrag"]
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
        case "runstop": // "runstop:<label>" ("serve.sh #2"): stops that run, as its Stop button does; no label stops all
            if argument.isEmpty { runs.stopAll() } else if let run = runs.list.running.first(where: { $0.label == argument }) { runs.stop(run.id) }
        case "runsmenu":
            // The status bar's scripts menu, written into the conversation a moment later (menus cannot be pictured).
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in
                guard let self else { return }
                let titles = self.scriptsMenu().items.map { $0.isSeparatorItem ? "—" : $0.title + ($0.isEnabled ? "" : " (disabled)") }
                self.chat.appendNote("Scripts menu: " + titles.joined(separator: " · "))
            }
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
        case "sticky":
            // "sticky:<folder>|<rows>": open the folder (and its parents) and scroll that many rows past its own row
            // (1.5 if not given), so the folders holding the top rows are pinned.
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            guard let folder = parts.first, !folder.isEmpty else { break }
            let rows = parts.count > 1 ? Double(parts[1]) ?? 1.5 : 1.5
            tree.script { tree.expand(folder, measured: false) }
            tree.script {
                guard let model = tree.model, let item = model.item(at: model.repo.url.appendingPathComponent(folder).path) else { return }
                let row = tree.outline.row(forItem: item)
                if row >= 0 { tree.scroll(toRow: Double(row) + rows) }
            }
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
        case "menubar":
            // "menubar:File": the menu bar cannot be pictured, so its items are written into the conversation a moment
            // later (once the launch's other steps have run): title, shortcut, and whether it is enabled and ticked now.
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
                guard let self, let menu = NSApp.mainMenu?.items.first(where: { $0.submenu?.title == argument })?.submenu else { return }
                let lines = menu.items.filter { !$0.isHidden }.map { item -> String in
                    if item.isSeparatorItem { return "—" }
                    let keys = Self.keys(of: item).joined()
                    let enabled = item.action.map { _ in self.validateMenuItem(item) } ?? true
                    return item.title + (keys.isEmpty ? "" : " " + keys) + (enabled ? "" : " (disabled)") + (item.state == .on ? " ✓" : "")
                }
                self.chat.appendNote("\(argument) menu: " + lines.joined(separator: " · "))
            }
        default: return false
        }
        return true
    }
}
