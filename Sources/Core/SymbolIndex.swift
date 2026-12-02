import Foundation

/// A declaration somewhere in a repo: its file (relative to the repo) and the symbol.
struct SymbolHit: Equatable, Sendable {
    let path: String
    let symbol: CodeSymbol
    let language: CodeLanguage
}

/// Every declaration of one repo's code files, for go to definition (by exact name) and ⌥⌘O (by fuzzy name). Built
/// off the main thread by `SymbolIndexStore` and never changed afterwards: a refresh makes a new one, reusing what it
/// read for each file whose size and date have not changed, so a refresh after an edit reads only that file.
final class SymbolIndex: @unchecked Sendable {
    struct File: Equatable, Sendable {
        let path: String
        let language: CodeLanguage
        let size: Int
        let modified: TimeInterval
        let symbols: [CodeSymbol]
    }

    /// What a build did with the index before it (the last one, or the one saved at the last launch): entries kept as
    /// they were, files read again because their size or date changed, files new to it, and files gone from the repo.
    struct Changes: Equatable, Sendable {
        var reused = 0
        var changed = 0
        var added = 0
        var dropped = 0

        /// Nothing new since the index before: there is nothing to save.
        var none: Bool { changed == 0 && added == 0 && dropped == 0 }
    }

    let root: URL
    /// When it was checked against the disk; a saved index, loaded but not yet checked, is as old as can be.
    let builtAt: Date
    let files: [File]
    /// How long the build took and how many files it had to read (not reused), for the timing report.
    let buildSeconds: Double
    let filesRead: Int
    let changes: Changes
    let symbolCount: Int

    /// Name → (file, symbol) pairs.
    private let byName: [String: [(file: Int32, symbol: Int32)]]
    /// The distinct names in one flat byte buffer, for fuzzy search without making strings.
    private let nameBytes: [UInt8]
    private let nameEnds: [Int]
    private let names: [String]

    init(root: URL, files: [File], buildSeconds: Double = 0, filesRead: Int = 0, changes: Changes = Changes(), builtAt: Date = Date()) {
        self.root = root
        self.files = files
        self.builtAt = builtAt
        self.buildSeconds = buildSeconds
        self.filesRead = filesRead
        self.changes = changes
        var byName: [String: [(file: Int32, symbol: Int32)]] = [:]
        var count = 0
        for (f, file) in files.enumerated() {
            for (s, symbol) in file.symbols.enumerated() {
                byName[symbol.name, default: []].append((Int32(f), Int32(s)))
                count += 1
            }
        }
        symbolCount = count
        self.byName = byName
        // In the dictionary's order, not sorted: `search` orders what it finds by itself, down to the name, and sorting
        // 700,000 names took 150 ms of every build and every load of a 50,000-file repo.
        let names = Array(byName.keys)
        var bytes: [UInt8] = []
        var ends: [Int] = []
        ends.reserveCapacity(names.count)
        for name in names {
            bytes.append(contentsOf: name.utf8)
            ends.append(bytes.count)
        }
        self.names = names
        nameBytes = bytes
        nameEnds = ends
    }

    /// The file entry for a path, if it was indexed.
    func file(_ path: String) -> File? { files.first { $0.path == path } }

    private func hit(_ ref: (file: Int32, symbol: Int32)) -> SymbolHit {
        let file = files[Int(ref.file)]
        return SymbolHit(path: file.path, symbol: file.symbols[Int(ref.symbol)], language: file.language)
    }

    /// Every declaration of exactly this name.
    func definitions(of name: String) -> [SymbolHit] {
        byName[name]?.map(hit) ?? []
    }

    func hasDefinition(_ name: String) -> Bool { byName[name] != nil }

    struct Match: Equatable {
        let hit: SymbolHit
        let match: FuzzyMatch.Match
    }

    /// The best `limit` declarations for a fuzzy query, best first: by match, then shorter names, then types before
    /// functions before the rest, then shorter paths.
    func search(_ query: String, limit: Int, isCancelled: () -> Bool = { false }) -> [Match] {
        let pattern = FuzzyMatch.Pattern(query)
        guard !pattern.isEmpty, limit > 0 else { return [] }
        let matcher = FuzzyMatch.Matcher(pattern)
        var matched: [(name: Int, match: FuzzyMatch.Match)] = []
        nameBytes.withUnsafeBufferPointer { all in
            var start = 0
            for index in 0..<nameEnds.count {
                if index & 4095 == 0, isCancelled() { return }
                let end = nameEnds[index]
                let name = UnsafeBufferPointer(rebasing: all[start..<end])
                start = end
                if let found = matcher.match(name, stem: nil, positions: false) { matched.append((index, found)) }
            }
        }
        // Names first (cheap), then their declarations: a name declared many times does not crowd out the rest.
        matched.sort { a, b in
            if a.match.tier != b.match.tier { return a.match.tier > b.match.tier }
            if a.match.score != b.match.score { return a.match.score > b.match.score }
            let la = nameEnds[a.name] - (a.name == 0 ? 0 : nameEnds[a.name - 1]), lb = nameEnds[b.name] - (b.name == 0 ? 0 : nameEnds[b.name - 1])
            if la != lb { return la < lb }
            return names[a.name] < names[b.name]
        }
        var result: [Match] = []
        for entry in matched {
            guard result.count < limit else { break }
            let name = names[entry.name]
            var match = entry.match
            match.positions = FuzzyMatch.match(pattern, name)?.positions ?? []
            let hits = (byName[name] ?? []).map(hit).sorted(by: Self.declarationOrder)
            for hit in hits.prefix(limit - result.count) { result.append(Match(hit: hit, match: match)) }
        }
        return result
    }

    /// Types before functions before the rest, then shorter paths, then the path and line.
    static func declarationOrder(_ a: SymbolHit, _ b: SymbolHit) -> Bool {
        if a.symbol.kind.rank != b.symbol.kind.rank { return a.symbol.kind.rank < b.symbol.kind.rank }
        if a.path.utf8.count != b.path.utf8.count { return a.path.utf8.count < b.path.utf8.count }
        if a.path != b.path { return a.path < b.path }
        return a.symbol.line < b.symbol.line
    }

    // MARK: Building

    /// Reads the code files among `paths` (relative to `root`), reusing `previous`'s entries for files whose size
    /// and date are unchanged; `previous`'s files missing from `paths` are dropped. Blocks: call it off the main
    /// thread. Uses every core.
    ///
    /// Size and date (to the nanosecond), not git's blob ids: `git ls-files -s` names what is staged, so a file edited
    /// and not yet added keeps its old id; finding those takes `git ls-files -m`, which checks every tracked file's
    /// date itself, and untracked files have no id at all. On 50,000 files the two git calls took 0.25 to 0.6 s
    /// together, about what one `stat` a code file spread over every core takes (0.3 to 0.6 s), which covers tracked
    /// and untracked files the same way and needs no git.
    static func build(root: URL, paths: [String], previous: SymbolIndex? = nil, isCancelled: @escaping () -> Bool = { false }) -> SymbolIndex {
        let started = Date()
        let code = paths.compactMap { path in CodeLanguage.of(fileName: path).map { (path, $0) } }
        var old: [String: File] = [:]
        if let previous {
            old.reserveCapacity(previous.files.count)
            for file in previous.files { old[file.path] = file }
        }
        let results = UnsafeMutableBufferPointer<File?>.allocate(capacity: code.count)
        results.initialize(repeating: nil)
        defer { results.deinitialize(); results.deallocate() }
        let read = Counter(), reused = Counter(), renewed = Counter()
        let chunk = 64
        let chunks = (code.count + chunk - 1) / chunk
        DispatchQueue.concurrentPerform(iterations: chunks) { c in
            guard !isCancelled() else { return }
            var readHere = 0, reusedHere = 0, renewedHere = 0
            for index in (c * chunk)..<min(code.count, (c + 1) * chunk) {
                let (path, language) = code[index]
                let url = root.appendingPathComponent(path)
                var info = stat()
                guard stat(url.path, &info) == 0, info.st_mode & S_IFMT == S_IFREG else { continue }
                let size = Int(info.st_size)
                let modified = Double(info.st_mtimespec.tv_sec) + Double(info.st_mtimespec.tv_nsec) / 1e9
                if let known = old[path] {
                    if known.size == size, known.modified == modified {
                        results[index] = known
                        reusedHere += 1
                        continue
                    }
                    renewedHere += 1
                }
                var symbols: [CodeSymbol] = []
                if size <= CodeSymbols.sizeLimit, let data = FileManager.default.contents(atPath: url.path) {
                    symbols = CodeSymbols.symbols(in: data, language: language)
                    readHere += 1
                }
                results[index] = File(path: path, language: language, size: size, modified: modified, symbols: symbols)
            }
            read.add(readHere)
            reused.add(reusedHere)
            renewed.add(renewedHere)
        }
        let files = results.compactMap { $0 }
        let changes = Changes(reused: reused.value, changed: renewed.value, added: files.count - reused.value - renewed.value,
                              dropped: old.count - reused.value - renewed.value)
        return SymbolIndex(root: root, files: files, buildSeconds: Date().timeIntervalSince(started), filesRead: read.value, changes: changes)
    }

    /// The same index with some files read again (after a save, or Claude's edits): paths relative to the root.
    func updating(_ paths: [String]) -> SymbolIndex {
        let changed = Set(paths)
        var kept = files.filter { !changed.contains($0.path) }
        let had = Set(files.lazy.map(\.path).filter { changed.contains($0) })
        let fresh = SymbolIndex.build(root: root, paths: paths)
        let renewed = fresh.files.filter { had.contains($0.path) }.count
        let changes = Changes(reused: kept.count, changed: renewed, added: fresh.files.count - renewed, dropped: had.count - renewed)
        kept += fresh.files
        return SymbolIndex(root: root, files: kept, buildSeconds: fresh.buildSeconds, filesRead: fresh.filesRead, changes: changes)
    }
}

/// A count several threads add to.
private final class Counter: @unchecked Sendable {
    private let lock = NSLock()
    private var count = 0
    var value: Int { lock.withLock { count } }
    func add(_ n: Int = 1) { lock.withLock { count += n } }
}

// MARK: - Choosing among definitions

enum DefinitionRanking {
    /// The declarations go to definition offers for a name used in `path`, best first. Declarations in another
    /// language are dropped when the file's own language has one (a TypeScript call never means a Swift function of
    /// the same name); then the file itself, then the nearest folder, then types before functions before the rest.
    static func rank(_ hits: [SymbolHit], from path: String?) -> [SymbolHit] {
        let language = path.flatMap { CodeLanguage.of(fileName: $0) }
        var candidates = hits
        if let language, candidates.contains(where: { $0.language == language }) {
            candidates = candidates.filter { $0.language == language }
        }
        let folder = path.map { ($0 as NSString).deletingLastPathComponent } ?? ""
        return candidates.sorted { a, b in
            let sameA = a.path == path, sameB = b.path == path
            if sameA != sameB { return sameA }
            let nearA = sharedDepth(a.path, folder), nearB = sharedDepth(b.path, folder)
            if nearA != nearB { return nearA > nearB }
            return SymbolIndex.declarationOrder(a, b)
        }
    }

    /// How many leading folders a file shares with a folder.
    static func sharedDepth(_ path: String, _ folder: String) -> Int {
        let a = (path as NSString).deletingLastPathComponent.split(separator: "/")
        let b = folder.split(separator: "/")
        var depth = 0
        while depth < min(a.count, b.count), a[depth] == b[depth] { depth += 1 }
        return depth
    }

    /// Declarations in the file being read, from its text as it is now (unsaved edits too), with its locals: the
    /// nearest one above `line` first, as a local shadows what is further away.
    static func local(_ name: String, in symbols: [CodeSymbol], path: String, language: CodeLanguage, before line: Int) -> [SymbolHit] {
        symbols.filter { $0.name == name }
            .sorted { a, b in
                let aboveA = a.line <= line, aboveB = b.line <= line
                if aboveA != aboveB { return aboveA }
                return aboveA ? a.line > b.line : a.line < b.line
            }
            .map { SymbolHit(path: path, symbol: $0, language: language) }
    }
}

// MARK: - The store

/// One symbol index per repo, built off the main thread and shared. An index older than `maxAge` is still returned at
/// once while a fresh one builds (which reads only the files that changed), so navigation never waits when it has one.
///
/// With a `disk`, each repo's index is kept between launches: the first time a repo is asked for, its saved index is
/// read off the main thread and used at once while the first refresh checks every file against the disk; an index
/// that changed is saved again once it settles (`SymbolIndexSaving`). The app's own store, `shared`, is declared in
/// the app, which knows its data folder.
actor SymbolIndexStore {
    /// One refresh: git listing the files, then the build reading those that changed.
    struct Refresh: Sendable {
        /// Until the list was in hand (at a launch, the saved index is read meanwhile).
        var listSeconds: Double
        var buildSeconds: Double
        var filesRead: Int
        var changes: SymbolIndex.Changes
        var at: Date
    }

    /// What happened to one repo's index since launch, for the timing report.
    struct Report: Sendable {
        /// What reading the saved index found (nil: not tried, as without a disk). Its timings, not the index.
        var load: SymbolIndexDisk.Loaded?
        /// When an index was first asked for, and when the first one was in hand (the saved one, or a build).
        var askedAt: Date?
        var readyAt: Date?
        var readyFromDisk = false
        var firstRefresh: Refresh?
        var lastRefresh: Refresh?
        var lastSave: SymbolIndexDisk.Saved?
        var saves = 0
        /// The index in memory is newer than the saved one: a save is due.
        var unsaved = false
        /// A build or a write is under way.
        var busy = false
    }

    private let disk: SymbolIndexDisk?
    /// False: a saved index is never read (to time a launch from nothing), though indexes are still saved.
    private let readsSaved: Bool

    private var indexes: [String: SymbolIndex] = [:]
    private var building: [String: Task<SymbolIndex, Never>] = [:]
    /// Reading each repo's saved index: once a launch, whatever it finds.
    private var loading: [String: Task<Void, Never>] = [:]
    private var reports: [String: Report] = [:]
    private var saving: [String: Task<Void, Never>] = [:]
    private var writing: Set<String> = []

    init(disk: SymbolIndexDisk? = nil, readsSaved: Bool = true) {
        self.disk = disk
        self.readsSaved = readsSaved
    }

    private func key(_ root: URL, _ skipping: Set<String>) -> String {
        root.standardizedFileURL.path + "|" + skipping.sorted().joined(separator: ",")
    }

    /// The index for a repo: the one in memory or saved (refreshed in the background when old), or a new one, waited for.
    func index(for root: URL, skipping: Set<String>, maxAge: TimeInterval = 30) async -> SymbolIndex {
        let key = key(root, skipping)
        asked(key)
        if indexes[key] == nil { await loadSaved(root, skipping) }
        if let index = indexes[key] {
            if Date().timeIntervalSince(index.builtAt) > maxAge { refresh(root, skipping) }
            return index
        }
        return await refresh(root, skipping).value
    }

    /// The index in memory, without building or reading anything.
    func cached(for root: URL, skipping: Set<String>) -> SymbolIndex? {
        indexes[key(root, skipping)]
    }

    /// The index in memory, else the one saved at an earlier launch (read off the main thread, once a launch). Never
    /// builds: nil when there is neither.
    func available(for root: URL, skipping: Set<String>) async -> SymbolIndex? {
        let key = key(root, skipping)
        asked(key)
        if indexes[key] == nil { await loadSaved(root, skipping) }
        return indexes[key]
    }

    private func loadSaved(_ root: URL, _ skipping: Set<String>) async {
        let key = key(root, skipping)
        if let running = loading[key] { return await running.value }
        guard let disk, readsSaved else { return }
        let task = Task<Void, Never> {
            let loaded = await Task.detached(priority: .userInitiated) { disk.load(root: root, skipping: skipping) }.value
            var timings = loaded
            timings.index = nil
            reports[key, default: Report()].load = timings
            // A build that landed meanwhile is newer.
            if indexes[key] == nil, let index = loaded.index {
                indexes[key] = index
                ready(key, fromDisk: true)
            }
        }
        loading[key] = task
        await task.value
    }

    /// Builds again now (unless a build is running), reusing what the last one read, or the saved index, for files
    /// whose size and date have not changed.
    @discardableResult
    func refresh(_ root: URL, _ skipping: Set<String>) -> Task<SymbolIndex, Never> {
        let key = key(root, skipping)
        if let running = building[key] { return running }
        let task = Task<SymbolIndex, Never> {
            let listStart = Date()
            // The full list, untracked files included (a file Claude just wrote is one): the palette's first, quick
            // list leaves them out. Joins a listing already running; the palette gets the fresh list too.
            let listing = await FileIndexStore.shared.rebuild(root, skipping)
            // Meanwhile the saved index, so a launch reads only what changed while the app was closed.
            if indexes[key] == nil { await loadSaved(root, skipping) }
            let previous = indexes[key]
            let list = await listing.value
            let listSeconds = Date().timeIntervalSince(listStart)
            let index = await Task.detached(priority: .utility) {
                SymbolIndex.build(root: root, paths: list.paths, previous: previous)
            }.value
            indexes[key] = index
            building[key] = nil
            built(key, index, listSeconds: listSeconds, root: root, skipping: skipping)
            return index
        }
        building[key] = task
        return task
    }

    /// Reads these files again (absolute paths) in every index of the repo that holds them.
    func update(root: URL, skipping: Set<String>, files: [String]) async {
        let key = key(root, skipping)
        guard let index = indexes[key] else { return }
        let base = root.standardizedFileURL.path + "/"
        let paths = files.compactMap { $0.hasPrefix(base) ? String($0.dropFirst(base.count)) : nil }
            .filter { CodeLanguage.of(fileName: $0) != nil }
        guard !paths.isEmpty else { return }
        let updated = await Task.detached(priority: .utility) { index.updating(paths) }.value
        // A full build that finished meanwhile is newer than this one.
        guard indexes[key] === index else { return }
        indexes[key] = updated
        if !updated.changes.none {
            reports[key, default: Report()].unsaved = true
            scheduleSave(key, root, skipping)
        }
    }

    // MARK: Saving

    /// Writes a repo's index now if it is newer than the saved one, after any write under way.
    func saveNow(root: URL, skipping: Set<String>) async {
        let key = key(root, skipping)
        let pending = saving[key]
        pending?.cancel()
        await pending?.value
        await write(key, root, skipping)
    }

    /// What happened to a repo's index since launch.
    func report(for root: URL, skipping: Set<String>) -> Report? {
        let key = key(root, skipping)
        guard var report = reports[key] else { return nil }
        report.busy = building[key] != nil || writing.contains(key)
        if disk == nil { report.unsaved = false }
        return report
    }

    private func asked(_ key: String) {
        if reports[key]?.askedAt == nil { reports[key, default: Report()].askedAt = Date() }
    }

    private func ready(_ key: String, fromDisk: Bool) {
        guard reports[key]?.readyAt == nil else { return }
        reports[key, default: Report()].readyAt = Date()
        reports[key, default: Report()].readyFromDisk = fromDisk
    }

    private func built(_ key: String, _ index: SymbolIndex, listSeconds: Double, root: URL, skipping: Set<String>) {
        ready(key, fromDisk: false)
        let refresh = Refresh(listSeconds: listSeconds, buildSeconds: index.buildSeconds, filesRead: index.filesRead, changes: index.changes, at: Date())
        var report = reports[key, default: Report()]
        if report.firstRefresh == nil { report.firstRefresh = refresh }
        report.lastRefresh = refresh
        // Nothing changed since the index before (the saved one, at a launch): nothing new to save.
        if !index.changes.none { report.unsaved = true }
        reports[key] = report
        if report.unsaved { scheduleSave(key, root, skipping) }
    }

    private func scheduleSave(_ key: String, _ root: URL, _ skipping: Set<String>) {
        guard disk != nil else { return }
        let before = saving[key]
        before?.cancel()
        let delay = SymbolIndexSaving.delay(sinceLastSave: reports[key]?.lastSave.map { Date().timeIntervalSince($0.at) })
        saving[key] = Task {
            // A write under way finishes first: two saves never overlap.
            await before?.value
            try? await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
            guard !Task.isCancelled else { return }
            await write(key, root, skipping)
        }
    }

    private func write(_ key: String, _ root: URL, _ skipping: Set<String>) async {
        // A build under way schedules its own save when it lands.
        guard let disk, building[key] == nil, !writing.contains(key), reports[key]?.unsaved == true, let index = indexes[key] else { return }
        // Cleared before writing: a change while it writes marks it again.
        reports[key]?.unsaved = false
        writing.insert(key)
        let saved = await Task.detached(priority: .utility) { disk.save(index, skipping: skipping) }.value
        writing.remove(key)
        reports[key]?.lastSave = saved
        reports[key]?.saves += 1
        // A write that failed (a full disk) is tried again after the next build; one too big to save is not.
        if saved.failure != nil, saved.bytes <= disk.fileLimit { reports[key]?.unsaved = true }
    }
}
