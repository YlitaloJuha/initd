import Foundation

/// The compact status needed by the file tree. NUL-delimited records preserve
/// spaces, newlines and non-ASCII names. A rename has a second, old path.
struct TreeGitStatus: Equatable {
    private(set) var files: [String: String] = [:]
    private(set) var folders = Set<String>()

    init(_ porcelain: String) {
        var entries = porcelain.split(separator: "\0").makeIterator()
        while let record = entries.next() {
            guard record.count > 3 else { continue }
            let index = record[record.startIndex], tree = record[record.index(after: record.startIndex)]
            let path = String(record.dropFirst(3))
            if index == "R" || index == "C" || tree == "R" || tree == "C" { _ = entries.next() }
            let conflict = ConflictedFile.kind(index: index, tree: tree) != nil
            let status = index == "?" ? "U" : String(index != " " ? index : tree)
            files[path] = conflict ? "!" : status
            folders.formUnion(TreeReload.ancestors(of: path))
        }
    }
}

/// One folder's entries as the file tree shows them: skipped folders left out (unless everything is shown), folders
/// first, names in natural order, and at most `FileListing.cap` entries. Built off the main thread.
struct FileListing: Equatable {
    struct Entry: Equatable {
        let name: String
        let isDirectory: Bool
        let isSymlink: Bool
        /// A dependency, build or git folder that is listed only because everything is shown.
        let isSkipped: Bool
    }

    var entries: [Entry]
    /// How many entries there are before the cap.
    var total: Int
    /// The folder could not be read (permissions, or it vanished).
    var unreadable = false

    var isCapped: Bool { total > entries.count }

    /// Folders bigger than this list their first entries only, with a note saying how many there are.
    static let cap = 5_000

    /// Left out unless the user asks to see everything: git's own folder, dependencies, virtual environments and build output.
    static let skipped: Set<String> = [".git", "node_modules", ".venv", "venv", "__pycache__", "build", "dist", "DerivedData", ".DS_Store", ".next", "target"]

    static func isSkipped(_ name: String) -> Bool { skipped.contains(name) }

    /// The tree's order: folders before files, then names as Finder sorts them (case-insensitive, accents in place,
    /// numbers by value, so "file2" comes before "file10"). Distinct names never compare equal, which the diff relies on.
    static func precedes(_ a: String, isDirectory aIsDirectory: Bool, _ b: String, isDirectory bIsDirectory: Bool) -> Bool {
        if aIsDirectory != bIsDirectory { return aIsDirectory }
        switch a.localizedStandardCompare(b) {
        case .orderedAscending: return true
        case .orderedDescending: return false
        case .orderedSame: return a < b
        }
    }

    /// Lists a folder. Reads the disk: call it off the main thread.
    static func list(_ folder: URL, showAll: Bool, cap: Int = FileListing.cap, fileManager: FileManager = .default) -> FileListing {
        let keys: [URLResourceKey] = [.isDirectoryKey, .isSymbolicLinkKey]
        guard let urls = try? fileManager.contentsOfDirectory(at: folder, includingPropertiesForKeys: keys, options: []) else {
            return FileListing(entries: [], total: 0, unreadable: true)
        }
        var entries: [Entry] = []
        entries.reserveCapacity(urls.count)
        for url in urls {
            let name = url.lastPathComponent
            let skipped = isSkipped(name)
            if skipped && !showAll { continue }
            let values = try? url.resourceValues(forKeys: Set(keys))
            let isSymlink = values?.isSymbolicLink ?? false
            var isDirectory = values?.isDirectory ?? false
            if isSymlink {
                // A link to a folder opens like a folder; it is listed but not watched.
                var target: ObjCBool = false
                isDirectory = fileManager.fileExists(atPath: url.path, isDirectory: &target) && target.boolValue
            }
            entries.append(Entry(name: name, isDirectory: isDirectory, isSymlink: isSymlink, isSkipped: skipped))
        }
        entries.sort { precedes($0.name, isDirectory: $0.isDirectory, $1.name, isDirectory: $1.isDirectory) }
        let total = entries.count
        if total > cap { entries.removeSubrange(cap...) }
        return FileListing(entries: entries, total: total)
    }

    /// The muted row under a capped folder.
    static func capNote(shown: Int, total: Int) -> String {
        let format = NumberFormatter()
        format.numberStyle = .decimal
        format.locale = Locale(identifier: "en_GB")
        return "\(format.string(from: NSNumber(value: shown)) ?? "\(shown)") of \(format.string(from: NSNumber(value: total)) ?? "\(total)") shown"
    }

    static let unreadableNote = "Can't read this folder"
}

/// Which rows of a folder to remove and insert when it is listed again. Both lists are in the tree's order, so one
/// pass finds the difference and unchanged rows keep their identity (and with it their expansion and selection).
enum TreeDiff {
    /// `removed` are offsets in `old`; `inserted` are offsets in `new`, as `NSOutlineView` expects them.
    static func changes<Key: Equatable>(from old: [Key], to new: [Key], precedes: (Key, Key) -> Bool) -> (removed: IndexSet, inserted: IndexSet) {
        var removed = IndexSet(), inserted = IndexSet()
        var i = 0, j = 0
        while i < old.count || j < new.count {
            if i < old.count, j < new.count, old[i] == new[j] {
                i += 1
                j += 1
            } else if j >= new.count || (i < old.count && precedes(old[i], new[j])) {
                removed.insert(i)
                i += 1
            } else {
                inserted.insert(j)
                j += 1
            }
        }
        return (removed, inserted)
    }
}

/// Turns file-system events into the folders the tree must list again.
enum TreeReload {
    /// - Parameters:
    ///   - events: event paths, with `rescan` set when the system says everything below the path may have changed.
    ///   - eventRoot: the repo folder as the system reports it (symlinks resolved: `/private/var/…`).
    ///   - root: the repo folder as the tree knows it.
    ///   - loaded: folders the tree has listed (absolute paths, as the tree knows them). Nothing else is ever listed again,
    ///     so changes under skipped folders and `.git` cost nothing unless the user opened them.
    static func folders(for events: [(path: String, rescan: Bool)], eventRoot: String, root: String, loaded: Set<String>) -> Set<String> {
        var result = Set<String>()
        for event in events {
            guard let path = treePath(event.path, eventRoot: eventRoot, root: root) else { continue }
            if event.rescan {
                for folder in loaded where folder == path || folder.hasPrefix(path + "/") { result.insert(folder) }
            } else if loaded.contains(path) {
                result.insert(path)
            }
        }
        return result
    }

    /// True when an event is about the working tree itself, not git's own folder or a skipped folder: worth asking git
    /// for the status again.
    static func touchesWorkTree(_ eventPath: String, eventRoot: String, root: String) -> Bool {
        guard let path = treePath(eventPath, eventRoot: eventRoot, root: root) else { return false }
        let relative = path == root ? "" : String(path.dropFirst(root.count + 1))
        return !relative.split(separator: "/").contains { FileListing.isSkipped(String($0)) }
    }

    /// An event path in the tree's terms: no trailing slash, under `root`; nil when it lies outside the repo.
    static func treePath(_ eventPath: String, eventRoot: String, root: String) -> String? {
        var path = eventPath
        while path.count > 1, path.hasSuffix("/") { path.removeLast() }
        for (from, to) in [(eventRoot, root), (root, root)] {
            if path == from { return to }
            if path.hasPrefix(from + "/") { return to + path.dropFirst(from.count) }
        }
        return nil
    }

    /// The folders that hold a file, nearest last: "src/a/b.ts" -> ["src", "src/a"].
    static func ancestors(of relativePath: String) -> [String] {
        let parts = relativePath.split(separator: "/").map(String.init)
        guard parts.count > 1 else { return [] }
        return (1..<parts.count).map { parts[0..<$0].joined(separator: "/") }
    }
}
