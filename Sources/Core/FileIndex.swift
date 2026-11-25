import Foundation

/// Every file of one repo, for ⌘K. The paths come from git's own list (`git ls-files --cached --others
/// --exclude-standard`: tracked and untracked files, without what .gitignore hides), minus the folders the file list
/// skips (node_modules, build output, …). Outside a git repo the folder is walked instead. The paths are kept in one
/// flat byte buffer so a search over a hundred thousand of them is a scan, not a pile of string work.
final class FileList: @unchecked Sendable {
    let root: URL
    let builtAt: Date
    /// How many files there were before the cap.
    let total: Int
    var truncated: Bool { total > count }
    let count: Int

    private let bytes: [UInt8]
    /// Where each path ends in `bytes`; it starts where the one before ends.
    private let ends: [Int]

    /// At most this many paths are kept, so a giant monorepo cannot eat memory.
    static let cap = 100_000

    init(root: URL, paths: [String], total: Int? = nil, builtAt: Date = Date()) {
        self.root = root
        self.builtAt = builtAt
        var bytes: [UInt8] = []
        bytes.reserveCapacity(paths.reduce(0) { $0 + $1.utf8.count })
        var ends: [Int] = []
        ends.reserveCapacity(paths.count)
        for path in paths {
            bytes.append(contentsOf: path.utf8)
            ends.append(bytes.count)
        }
        self.bytes = bytes
        self.ends = ends
        count = paths.count
        self.total = total ?? paths.count
    }

    func path(at index: Int) -> String {
        let start = index == 0 ? 0 : ends[index - 1]
        return String(decoding: bytes[start..<ends[index]], as: UTF8.self)
    }

    var paths: [String] { (0..<count).map(path(at:)) }

    struct Hit: Equatable {
        let path: String
        let match: FuzzyMatch.Match
    }

    /// The best `limit` files for a query, best first, with matched positions. `boosts` adds points to some paths
    /// (recently opened files) inside their tier. Ties go to the shorter name, the shorter path, then the alphabet.
    func search(_ query: String, limit: Int, boosts: [String: Int] = [:], isCancelled: () -> Bool = { false }) -> [Hit] {
        let pattern = FuzzyMatch.Pattern(query)
        guard !pattern.isEmpty, limit > 0, !Self.isSentence(pattern) else { return [] }
        let matcher = FuzzyMatch.Matcher(pattern)
        // Boosted paths as bytes, by length, so checking a matched path costs a length lookup and rarely a compare.
        var boosted: [Int: [([UInt8], Int)]] = [:]
        for (path, points) in boosts where points != 0 { boosted[path.utf8.count, default: []].append((Array(path.utf8), points)) }
        func boost(_ path: UnsafeBufferPointer<UInt8>) -> Int {
            guard let same = boosted[path.count] else { return 0 }
            return same.first { $0.0.elementsEqual(path) }?.1 ?? 0
        }
        // (tier, score, name length, path length, index): kept sorted, best first, at most `limit` long.
        typealias Entry = (tier: Int, score: Int, name: Int, length: Int, index: Int)
        func better(_ a: Entry, _ b: Entry) -> Bool {
            if a.tier != b.tier { return a.tier > b.tier }
            if a.score != b.score { return a.score > b.score }
            if a.name != b.name { return a.name < b.name }
            if a.length != b.length { return a.length < b.length }
            let pa = path(at: a.index), pb = path(at: b.index)
            let la = pa.lowercased(), lb = pb.lowercased()
            return la != lb ? la < lb : pa < pb
        }
        var best: [Entry] = []
        bytes.withUnsafeBufferPointer { all in
            var start = 0
            for index in 0..<count {
                if index & 1023 == 0, isCancelled() { return }
                let end = ends[index]
                let path = UnsafeBufferPointer(rebasing: all[start..<end])
                start = end
                let nameStart = FuzzyMatch.nameStart(of: path)
                // Once the best `limit` are all better than some tier, lower tiers need not be worked out.
                let floor = best.count == limit ? FuzzyMatch.Tier(rawValue: best[limit - 1].tier) ?? .path : .path
                guard let match = matcher.matchFile(path, nameStart: nameStart, positions: false, atLeast: floor) else { continue }
                let entry: Entry = (match.tier.rawValue, match.score + boost(path), path.count - nameStart, path.count, index)
                if best.count == limit, let worst = best.last, !better(entry, worst) { continue }
                let at = best.firstIndex { better(entry, $0) } ?? best.count
                best.insert(entry, at: at)
                if best.count > limit { best.removeLast() }
            }
        }
        return best.map { entry in
            let path = self.path(at: entry.index)
            var match = FuzzyMatch.matchFile(pattern, path: path, positions: true)!
            match.score = entry.score
            return Hit(path: path, match: match)
        }
    }

    /// Text too long to be a file name (a question for Claude, a pasted paragraph): not worth scanning every path for.
    static func isSentence(_ pattern: FuzzyMatch.Pattern) -> Bool {
        pattern.words.count > 6 || pattern.compact.count > 160
    }

    // MARK: Building

    /// Lists the repo's files: git's list when the folder is a git repo, else a walk of the folder.
    /// `skipping`: folder and file names left out wherever they appear (the file list's skipped folders).
    /// `untracked`: also list untracked files. That needs git to walk the whole folder, which is most of the time
    /// in a big repo (1.7 s of 1.9 s for 100,000 files), so the store first builds without them.
    static func load(root: URL, skipping: Set<String>, untracked: Bool = true, cap: Int = FileList.cap) -> FileList {
        var paths = gitPaths(root: root, untracked: untracked) ?? walk(root: root, skipping: skipping, cap: cap)
        if !skipping.isEmpty { paths.removeAll { isSkipped($0, skipping) } }
        let total = paths.count
        if paths.count > cap { paths.removeLast(paths.count - cap) }
        return FileList(root: root, paths: paths, total: total)
    }

    static func isSkipped(_ path: String, _ skipping: Set<String>) -> Bool {
        var component = Substring()
        var rest = Substring(path)
        while let slash = rest.firstIndex(of: "/") {
            component = rest[..<slash]
            if skipping.contains(String(component)) { return true }
            rest = rest[rest.index(after: slash)...]
        }
        return skipping.contains(String(rest))
    }

    /// Nil when git cannot list the folder (not a repo, git missing).
    static func gitPaths(root: URL, untracked: Bool = true) -> [String]? {
        let untrackedFlags = untracked ? ["--others", "--exclude-standard"] : []
        let result = Subprocess.run(["git", "-c", "core.quotepath=off", "ls-files", "-z", "--cached"] + untrackedFlags, in: root)
        guard result.status == 0 else { return nil }
        var paths: [String] = []
        var previous: Substring?
        // Unmerged files are listed once per stage; keep one.
        for piece in result.output.split(separator: 0) {
            let path = Substring(decoding: piece, as: UTF8.self)
            if path == previous { continue }
            previous = path
            paths.append(String(path))
        }
        return paths
    }

    /// Walks the folder; stops a little past the cap, so a folder that is not a repo (a home folder) cannot run on.
    static func walk(root: URL, skipping: Set<String>, cap: Int) -> [String] {
        guard let walker = FileManager.default.enumerator(atPath: root.path) else { return [] }
        var paths: [String] = []
        while let path = walker.nextObject() as? String {
            if skipping.contains((path as NSString).lastPathComponent) {
                walker.skipDescendants()
                continue
            }
            guard walker.fileAttributes?[.type] as? FileAttributeType == .typeRegular else { continue }
            paths.append(path)
            if paths.count > cap { break }
        }
        return paths.sorted()
    }
}

/// One file list per repo, built off the main thread and shared. A list younger than `maxAge` is used as it is; an
/// older one is still returned at once while a fresh one builds, so ⌘K never waits for git when it has something.
actor FileIndexStore {
    static let shared = FileIndexStore()

    private var lists: [String: FileList] = [:]
    private var building: [String: Task<FileList, Never>] = [:]

    private func key(_ root: URL, _ skipping: Set<String>) -> String {
        root.standardizedFileURL.path + "|" + skipping.sorted().joined(separator: ",")
    }

    func list(for root: URL, skipping: Set<String>, maxAge: TimeInterval = 30) async -> FileList {
        let key = key(root, skipping)
        if let list = lists[key] {
            if Date().timeIntervalSince(list.builtAt) > maxAge { _ = rebuild(root, skipping) }
            return list
        }
        // The first time: tracked files at once, the full list (with untracked files) when git has walked the folder.
        _ = rebuild(root, skipping)
        let quick = await Task.detached(priority: .userInitiated) { FileList.load(root: root, skipping: skipping, untracked: false) }.value
        if let landed = lists[key] { return landed }
        lists[key] = quick
        return quick
    }

    /// The list if one has been built, without building.
    func cached(for root: URL, skipping: Set<String>) -> FileList? {
        lists[key(root, skipping)]
    }

    /// Starts building now (when a repo is chosen, or after files changed), unless a build is already running.
    @discardableResult
    func rebuild(_ root: URL, _ skipping: Set<String>) -> Task<FileList, Never> {
        let key = key(root, skipping)
        if let running = building[key] { return running }
        // Runs on this actor, so the new list is stored before anyone awaiting the task sees it; git runs detached.
        let task = Task<FileList, Never> {
            let list = await Task.detached(priority: .utility) { FileList.load(root: root, skipping: skipping) }.value
            lists[key] = list
            building[key] = nil
            return list
        }
        building[key] = task
        return task
    }
}

/// Runs a command line tool and waits for it. For the palette's git calls, which need only Foundation.
enum Subprocess {
    struct Result {
        let status: Int32
        let output: Data
    }

    /// The tools' PATH: Homebrew and the user's own bin before the system's.
    static var environment: [String: String] {
        var environment = ProcessInfo.processInfo.environment
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        environment["PATH"] = ["\(home)/.local/bin", "/opt/homebrew/bin", "/usr/local/bin", environment["PATH"] ?? "/usr/bin:/bin"].joined(separator: ":")
        environment["GIT_TERMINAL_PROMPT"] = "0"
        // A reader must never take git's index lock from under Claude's own git commands.
        environment["GIT_OPTIONAL_LOCKS"] = "0"
        return environment
    }

    static func process(_ arguments: [String], in directory: URL) -> Process {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = arguments
        process.currentDirectoryURL = directory
        process.environment = environment
        process.standardInput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        return process
    }

    /// Blocks the calling thread: call it off the main thread.
    static func run(_ arguments: [String], in directory: URL) -> Result {
        let process = process(arguments, in: directory)
        let pipe = Pipe()
        process.standardOutput = pipe
        do { try process.run() } catch { return Result(status: -1, output: Data()) }
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return Result(status: process.terminationStatus, output: data)
    }
}
