import Foundation

/// One line of text found in a repo.
struct GrepHit: Equatable {
    /// Relative to the repo.
    let path: String
    /// 1-based.
    let line: Int
    let text: String
}

/// ⌘K's `#text` mode: `git grep` for a fixed string in the repo's tracked and untracked files (what .gitignore hides
/// stays hidden, as do the skipped folders), streamed as it is found and stopped as soon as the text changes.
enum GitGrep {
    /// Matches shown at most; the search stops there.
    static let limit = 200
    /// Matches per file at most, so one huge file cannot fill the list.
    static let perFile = 20
    /// Shorter text is not searched: one letter matches nearly every line.
    static let minimumLength = 2

    enum Event: Equatable {
        case hits([GrepHit])
        /// The limit was reached and the search stopped.
        case limitReached
        case failed
    }

    /// Lower-case text searches without regard to case; text with a capital letter searches exactly ("smart case").
    static func ignoresCase(_ text: String) -> Bool {
        !text.contains { $0.isUppercase }
    }

    static func arguments(for text: String, skipping: Set<String>) -> [String] {
        var arguments = ["git", "-c", "core.quotepath=off", "grep", "-n", "-z", "-I", "-F", "--untracked", "--no-color", "--full-name",
                         "--max-count=\(perFile)"]
        if ignoresCase(text) { arguments.append("-i") }
        arguments += ["-e", text, "--", "."]
        for name in skipping.sorted() {
            arguments += [":(exclude,glob)**/\(name)", ":(exclude,glob)**/\(name)/**"]
        }
        return arguments
    }

    /// One output record: "path NUL line NUL text".
    static func parse<Bytes: Collection>(_ record: Bytes) -> GrepHit? where Bytes.Element == UInt8 {
        let parts = record.split(separator: 0, maxSplits: 2, omittingEmptySubsequences: false)
        guard parts.count == 3, let line = Int(String(decoding: parts[1], as: UTF8.self)) else { return nil }
        return GrepHit(path: String(decoding: parts[0], as: UTF8.self), line: line, text: String(decoding: parts[2], as: UTF8.self))
    }

    /// Searches in the background and yields what it finds in batches. Cancelling the task that reads the stream
    /// (or dropping the stream) stops git at once.
    static func search(_ text: String, in root: URL, skipping: Set<String>, limit: Int = GitGrep.limit) -> AsyncStream<Event> {
        stream(arguments(for: text, skipping: skipping), in: root, limit: limit)
    }

    /// Runs a `git grep -n -z` (Find in Files builds its own arguments) and yields its lines in batches, as `search`.
    static func stream(_ arguments: [String], in root: URL, limit: Int) -> AsyncStream<Event> {
        AsyncStream { continuation in
            let process = Subprocess.process(arguments, in: root)
            let pipe = Pipe()
            process.standardOutput = pipe
            let stopped = Flag()
            continuation.onTermination = { _ in
                stopped.set()
                if process.isRunning { process.terminate() }
            }
            DispatchQueue.global(qos: .userInitiated).async {
                do { try process.run() } catch {
                    continuation.yield(.failed)
                    continuation.finish()
                    return
                }
                let handle = pipe.fileHandleForReading
                var pending = Data()
                var count = 0
                var limited = false
                while !stopped.isSet {
                    let chunk = handle.availableData
                    if chunk.isEmpty { break }
                    pending.append(chunk)
                    var hits: [GrepHit] = []
                    var start = pending.startIndex
                    while let newline = pending[start...].firstIndex(of: 10) {
                        if let hit = parse(pending[start..<newline]), count < limit {
                            hits.append(hit)
                            count += 1
                        }
                        start = pending.index(after: newline)
                    }
                    pending.removeSubrange(pending.startIndex..<start)
                    if !hits.isEmpty { continuation.yield(.hits(hits)) }
                    if count >= limit {
                        limited = true
                        process.terminate()
                        break
                    }
                }
                process.waitUntilExit()
                if limited {
                    continuation.yield(.limitReached)
                } else if !stopped.isSet, process.terminationReason == .exit, process.terminationStatus > 1 {
                    continuation.yield(.failed) // 1 only means "no matches"
                }
                continuation.finish()
            }
        }
    }

    /// The files a `git grep -l -z` lists, every one with no limit (Replace All). Nil when git failed; empty when
    /// nothing matched. Blocks: call it off the main thread.
    static func files(_ arguments: [String], in root: URL) -> [String]? {
        let result = Subprocess.run(arguments, in: root)
        guard result.status == 0 || result.status == 1 else { return nil } // 1 only means "no matches"
        return result.output.split(separator: 0).map { String(decoding: $0, as: UTF8.self) }
    }

    /// The line as shown in a row: leading space trimmed, at most `width` characters, the match kept in view. Returns
    /// the UTF-8 offsets of the matched text in the excerpt, for highlighting.
    static func excerpt(_ line: String, matching text: String, width: Int = 120) -> (text: String, positions: [Int]) {
        var shown = String(line.drop { $0 == " " || $0 == "\t" })
        let options: String.CompareOptions = ignoresCase(text) ? [.caseInsensitive] : []
        if let found = shown.range(of: text, options: options) {
            let before = shown.distance(from: shown.startIndex, to: found.lowerBound)
            let keep = width / 4
            if before + text.count > width - 1, before > keep {
                shown = "…" + String(shown.dropFirst(before - keep))
            }
        }
        if shown.count > width { shown = String(shown.prefix(width - 1)) + "…" }
        guard let found = shown.range(of: text, options: options) else { return (shown, []) }
        let start = shown.utf8.distance(from: shown.utf8.startIndex, to: found.lowerBound)
        let length = shown[found].utf8.count
        return (shown, Array(start..<start + length))
    }
}

/// A flag one thread sets and another reads.
private final class Flag: @unchecked Sendable {
    private let lock = NSLock()
    private var value = false

    var isSet: Bool { lock.withLock { value } }
    func set() { lock.withLock { value = true } }
}
