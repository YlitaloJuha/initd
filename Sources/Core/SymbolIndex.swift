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
    struct File: Sendable {
        let path: String
        let language: CodeLanguage
        let size: Int
        let modified: TimeInterval
        let symbols: [CodeSymbol]
    }

    let root: URL
    let builtAt: Date
    let files: [File]
    /// How long the build took and how many files it had to read (not reused), for the timing report.
    let buildSeconds: Double
    let filesRead: Int
    let symbolCount: Int

    /// Name → (file, symbol) pairs.
    private let byName: [String: [(file: Int32, symbol: Int32)]]
    /// The distinct names in one flat byte buffer, for fuzzy search without making strings.
    private let nameBytes: [UInt8]
    private let nameEnds: [Int]
    private let names: [String]

    init(root: URL, files: [File], buildSeconds: Double = 0, filesRead: Int = 0, builtAt: Date = Date()) {
        self.root = root
        self.files = files
        self.builtAt = builtAt
        self.buildSeconds = buildSeconds
        self.filesRead = filesRead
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
        let names = byName.keys.sorted()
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
    /// and date are unchanged. Blocks: call it off the main thread. Uses every core.
    static func build(root: URL, paths: [String], previous: SymbolIndex? = nil, isCancelled: @escaping () -> Bool = { false }) -> SymbolIndex {
        let started = Date()
        let code = paths.compactMap { path in CodeLanguage.of(fileName: path).map { (path, $0) } }
        var old: [String: File] = [:]
        if let previous { for file in previous.files { old[file.path] = file } }
        let results = UnsafeMutableBufferPointer<File?>.allocate(capacity: code.count)
        results.initialize(repeating: nil)
        defer { results.deinitialize(); results.deallocate() }
        let read = Counter()
        let chunk = 64
        let chunks = (code.count + chunk - 1) / chunk
        DispatchQueue.concurrentPerform(iterations: chunks) { c in
            guard !isCancelled() else { return }
            for index in (c * chunk)..<min(code.count, (c + 1) * chunk) {
                let (path, language) = code[index]
                let url = root.appendingPathComponent(path)
                var info = stat()
                guard stat(url.path, &info) == 0, info.st_mode & S_IFMT == S_IFREG else { continue }
                let size = Int(info.st_size)
                let modified = Double(info.st_mtimespec.tv_sec) + Double(info.st_mtimespec.tv_nsec) / 1e9
                if let known = old[path], known.size == size, known.modified == modified {
                    results[index] = known
                    continue
                }
                var symbols: [CodeSymbol] = []
                if size <= CodeSymbols.sizeLimit, let data = FileManager.default.contents(atPath: url.path) {
                    symbols = CodeSymbols.symbols(in: data, language: language)
                    read.add()
                }
                results[index] = File(path: path, language: language, size: size, modified: modified, symbols: symbols)
            }
        }
        let files = results.compactMap { $0 }
        return SymbolIndex(root: root, files: files, buildSeconds: Date().timeIntervalSince(started), filesRead: read.value)
    }

    /// The same index with some files read again (after a save, or Claude's edits): paths relative to the root.
    func updating(_ paths: [String]) -> SymbolIndex {
        let changed = Set(paths)
        var kept = files.filter { !changed.contains($0.path) }
        let fresh = SymbolIndex.build(root: root, paths: paths)
        kept += fresh.files
        return SymbolIndex(root: root, files: kept, buildSeconds: fresh.buildSeconds, filesRead: fresh.filesRead)
    }
}

/// A count several threads add to.
private final class Counter: @unchecked Sendable {
    private let lock = NSLock()
    private var count = 0
    var value: Int { lock.withLock { count } }
    func add() { lock.withLock { count += 1 } }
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
actor SymbolIndexStore {
    static let shared = SymbolIndexStore()

    private var indexes: [String: SymbolIndex] = [:]
    private var building: [String: Task<SymbolIndex, Never>] = [:]

    private func key(_ root: URL, _ skipping: Set<String>) -> String {
        root.standardizedFileURL.path + "|" + skipping.sorted().joined(separator: ",")
    }

    /// The index for a repo: the one built (refreshed in the background when old), or a new one, waited for.
    func index(for root: URL, skipping: Set<String>, maxAge: TimeInterval = 30) async -> SymbolIndex {
        let key = key(root, skipping)
        if let index = indexes[key] {
            if Date().timeIntervalSince(index.builtAt) > maxAge { refresh(root, skipping) }
            return index
        }
        return await refresh(root, skipping).value
    }

    func cached(for root: URL, skipping: Set<String>) -> SymbolIndex? {
        indexes[key(root, skipping)]
    }

    /// Builds again now (unless a build is running), reusing what the last one read for unchanged files.
    @discardableResult
    func refresh(_ root: URL, _ skipping: Set<String>) -> Task<SymbolIndex, Never> {
        let key = key(root, skipping)
        if let running = building[key] { return running }
        let previous = indexes[key]
        let task = Task<SymbolIndex, Never> {
            // The full list, untracked files included (a file Claude just wrote is one): the palette's first, quick
            // list leaves them out. Joins a listing already running; the palette gets the fresh list too.
            let list = await FileIndexStore.shared.rebuild(root, skipping).value
            let index = await Task.detached(priority: .utility) {
                SymbolIndex.build(root: root, paths: list.paths, previous: previous)
            }.value
            indexes[key] = index
            building[key] = nil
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
        if indexes[key] === index { indexes[key] = updated }
    }
}
