import AppKit

/// Reading files and diffs.
extension MainWindowController {
    func readerLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "file":
            guard !argument.isEmpty, let repo = store.activeRepo else { break }
            NotificationCenter.default.post(name: .openFile, object: repo.url.appendingPathComponent(argument))
        case "diff":
            guard !argument.isEmpty else { break }
            NotificationCenter.default.post(name: .openDiff, object: argument)
        default: return false
        }
        return true
    }
}
