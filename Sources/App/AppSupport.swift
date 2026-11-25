import Foundation

/// Where the app keeps its own data (saved conversations, pins, cached summaries).
/// The Debug build has its own bundle id and its own folder, so developing the app never touches
/// the data or the settings of the installed copy.
enum AppSupport {
    static let isDebugBuild = Bundle.main.bundleIdentifier?.hasSuffix(".debug") ?? false

    static let folder: URL = {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let folder = base.appendingPathComponent(isDebugBuild ? "initd-debug" : "initd")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }()
}
