import Foundation

/// Every session on disk, one folder each:
///
///     <folder>/<id>/session.json     SessionRecord
///     <folder>/<id>/transcript.json  the transcript entries, as `Transcript.encoded()` wrote them
///     <folder>/<id>/prompt           the prompt record it last ran with (for the house-rules note), if any
///
/// A session with nothing sent is a draft and has no folder. The record is written last, so a half-written session
/// is never listed.
struct SessionStore {
    let folder: URL

    /// Put-aside sessions kept per repo; the oldest go first.
    static let archivedLimit = ConversationArchive.limit
    /// Put-aside sessions unused for longer than this are deleted. Claude Code keeps its own logs for 30 days, so by
    /// then one could only be read.
    static let archivedMaxAge = ConversationArchive.maxAge

    // MARK: Reading

    /// Every session with a readable record, in no particular order.
    func list() -> [SessionRecord] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return names.compactMap { name in
            guard !name.hasPrefix(".") else { return nil }
            return record(name)
        }
    }

    func record(_ id: String) -> SessionRecord? {
        guard Self.isPlain(id) else { return nil }
        return (try? Data(contentsOf: file(id, "session.json"))).flatMap { try? Self.decoder.decode(SessionRecord.self, from: $0) }
    }

    func transcript(_ id: String) -> Data? {
        guard Self.isPlain(id) else { return nil }
        return try? Data(contentsOf: file(id, "transcript.json"))
    }

    /// Where the session's prompt record lives (written by `PromptLedger`).
    func promptURL(_ id: String) -> URL { file(id, "prompt") }

    // MARK: Writing

    /// Writes the transcript (when given) and then the record.
    @discardableResult
    func save(_ record: SessionRecord, transcript: Data? = nil) -> Bool {
        guard Self.isPlain(record.id) else { return false }
        do {
            try FileManager.default.createDirectory(at: folder.appendingPathComponent(record.id), withIntermediateDirectories: true)
            if let transcript { try transcript.write(to: file(record.id, "transcript.json"), options: .atomic) }
            try Self.encoder.encode(record).write(to: file(record.id, "session.json"), options: .atomic)
            return true
        } catch {
            return false
        }
    }

    func remove(_ id: String) {
        guard Self.isPlain(id) else { return }
        try? FileManager.default.removeItem(at: folder.appendingPathComponent(id))
    }

    /// Deletes put-aside sessions past the limits. Returns the ids it deleted.
    @discardableResult
    func prune(now: Date = Date()) -> [String] {
        let doomed = Self.toPrune(list(), now: now)
        doomed.forEach(remove)
        return doomed
    }

    /// Which sessions to delete: put-aside ones unused for longer than `maxAge`, then per repo the oldest beyond
    /// `limit`. Sessions in use are never pruned.
    static func toPrune(_ records: [SessionRecord], now: Date, limit: Int = archivedLimit, maxAge: TimeInterval = archivedMaxAge) -> [String] {
        let archived = records.filter(\.archived)
        return Dictionary(grouping: archived, by: \.repo).values.flatMap { group in
            group.sorted(by: SessionOrder.newestFirst).enumerated().compactMap { index, record in
                index >= limit || now.timeIntervalSince(record.lastUsed) > maxAge ? record.id : nil
            }
        }
        .sorted()
    }

    // MARK: Files

    func file(_ id: String, _ name: String) -> URL {
        folder.appendingPathComponent(id).appendingPathComponent(name)
    }

    /// Ids name folders: nothing that could climb out of the store.
    static func isPlain(_ id: String) -> Bool {
        !id.isEmpty && !id.hasPrefix(".") && id.allSatisfy { $0.isLetter || $0.isNumber || $0 == "-" }
    }

    static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.sortedKeys, .prettyPrinted]
        return encoder
    }()

    static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }()
}
