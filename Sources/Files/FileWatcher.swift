import Foundation

/// Watches the files open in the reader and says when one changes on disk. One kernel event source per file,
/// at most `limit`. Editors and Claude often save by writing a new file and renaming it over the old one, which
/// ends the watch on the old file, so after a rename or delete the path is opened again.
final class FileWatcher {
    /// Called on the main queue with the path that changed (or went away).
    var onChange: ((String) -> Void)?

    static let limit = 20
    /// Saves arrive as several events; they are reported once, this long after the last.
    private static let settle: TimeInterval = 0.15

    private var sources: [String: DispatchSourceFileSystemObject] = [:]
    private var pending: [String: DispatchWorkItem] = [:]

    deinit {
        sources.values.forEach { $0.cancel() }
    }

    /// Watches exactly these paths (the first `limit` of them).
    func watch(_ paths: [String]) {
        let wanted = Set(paths.prefix(Self.limit))
        for (path, source) in sources where !wanted.contains(path) {
            source.cancel()
            sources[path] = nil
        }
        for path in wanted where sources[path] == nil { start(path) }
    }

    private func start(_ path: String) {
        let descriptor = open(path, O_EVTONLY)
        guard descriptor >= 0 else { return }
        let source = DispatchSource.makeFileSystemObjectSource(fileDescriptor: descriptor, eventMask: [.write, .extend, .delete, .rename], queue: .main)
        source.setEventHandler { [weak self, weak source] in
            guard let self, let source else { return }
            if !source.data.isDisjoint(with: [.delete, .rename]) {
                // The file this descriptor points at is gone or moved: watch whatever is at the path now.
                source.cancel()
                self.sources[path] = nil
            }
            self.report(path)
        }
        source.setCancelHandler { close(descriptor) }
        sources[path] = source
        source.resume()
    }

    private func report(_ path: String) {
        pending[path]?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.pending[path] = nil
            if self.sources[path] == nil { self.start(path) } // a new file was saved in its place
            self.onChange?(path)
        }
        pending[path] = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.settle, execute: work)
    }
}
