import AppKit

/// One row of the file tree: a file, a folder, or a muted note under a folder ("5,000 of 12,345 shown").
/// Rows are objects so the outline view can keep its expansion and selection across re-listings.
final class FileItem: NSObject {
    enum Kind { case folder, file, note }

    let url: URL
    let name: String
    let kind: Kind
    let isSymlink: Bool
    /// Listed only because skipped folders are shown.
    let isSkipped: Bool
    weak var parent: FileItem?
    /// Nil until the folder has been listed.
    var children: [FileItem]?
    var isLoading = false

    init(url: URL, name: String, kind: Kind, isSymlink: Bool = false, isSkipped: Bool = false, parent: FileItem?) {
        self.url = url
        self.name = name
        self.kind = kind
        self.isSymlink = isSymlink
        self.isSkipped = isSkipped
        self.parent = parent
    }

    var isFolder: Bool { kind == .folder }
    var isNote: Bool { kind == .note }
    var path: String { url.path }

    /// The key the diff compares: notes after everything, then the tree's order.
    fileprivate struct Key: Equatable {
        let name: String
        let kind: Kind
    }

    fileprivate var key: Key { Key(name: name, kind: kind) }

    fileprivate static func precedes(_ a: Key, _ b: Key) -> Bool {
        if (a.kind == .note) != (b.kind == .note) { return b.kind == .note }
        return FileListing.precedes(a.name, isDirectory: a.kind == .folder, b.name, isDirectory: b.kind == .folder)
    }
}

/// The tree's data: folders listed off the main thread on first use, kept by path, listed again when the disk
/// changes. Everything here runs on the main thread except `FileListing.list`.
@MainActor
final class FileTreeModel {
    let repo: Repo
    let showAll: Bool
    let root: FileItem
    /// Every folder that has been listed or is being listed, by absolute path: the folders file-system events reload.
    private(set) var loaded: [String: FileItem] = [:]
    private var waiting: [String: [() -> Void]] = [:]
    /// Detected run kinds, by file path; `.some(nil)` means "not runnable".
    private var runnables: [String: Runnable?] = [:]
    private var detecting = Set<String>()

    init(repo: Repo, showAll: Bool) {
        self.repo = repo
        self.showAll = showAll
        root = FileItem(url: repo.url, name: repo.name, kind: .folder, parent: nil)
    }

    func relativePath(_ item: FileItem) -> String {
        let base = repo.url.path
        return item.path.hasPrefix(base + "/") ? String(item.path.dropFirst(base.count + 1)) : ""
    }

    // MARK: Listing

    /// Listings under way. When it drops to zero, `onSettled` runs.
    private(set) var listingsUnderWay = 0
    var onSettled: (() -> Void)?

    /// Lists a folder once; `done` runs on the main thread when its children are known. Calls for a folder already
    /// being listed wait for that listing.
    func load(_ folder: FileItem, done: @escaping () -> Void) {
        guard folder.isFolder else { return }
        if folder.children != nil { done(); return }
        waiting[folder.path, default: []].append(done)
        guard !folder.isLoading else { return }
        folder.isLoading = true
        loaded[folder.path] = folder
        listingsUnderWay += 1
        list(folder) { [weak self] listing in
            guard let self else { return }
            folder.isLoading = false
            folder.children = self.items(from: listing, in: folder)
            // Callbacks may start further listings (revealing a deep file), so the count drops only after them.
            for callback in self.waiting.removeValue(forKey: folder.path) ?? [] { callback() }
            self.listingsUnderWay -= 1
            if self.listingsUnderWay == 0 { self.onSettled?() }
        }
    }

    /// Lists a loaded folder again and works out what changed: offsets of removed rows in the old children and of
    /// inserted rows in the new ones. Rows that stay keep their identity.
    func relist(_ folder: FileItem, done: @escaping (_ removed: IndexSet, _ inserted: IndexSet) -> Void) {
        if folder.isLoading {
            // It changed while its first listing ran, which may have missed the change: list it again afterwards.
            waiting[folder.path, default: []].append { [weak self] in self?.relist(folder, done: done) }
            return
        }
        guard folder.children != nil else { return }
        list(folder) { [weak self] listing in
            guard let self, let old = folder.children else { return }
            let fresh = self.items(from: listing, in: folder)
            let (removed, inserted) = TreeDiff.changes(from: old.map(\.key), to: fresh.map(\.key), precedes: FileItem.precedes)
            guard !removed.isEmpty || !inserted.isEmpty else {
                self.forgetRunnables(in: old)
                done(removed, inserted)
                return
            }
            var children = old
            for index in removed.reversed() {
                self.forget(children[index])
                children.remove(at: index)
            }
            for index in inserted { children.insert(fresh[index], at: index) }
            folder.children = children
            self.forgetRunnables(in: children)
            done(removed, inserted)
        }
    }

    private func list(_ folder: FileItem, then apply: @escaping (FileListing) -> Void) {
        let url = folder.url, showAll = showAll
        Task.detached(priority: .userInitiated) {
            let listing = FileListing.list(url, showAll: showAll)
            await MainActor.run { apply(listing) }
        }
    }

    private func items(from listing: FileListing, in folder: FileItem) -> [FileItem] {
        var items = listing.entries.map { entry in
            FileItem(
                url: folder.url.appendingPathComponent(entry.name, isDirectory: entry.isDirectory), name: entry.name,
                kind: entry.isDirectory ? .folder : .file, isSymlink: entry.isSymlink, isSkipped: entry.isSkipped, parent: folder
            )
        }
        let note = listing.unreadable ? FileListing.unreadableNote : listing.isCapped ? FileListing.capNote(shown: listing.entries.count, total: listing.total) : nil
        if let note { items.append(FileItem(url: folder.url, name: note, kind: .note, parent: folder)) }
        return items
    }

    /// A removed folder and everything listed under it.
    private func forget(_ item: FileItem) {
        runnables[item.path] = nil
        guard item.isFolder else { return }
        loaded[item.path] = nil
        item.children?.forEach(forget)
    }

    /// Files in a folder that was listed again may have changed inside, so whether they run is detected again.
    private func forgetRunnables(in items: [FileItem]) {
        for item in items where item.kind == .file { runnables[item.path] = nil }
    }

    /// The loaded item at a path, if its folder has been listed.
    func item(at path: String) -> FileItem? {
        if path == root.path { return root }
        if let folder = loaded[path] { return folder }
        let parent = (path as NSString).deletingLastPathComponent
        let name = (path as NSString).lastPathComponent
        return loaded[parent]?.children?.first { $0.name == name && !$0.isNote }
    }

    // MARK: What runs

    /// Whether a file runs, and how. Detecting reads Python and package.json files, so it happens off the main thread:
    /// the first call starts it and returns nil, and `detected` runs once it is known to run.
    func runnable(for item: FileItem, detected: @escaping () -> Void) -> Runnable? {
        guard item.kind == .file, Runnable.mightRun(item.name) else { return nil }
        if let known = runnables[item.path] { return known }
        detect(item) { if $0 != nil { detected() } }
        return nil
    }

    /// Runs `body` with the file's run kind as soon as it is known; never if the file does not run.
    func withRunnable(_ item: FileItem, _ body: @escaping (Runnable) -> Void) {
        guard item.kind == .file, Runnable.mightRun(item.name) else { return }
        if let known = runnables[item.path] {
            known.map(body)
        } else {
            detect(item) { $0.map(body) }
        }
    }

    private var detected: [String: [(Runnable?) -> Void]] = [:]

    private func detect(_ item: FileItem, then: @escaping (Runnable?) -> Void) {
        let path = item.path, url = item.url
        detected[path, default: []].append(then)
        guard !detecting.contains(path) else { return }
        detecting.insert(path)
        Task.detached(priority: .utility) {
            let found = Runnable(file: url)
            await MainActor.run { [weak self] in
                guard let self else { return }
                self.detecting.remove(path)
                self.runnables[path] = .some(found)
                for callback in self.detected.removeValue(forKey: path) ?? [] { callback(found) }
            }
        }
    }

    // MARK: Expansion, remembered per repo

    private var expandedKey: String { "expanded:" + repo.id }

    /// Open folders by absolute path (the key and format the tree has always used).
    var savedExpansion: Set<String> {
        get { Set(UserDefaults.standard.stringArray(forKey: expandedKey) ?? []) }
        set { UserDefaults.standard.set(newValue.sorted(), forKey: expandedKey) }
    }
}
