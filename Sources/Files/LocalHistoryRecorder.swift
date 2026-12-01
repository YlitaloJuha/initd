import Foundation

extension Notification.Name {
    /// Local history kept something new: the object is the repo's folder, as `LocalHistoryStore.normal` spells it.
    static let localHistoryChanged = Notification.Name("initd.localHistoryChanged")
}

/// What a recorded change was, for the callers that write files: a save, a replace, a revert.
struct LocalAction: Equatable {
    var kind: LocalVersion.Kind
    var detail: String?

    static let saved = LocalAction(kind: .saved)
}

/// Keeps local history (`LocalHistory`, `LocalHistoryStore`) as things happen: the editor's saves, Claude's edits and
/// turns, changes seen on disk, Replace in Files and reverts. Callers hand over the bytes they already hold and never
/// wait: hashing, compressing and writing happen on one serial queue of their own, which is the only place the store
/// is used.
final class LocalHistoryRecorder {
    static let shared = LocalHistoryRecorder(folder: AppSupport.folder.appendingPathComponent("LocalHistory"))

    private let queue = DispatchQueue(label: "initd.local-history", qos: .utility)
    private let store: LocalHistoryStore
    /// The repos' folders, spelt as the store spells them, to find the repo a file belongs to. Used on the queue only.
    private var roots: [String] = []
    private var sincePrune = 0
    /// Pruning runs at launch and again after this many recordings, so a long day of work stays within the limits.
    private static let pruneEvery = 200

    init(folder: URL) {
        store = LocalHistoryStore(folder: folder)
        queue.async { [store] in
            store.prune()
            // Versions written out for diffs of an earlier launch.
            try? FileManager.default.removeItem(at: LocalHistory.checkoutFolder)
        }
    }

    /// The repos and worktrees open now (on the main thread, whenever they change).
    func setRoots(_ folders: [String]) {
        let normal = folders.map(LocalHistoryStore.normal)
        queue.async { self.roots = Array(Set(normal + self.roots)) }
    }

    private func owner(_ path: String, root: String?) -> (root: String, path: String)? {
        let full = LocalHistoryStore.normal(path)
        if let root {
            let base = LocalHistoryStore.normal(root)
            if !roots.contains(base) { roots.append(base) }
            return ReaderPaths.relative(full, to: base).map { (base, $0) }
        }
        guard let base = ReaderPaths.owner(of: full, among: roots), let inside = ReaderPaths.relative(full, to: base) else { return nil }
        return (base, inside)
    }

    // MARK: Recording

    /// A change whose bytes the caller has: `after` nil when the file is gone. Files outside every open repo are not
    /// kept. `root` names the repo when the caller knows it (a session's worktree).
    func record(_ path: String, _ action: LocalAction, before: Data?, after: Data?, date: Date = Date(), beforeDate: Date? = nil, root: String? = nil) {
        queue.async {
            guard let (base, inside) = self.owner(path, root: root) else { return }
            let change = LocalChange(path: inside, kind: action.kind, detail: action.detail, date: date, before: before, beforeDate: beforeDate, after: after)
            self.keep([change], root: base)
        }
    }

    /// A change that is on disk now: the file is read off the main thread.
    func recordDisk(_ path: String, _ action: LocalAction, before: Data?, date: Date = Date(), root: String? = nil) {
        queue.async {
            guard let (base, inside) = self.owner(path, root: root) else { return }
            let after = try? Data(contentsOf: URL(fileURLWithPath: path))
            self.keep([LocalChange(path: inside, kind: action.kind, detail: action.detail, date: date, before: before, after: after)], root: base)
        }
    }

    /// One of Claude's edit tools reported back: the file as it is now. The first time the turn touches the file, the
    /// file as the turn's starting snapshot had it is kept too, dated at the turn's start.
    func recordClaudeEdit(_ path: String, root: URL, title: String, startTree: String?, started: Date) {
        queue.async {
            guard let (base, inside) = self.owner(path, root: root.path),
                  let after = try? Data(contentsOf: URL(fileURLWithPath: path)) else { return }
            var before: Data?
            let latest = LocalHistory.latest(inside, in: self.store.log(base))
            if let startTree, latest.map({ $0.date < started }) ?? true {
                // `./` reads the path from the working copy's folder, which may sit below the top of the repo.
                let blob = Subprocess.run(["git", "cat-file", "blob", "\(startTree):./\(inside)"], in: root)
                if blob.status == 0 { before = blob.output }
            }
            self.keep([LocalChange(path: inside, kind: .claude, detail: title, before: before, beforeDate: started, after: after)], root: base)
        }
    }

    /// A turn ended: each file it changed, before and after, from the turn's two snapshots (git's trees, so the
    /// versions are exactly what the review compares). What the watcher saw from outside meanwhile becomes the turn's.
    func recordTurn(_ record: TurnRecord, root: URL, title: String) {
        let files = record.files.filter { !$0.outsideRepo }
        guard !files.isEmpty else { return }
        queue.async {
            let base = LocalHistoryStore.normal(root.path)
            if !self.roots.contains(base) { self.roots.append(base) }
            try? self.store.attribute(root: base, paths: Set(files.map(\.path)), from: record.started, to: record.ended, kind: .claude, detail: title)
            var names: [String] = []
            if let start = record.startTree { names += files.map { "\(start):\($0.path)" } }
            if let end = record.endTree { names += files.map { "\(end):\($0.path)" } }
            let found = names.isEmpty ? [] : Self.catFile(names, in: root)
            let afterOffset = record.startTree == nil ? 0 : files.count
            let changes = files.enumerated().map { index, file -> LocalChange in
                let before = record.startTree == nil ? nil : found[index]
                var after = record.endTree == nil ? nil : found[afterOffset + index]
                // Not in the snapshot (ignored by git, or no snapshot): as the disk has it now.
                if after == nil, file.change != .deleted { after = try? Data(contentsOf: root.appendingPathComponent(file.path)) }
                return LocalChange(path: file.path, kind: .claude, detail: title, date: record.ended, before: before,
                                   beforeDate: record.started, after: after)
            }
            self.keep(changes, root: base)
        }
    }

    private func keep(_ changes: [LocalChange], root: String) {
        var kept = 0
        for change in changes { kept += ((try? store.record(change, root: root)) ?? []).count }
        sincePrune += changes.count
        if sincePrune >= Self.pruneEvery {
            sincePrune = 0
            store.prune()
        }
        guard kept > 0 else { return }
        DispatchQueue.main.async { NotificationCenter.default.post(name: .localHistoryChanged, object: root) }
    }

    /// `git cat-file --batch`: many files from git's object store in one run.
    private static func catFile(_ names: [String], in folder: URL) -> [Data?] {
        let process = Subprocess.process(["git", "cat-file", "--batch"], in: folder)
        let input = Pipe(), output = Pipe()
        process.standardInput = input
        process.standardOutput = output
        do { try process.run() } catch { return names.map { _ in nil } }
        let request = Data((names.joined(separator: "\n") + "\n").utf8)
        // Written on a thread of its own while the answer is read, so neither pipe fills up and stalls git.
        Thread.detachNewThread {
            try? input.fileHandleForWriting.write(contentsOf: request)
            try? input.fileHandleForWriting.close()
        }
        let answer = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return LocalHistory.batch(answer, count: names.count)
    }

    // MARK: Reading

    /// One file's versions, newest first, on the main thread.
    func versions(of path: String, root: String, done: @escaping ([LocalVersion]) -> Void) {
        queue.async {
            let found = self.store.versions(of: path, root: root)
            DispatchQueue.main.async { done(found) }
        }
    }

    /// The repo's recent changes, newest first, on the main thread.
    func recent(root: String, done: @escaping ([LocalChangeGroup]) -> Void) {
        queue.async {
            let groups = LocalHistory.recent(self.store.log(root))
            DispatchQueue.main.async { done(groups) }
        }
    }

    /// A version's bytes, on the main thread; nil when it is no longer kept.
    func content(_ blob: String, done: @escaping (Data?) -> Void) {
        queue.async {
            let data = self.store.content(blob)
            DispatchQueue.main.async { done(data) }
        }
    }

    /// How much is kept, for reports.
    func usage(done: @escaping (LocalHistoryStore.Usage) -> Void) {
        queue.async {
            let usage = self.store.usage()
            DispatchQueue.main.async { done(usage) }
        }
    }

    /// Writes a local diff's versions out for git, and compares with nothing when the file is gone from disk. Nil
    /// when a version is no longer kept.
    func prepare(_ subject: DiffSubject, in folder: URL) async -> DiffSubject? {
        guard case .local(let from, let to, let title) = subject.sides else { return subject }
        return await withCheckedContinuation { continuation in
            queue.async {
                let written = [from, to ?? ""].allSatisfy { $0.isEmpty || self.checkout($0) }
                guard written else { return continuation.resume(returning: nil) }
                if to == nil, !FileManager.default.fileExists(atPath: folder.appendingPathComponent(subject.file).path) {
                    return continuation.resume(returning: DiffSubject(.local(from: from, to: "", title: title), file: subject.file))
                }
                continuation.resume(returning: subject)
            }
        }
    }

    private func checkout(_ blob: String) -> Bool {
        let url = URL(fileURLWithPath: LocalHistory.checkoutPath(blob))
        if FileManager.default.fileExists(atPath: url.path) { return true }
        guard let data = store.content(blob) else { return false }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        return (try? data.write(to: url, options: .atomic)) != nil
    }
}
