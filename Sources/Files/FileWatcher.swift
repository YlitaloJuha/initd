import CoreServices
import Foundation

/// Watches a folder and everything under it with FSEvents, at folder granularity: each event names a folder whose
/// contents changed. Events arrive on the main queue, batched over `latency` seconds.
final class FileWatcher {
    struct Event {
        let path: String
        /// Everything below the path may have changed (events were coalesced or dropped).
        let rescan: Bool
    }

    /// The watched folder as the system reports it: symlinks resolved, so `/var/…` reads `/private/var/…`.
    let realPath: String
    private var stream: FSEventStreamRef?

    /// Holds the handler for the stream's lifetime; the stream retains and releases it, so a late callback never
    /// reaches a freed watcher.
    private final class Box {
        let handler: ([Event]) -> Void
        init(_ handler: @escaping ([Event]) -> Void) { self.handler = handler }
    }

    init?(path: String, latency: TimeInterval, handler: @escaping ([Event]) -> Void) {
        guard let resolved = realpath(path, nil) else { return nil }
        realPath = String(cString: resolved)
        free(resolved)

        let box = Unmanaged.passRetained(Box(handler))
        var context = FSEventStreamContext(
            version: 0, info: box.toOpaque(), retain: nil,
            release: { info in if let info { Unmanaged<Box>.fromOpaque(info).release() } },
            copyDescription: nil
        )
        let callback: FSEventStreamCallback = { _, info, count, paths, flags, _ in
            guard let info else { return }
            let box = Unmanaged<Box>.fromOpaque(info).takeUnretainedValue()
            let list = Unmanaged<CFArray>.fromOpaque(paths).takeUnretainedValue() as? [String] ?? []
            let rescanFlags = FSEventStreamEventFlags(kFSEventStreamEventFlagMustScanSubDirs | kFSEventStreamEventFlagUserDropped | kFSEventStreamEventFlagKernelDropped | kFSEventStreamEventFlagRootChanged)
            let events = (0..<min(count, list.count)).map { Event(path: list[$0], rescan: flags[$0] & rescanFlags != 0) }
            box.handler(events)
        }
        let flags = FSEventStreamCreateFlags(kFSEventStreamCreateFlagUseCFTypes | kFSEventStreamCreateFlagWatchRoot)
        guard let stream = FSEventStreamCreate(nil, callback, &context, [realPath] as CFArray, FSEventStreamEventId(kFSEventStreamEventIdSinceNow), latency, flags) else {
            box.release()
            return nil
        }
        self.stream = stream
        FSEventStreamSetDispatchQueue(stream, .main)
        FSEventStreamStart(stream)
    }

    func stop() {
        guard let stream else { return }
        FSEventStreamStop(stream)
        FSEventStreamInvalidate(stream)
        FSEventStreamRelease(stream)
        self.stream = nil
    }

    deinit { stop() }
}
