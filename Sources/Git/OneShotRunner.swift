import Foundation

/// Runs one-shot model calls (see `OneShot` for the flags). It never runs the same call twice at once, and after a
/// failure it waits ten minutes before asking the same thing again, so opening a menu repeatedly cannot cause a
/// storm of calls. Every call it makes is written to `oneshot/calls.log`.
@MainActor
enum OneShotRunner {
    private static var inFlight: [String: Task<Result<OneShot.Reply, OneShot.Failure>, Never>] = [:]
    private static var failedAt: [String: Date] = [:]
    static let backOff: TimeInterval = 600

    static func run(_ request: OneShotRequest) async -> Result<OneShot.Reply, OneShot.Failure> {
        let key = request.key
        if let running = inFlight[key] { return await running.value }
        if let failed = failedAt[key], Date().timeIntervalSince(failed) < backOff { return .failure(.failed("waiting after an earlier failure")) }
        let task = Task.detached(priority: .utility) { await execute(request) }
        inFlight[key] = task
        let result = await task.value
        inFlight[key] = nil
        if case .failure = result { failedAt[key] = Date() } else { failedAt[key] = nil }
        return result
    }

    /// True for a while after an item was asked for and not answered, so it is not asked for again at once.
    static func recentlyFailed(_ key: String) -> Bool {
        failedAt[key].map { Date().timeIntervalSince($0) < backOff } ?? false
    }

    static func markFailed(_ key: String) { failedAt[key] = Date() }

    /// The answer to a request: from the cache when this exact request was answered before, else from one call.
    /// For one-answer jobs; jobs with several items cache each item on its own (see `BranchController.summarise`).
    static func object(for request: OneShotRequest) async -> [String: Any]? {
        let key = request.key
        if let cached = OneShotCache.shared.value(for: key), let data = cached.data(using: .utf8),
           let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            return object
        }
        guard case .success(let reply) = await run(request),
              let data = try? JSONSerialization.data(withJSONObject: reply.object, options: [.sortedKeys])
        else { return nil }
        OneShotCache.shared.set(String(decoding: data, as: UTF8.self), for: key, job: request.job, model: reply.model, costUSD: reply.costUSD)
        return reply.object
    }

    // MARK: The process

    /// An empty folder of its own, so nothing in the working folder can reach the call.
    nonisolated static let folder: URL = {
        let folder = AppSupport.folder.appendingPathComponent("oneshot")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }()

    nonisolated private static func execute(_ request: OneShotRequest) async -> Result<OneShot.Reply, OneShot.Failure> {
        // The same binary the conversations use: a GUI app does not inherit the shell's PATH.
        guard let claude = ClaudeSession.locate() else { return .failure(.couldNotRun("Could not find the claude CLI.")) }
        var environment = ClaudeSession.environment
        for name in OneShot.overridingEnvironment { environment[name] = nil }
        let started = Date()

        let result: Result<OneShot.Reply, OneShot.Failure> = await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .utility).async {
                let process = Process()
                let stdin = Pipe(), stdout = Pipe(), stderr = Pipe()
                process.executableURL = claude
                process.arguments = request.arguments
                process.currentDirectoryURL = folder
                process.environment = environment
                process.standardInput = stdin
                process.standardOutput = stdout
                process.standardError = stderr
                // A write to a process that already exited must fail quietly, not kill the app with SIGPIPE.
                _ = fcntl(stdin.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1)
                do { try process.run() } catch {
                    continuation.resume(returning: .failure(.couldNotRun(error.localizedDescription)))
                    return
                }
                let timedOut = TimeoutFlag()
                DispatchQueue.global().asyncAfter(deadline: .now() + OneShot.timeout) {
                    if process.isRunning {
                        timedOut.set()
                        process.terminate()
                    }
                }
                DispatchQueue.global().async {
                    try? stdin.fileHandleForWriting.write(contentsOf: Data(request.prompt.utf8))
                    try? stdin.fileHandleForWriting.close()
                }
                let group = DispatchGroup()
                group.enter()
                DispatchQueue.global().async {
                    _ = stderr.fileHandleForReading.readDataToEndOfFile()
                    group.leave()
                }
                let output = stdout.fileHandleForReading.readDataToEndOfFile()
                group.wait()
                process.waitUntilExit()
                continuation.resume(returning: timedOut.isSet ? .failure(.timedOut) : OneShot.parse(output))
            }
        }
        CallLog.append(request: request, result: result, seconds: Date().timeIntervalSince(started))
        return result
    }
}

private final class TimeoutFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var value = false
    func set() { lock.lock(); value = true; lock.unlock() }
    var isSet: Bool { lock.lock(); defer { lock.unlock() }; return value }
}

/// One line per model call actually made: when, which job, how it went, what it cost. Kept short.
private enum CallLog {
    static let url = OneShotRunner.folder.appendingPathComponent("calls.log")
    private static let queue = DispatchQueue(label: "initd.oneshot.log")

    static func append(request: OneShotRequest, result: Result<OneShot.Reply, OneShot.Failure>, seconds: TimeInterval) {
        let outcome: String
        switch result {
        case .success(let reply): outcome = "ok model=\(reply.model ?? "?") cost=\(reply.costUSD.map { String(format: "%.5f", $0) } ?? "?")"
        case .failure(let failure): outcome = "failed \(failure)"
        }
        let line = "\(ISO8601DateFormatter().string(from: Date())) job=\(request.job) key=\(request.key.prefix(12)) \(outcome) seconds=\(String(format: "%.1f", seconds))\n"
        queue.async {
            var text = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
            text += line
            let lines = text.split(separator: "\n", omittingEmptySubsequences: true)
            if lines.count > 500 { text = lines.suffix(250).joined(separator: "\n") + "\n" }
            try? text.write(to: url, atomically: true, encoding: .utf8)
        }
    }
}

/// Answers of one-shot calls, keyed by `OneShot.key` (a hash of everything that decides the answer), in
/// `summaries-v2.json`. An entry nobody has read for 60 days is dropped, since a key that is no longer asked for
/// is never asked for again.
final class OneShotCache: @unchecked Sendable {
    static let shared = OneShotCache()

    struct Entry: Codable {
        var value: String
        var job: String
        var model: String?
        var costUSD: Double?
        var createdAt: Date
        var usedAt: Date
    }

    private struct Contents: Codable {
        var version: Int
        var entries: [String: Entry]
    }

    static let unusedLifetime: TimeInterval = 60 * 24 * 3600
    static let maximumEntries = 4000

    private let url: URL
    private let lock = NSLock()
    private var entries: [String: Entry]
    private let queue = DispatchQueue(label: "initd.oneshot.cache")
    private var writeScheduled = false

    private init() {
        let folder = AppSupport.folder
        url = folder.appendingPathComponent("summaries-v2.json")
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let loaded = (try? decoder.decode(Contents.self, from: Data(contentsOf: url)))?.entries ?? [:]
        let (kept, pruned) = Self.pruned(loaded, now: Date())
        let migrated = Self.migrateVersion1(in: folder)
        entries = kept.merging(migrated) { current, _ in current }
        if pruned || !migrated.isEmpty { scheduleWrite() }
    }

    func value(for key: String) -> String? {
        lock.lock()
        defer { lock.unlock() }
        guard var entry = entries[key] else { return nil }
        // Note the use at most once a day, so reading does not rewrite the file every time.
        if Date().timeIntervalSince(entry.usedAt) > 24 * 3600 {
            entry.usedAt = Date()
            entries[key] = entry
            scheduleWriteLocked()
        }
        return entry.value
    }

    /// `costUSD`: this answer's share of the call that made it.
    func set(_ value: String, for key: String, job: String, model: String? = nil, costUSD: Double? = nil) {
        let now = Date()
        lock.lock()
        entries[key] = Entry(value: value, job: job, model: model, costUSD: costUSD, createdAt: now, usedAt: now)
        scheduleWriteLocked()
        lock.unlock()
    }

    var count: Int {
        lock.lock()
        defer { lock.unlock() }
        return entries.count
    }

    private func scheduleWrite() {
        lock.lock()
        scheduleWriteLocked()
        lock.unlock()
    }

    /// Writes soon on a background queue; several changes in a row become one write.
    private func scheduleWriteLocked() {
        guard !writeScheduled else { return }
        writeScheduled = true
        queue.asyncAfter(deadline: .now() + 0.3) { [self] in
            lock.lock()
            writeScheduled = false
            let snapshot = Contents(version: 2, entries: entries)
            lock.unlock()
            let encoder = JSONEncoder()
            encoder.dateEncodingStrategy = .iso8601
            encoder.outputFormatting = [.sortedKeys]
            if let data = try? encoder.encode(snapshot) { try? data.write(to: url, options: .atomic) }
        }
    }

    static func pruned(_ entries: [String: Entry], now: Date) -> ([String: Entry], Bool) {
        var kept = entries.filter { now.timeIntervalSince($0.value.usedAt) < unusedLifetime }
        if kept.count > maximumEntries {
            let newest = kept.sorted { $0.value.usedAt > $1.value.usedAt }.prefix(maximumEntries)
            kept = Dictionary(uniqueKeysWithValues: newest.map { ($0.key, $0.value) })
        }
        return (kept, kept.count != entries.count)
    }

    /// The first cache, `summaries.json`, was keyed by strings that the new code never builds, so most of it could
    /// never be read again. Pull request summaries are still asked for by those strings (`SummaryCache`); they move
    /// over under hashed keys. Branch and catch-up entries, and overview keys built from a per-launch hash, are dead
    /// and are dropped. The old file is then removed so it cannot grow.
    private static func migrateVersion1(in folder: URL) -> [String: Entry] {
        let old = folder.appendingPathComponent("summaries.json")
        guard let data = try? Data(contentsOf: old) else { return [:] }
        let values = (try? JSONDecoder().decode([String: String].self, from: data)) ?? [:]
        let now = Date()
        var moved: [String: Entry] = [:]
        for (key, value) in values where key.hasPrefix("pr:") {
            moved[SummaryCache.key(key)] = Entry(value: value, job: "legacy", model: nil, costUSD: nil, createdAt: now, usedAt: now)
        }
        try? FileManager.default.removeItem(at: old)
        return moved
    }
}

/// The old string-keyed cache, kept for the pull request desk until it moves to `OneShotCache` with content keys.
/// Its entries live in `summaries-v2.json` under a hashed key, so the ones nobody reads expire like any other.
final class SummaryCache {
    static let shared = SummaryCache()

    static func key(_ legacy: String) -> String { OneShot.digest(["legacy", legacy]) }

    func value(for key: String) -> String? { OneShotCache.shared.value(for: Self.key(key)) }

    func set(_ value: String, for key: String) {
        OneShotCache.shared.set(value, for: Self.key(key), job: "legacy")
    }
}

/// The first one-shot entry points, kept so the pull request desk compiles unchanged. Both now run isolated, pinned
/// and schema-checked through `OneShotRunner`, and identical prompts are answered from the cache.
enum Summariser {
    static func text(_ prompt: String) async -> String? {
        await OneShotRunner.object(for: LegacyOneShot.textRequest(prompt)).flatMap(LegacyOneShot.text)
    }

    static func json(_ prompt: String) async -> [String: Any]? {
        guard let object = await OneShotRunner.object(for: LegacyOneShot.mapRequest(prompt)) else { return nil }
        let map = LegacyOneShot.map(object)
        return map.isEmpty ? nil : map
    }
}
