import Foundation

/// One segment of the reader's breadcrumb: the repo, a folder or the file. `path` is the absolute path it stands
/// for, so a click can list that folder.
struct Crumb: Equatable {
    let title: String
    let path: String
    let isFile: Bool
}

/// Paths in the reader: which repo holds a file, its path inside the repo, and the breadcrumb.
enum ReaderPaths {
    /// One spelling for a path, so the same file always compares equal: no `//`, `.` or `..`, and no `/private`
    /// before `/var` or `/tmp` (a workspace under `$TMPDIR` arrives as `…/T//initd-fixture/…`).
    static func normal(_ path: String) -> String {
        URL(fileURLWithPath: path).standardizedFileURL.path
    }

    /// A pull request's tab is not a file: its path is `pr:` and the pull request's id ("pr:example/demo#12"), so
    /// its tab's name is "demo#12" and it never matches a path on disk.
    static func pullRequestPath(_ id: String) -> String { pullRequestPrefix + id }

    /// The pull request's id back from its tab's path.
    static func pullRequestID(_ path: String) -> String {
        path.hasPrefix(pullRequestPrefix) ? String(path.dropFirst(pullRequestPrefix.count)) : path
    }

    private static let pullRequestPrefix = "pr:"

    /// The repo that holds a file: the longest root that contains it as whole path components, so
    /// `/ws/demo-2/a.txt` belongs to `/ws/demo-2`, never to `/ws/demo`.
    static func owner(of path: String, among roots: [String]) -> String? {
        roots.filter { contains($0, path) }.max { $0.count < $1.count }
    }

    /// True when `path` is inside `root` (or is the root itself).
    static func contains(_ root: String, _ path: String) -> Bool {
        let base = trimmed(root)
        return path == base || path.hasPrefix(base == "/" ? "/" : base + "/")
    }

    /// The path inside the root, or nil when the file is elsewhere.
    static func relative(_ path: String, to root: String) -> String? {
        let base = trimmed(root)
        guard path != base, contains(base, path) else { return nil }
        return String(path.dropFirst(base == "/" ? 1 : base.count + 1))
    }

    /// The breadcrumb: the repo, each folder, then the file. A file outside every repo is shown in its folder.
    static func crumbs(for path: String, root: String?) -> [Crumb] {
        let file = (path as NSString).lastPathComponent
        guard let root, let inside = relative(path, to: root) else {
            let folder = (path as NSString).deletingLastPathComponent
            return [Crumb(title: (folder as NSString).lastPathComponent, path: folder, isFile: false), Crumb(title: file, path: path, isFile: true)]
        }
        let base = trimmed(root)
        var crumbs = [Crumb(title: (base as NSString).lastPathComponent, path: base, isFile: false)]
        var current = base
        for folder in inside.split(separator: "/").dropLast() {
            current += "/" + folder
            crumbs.append(Crumb(title: String(folder), path: current, isFile: false))
        }
        crumbs.append(Crumb(title: file, path: path, isFile: true))
        return crumbs
    }

    /// `<repo>/<path inside it>` for a tab's tooltip.
    static func display(_ path: String, root: String?) -> String {
        guard let root, let inside = relative(path, to: root) else { return (path as NSString).abbreviatingWithTildeInPath }
        return (trimmed(root) as NSString).lastPathComponent + "/" + inside
    }

    private static func trimmed(_ root: String) -> String {
        root.count > 1 && root.hasSuffix("/") ? String(root.dropLast()) : root
    }
}
