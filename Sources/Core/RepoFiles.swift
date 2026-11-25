import Foundation

/// One line of a tracked file that matched a search.
struct SearchHit: Equatable {
    let path: String
    let line: Int
    let text: String
}

/// What the health checks can see of a repo. Everything here only reads: file names, file contents and git's own
/// answers about them. Nothing builds, tests or runs code from the repo.
protocol RepoFiles: AnyObject {
    /// Paths git tracks, relative to the repo root, with `/` separators.
    var tracked: [String] { get }
    /// The text of a file in the working tree; nil when it is missing, binary or larger than a megabyte.
    func read(_ path: String) -> String?
    /// A file or folder exists in the working tree.
    func exists(_ path: String) -> Bool
    /// Git would ignore this path (`git check-ignore`), including the user's global ignore file.
    func isIgnored(_ path: String) -> Bool
    /// Where a symbolic link points; nil when the path is not a link.
    func linkDestination(_ path: String) -> String?
    /// Tracked files stored with CRLF line endings in the index.
    var crlfFiles: [String] { get }
    /// `remote.origin.url`, if there is one.
    var remoteURL: String? { get }
    /// Lines of tracked text files matching any of the extended regular expressions. Nil when the search could not
    /// finish (it took too long, or git failed), so a check can say it could not tell.
    func search(_ patterns: [String]) -> [SearchHit]?
}

/// A repo on disk, read with plain file access and a few read-only git commands. Each git call is synchronous and
/// time-limited, so create and use it off the main thread. Git runs with optional locks and the file-system monitor
/// turned off, so a check never waits on, or starts, anything the repo's own configuration names.
final class GitRepoFiles: RepoFiles {
    let root: URL
    private(set) var tracked: [String] = []
    private var ignoredCache: [String: Bool] = [:]
    private var crlfCache: [String]?
    private var remoteCache: String??
    /// Seconds a content search may take before the check reports that it could not tell.
    var searchTimeout: TimeInterval = 10

    static let maxReadBytes = 1_000_000

    init(root: URL) {
        self.root = root
        let listing = Self.git(["ls-files", "-z"], in: root, timeout: 20)
        tracked = listing.status == 0 ? listing.output.split(separator: "\0").map(String.init) : []
    }

    func read(_ path: String) -> String? {
        let url = root.appendingPathComponent(path)
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: url.path),
              attributes[.type] as? FileAttributeType != .typeDirectory,
              (attributes[.size] as? Int ?? 0) <= Self.maxReadBytes,
              let data = try? Data(contentsOf: url)
        else { return nil }
        if data.prefix(8000).contains(0) { return nil } // binary
        return String(data: data, encoding: .utf8) ?? String(data: data, encoding: .isoLatin1)
    }

    func exists(_ path: String) -> Bool {
        FileManager.default.fileExists(atPath: root.appendingPathComponent(path).path)
    }

    func isIgnored(_ path: String) -> Bool {
        if let known = ignoredCache[path] { return known }
        let result = Self.git(["check-ignore", "-q", "--", path], in: root, timeout: 5).status == 0
        ignoredCache[path] = result
        return result
    }

    func linkDestination(_ path: String) -> String? {
        try? FileManager.default.destinationOfSymbolicLink(atPath: root.appendingPathComponent(path).path)
    }

    var crlfFiles: [String] {
        if let crlfCache { return crlfCache }
        // Each entry reads "i/crlf  w/crlf  attr/…\tpath".
        let listing = Self.git(["ls-files", "--eol", "-z"], in: root, timeout: 20)
        let found = listing.output.split(separator: "\0").compactMap { entry -> String? in
            guard entry.hasPrefix("i/crlf"), let tab = entry.firstIndex(of: "\t") else { return nil }
            return String(entry[entry.index(after: tab)...])
        }
        crlfCache = found
        return found
    }

    var remoteURL: String? {
        if let remoteCache { return remoteCache }
        let result = Self.git(["config", "--get", "remote.origin.url"], in: root, timeout: 5)
        let value = result.status == 0 ? result.output.trimmingCharacters(in: .whitespacesAndNewlines) : ""
        remoteCache = .some(value.isEmpty ? nil : value)
        return value.isEmpty ? nil : value
    }

    func search(_ patterns: [String]) -> [SearchHit]? {
        guard !patterns.isEmpty else { return [] }
        // -I skips binary files; -z separates "path\0line\0text"; exit 1 means no line matched.
        let arguments = ["grep", "-I", "-n", "-z", "-E", "--no-color"] + patterns.flatMap { ["-e", $0] } + ["--"]
        let result = Self.git(arguments, in: root, timeout: searchTimeout)
        if result.status == 1, !result.timedOut { return [] }
        guard result.status == 0 else { return nil }
        return result.output.split(separator: "\n").compactMap { line in
            let parts = line.split(separator: "\0", maxSplits: 2, omittingEmptySubsequences: false)
            guard parts.count == 3, let number = Int(parts[1]) else { return nil }
            return SearchHit(path: String(parts[0]), line: number, text: String(parts[2]))
        }
    }

    // MARK: Running git

    struct GitResult {
        let status: Int32
        let output: String
        let timedOut: Bool
    }

    /// Runs one read-only git command and waits for it, at most `timeout` seconds.
    static func git(_ arguments: [String], in directory: URL, timeout: TimeInterval) -> GitResult {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/git")
        process.arguments = ["--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "core.quotepath=false"] + arguments
        process.currentDirectoryURL = directory
        var environment = ProcessInfo.processInfo.environment
        environment["GIT_TERMINAL_PROMPT"] = "0"
        environment["GIT_OPTIONAL_LOCKS"] = "0"
        process.environment = environment
        let output = Pipe()
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        process.standardInput = FileHandle.nullDevice
        // `waitUntilExit` polls and adds tens of milliseconds to every call; a termination handler doesn't.
        let exited = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in exited.signal() }
        do { try process.run() } catch { return GitResult(status: -1, output: "", timedOut: false) }
        let lock = NSLock()
        var timedOut = false
        let timer = DispatchWorkItem {
            guard process.isRunning else { return }
            lock.lock(); timedOut = true; lock.unlock()
            process.terminate()
        }
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + timeout, execute: timer)
        let data = output.fileHandleForReading.readDataToEndOfFile() // returns when git exits or is stopped
        exited.wait()
        timer.cancel()
        lock.lock(); let late = timedOut; lock.unlock()
        return GitResult(status: late ? -2 : process.terminationStatus, output: String(decoding: data, as: UTF8.self), timedOut: late)
    }
}
