import AppKit
import SwiftUI

/// The file tree and running scripts.
extension MainWindowController {
    func filesLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "params":
            guard !argument.isEmpty, let repo = store.activeRepo else { break }
            let node = FileNode(url: repo.url.appendingPathComponent(argument), isDirectory: false)
            guard let runnable = node.runnable, let anchor = window?.contentView else { break }
            let popover = NSPopover()
            popover.contentViewController = NSHostingController(rootView: ParameterForm(node: node, runnable: runnable, repo: repo) { _ in })
            popover.show(relativeTo: NSRect(x: 230, y: anchor.bounds.height - 140, width: 1, height: 1), of: anchor, preferredEdge: .maxX)
        case "run": // "run:<path> <arguments…>"
            guard !argument.isEmpty, let repo = store.activeRepo else { break }
            let words = argument.split(separator: " ").map(String.init)
            let file = repo.url.appendingPathComponent(words[0])
            guard let runnable = Runnable(file: file) else { break }
            runs.run(title: file.lastPathComponent, command: runnable.baseCommand(repo: repo.url) + words.dropFirst(), in: runnable.directory)
        default: return false
        }
        return true
    }
}
