import Foundation

/// Every session on disk, one folder each:
///
///     <folder>/<id>/session.json     SessionRecord
///     <folder>/<id>/transcript.json  the transcript entries, as `Transcript.saved()` wrote them
///     <folder>/<id>/pictures/        picture bytes the transcript refers to, named by content (`PictureFile`)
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

    /// For sessions saved before costs were kept: what each one cost, summed from its transcript's turn footers
    /// (zero when they say nothing). Only records with no cost yet are read.
    func costsFromFooters(of records: [SessionRecord]) -> [String: Double] {
        var costs: [String: Double] = [:]
        for record in records where record.costUSD == nil && !record.isEmpty {
            costs[record.id] = SessionCost.fromFooters(transcript(record.id).flatMap(Transcript.decode) ?? [])
        }
        return costs
    }

    /// A picture the session's transcript refers to; nil for a name this app would not have made.
    func pictureURL(_ id: String, _ name: String) -> URL? {
        guard Self.isPlain(id), PictureFile.isPlain(name) else { return nil }
        return folder.appendingPathComponent(id).appendingPathComponent("pictures").appendingPathComponent(name)
    }

    // MARK: Writing

    /// Writes the pictures and the transcript (when given), and then the record. A picture already on disk is not
    /// written again: its name is its content.
    @discardableResult
    func save(_ record: SessionRecord, transcript: Data? = nil, pictures: [String: Data] = [:]) -> Bool {
        guard Self.isPlain(record.id) else { return false }
        do {
            try FileManager.default.createDirectory(at: folder.appendingPathComponent(record.id), withIntermediateDirectories: true)
            try writePictures(pictures, of: record.id)
            if let transcript { try transcript.write(to: file(record.id, "transcript.json"), options: .atomic) }
            try Self.encoder.encode(record).write(to: file(record.id, "session.json"), options: .atomic)
            return true
        } catch {
            return false
        }
    }

    /// Writes picture files the session does not have yet. Also used before a picture is opened, so the reader shows
    /// the same file the saved transcript will refer to.
    func writePictures(_ pictures: [String: Data], of id: String) throws {
        guard !pictures.isEmpty else { return }
        let manager = FileManager.default
        for (name, data) in pictures {
            guard let url = pictureURL(id, name) else { continue }
            if manager.fileExists(atPath: url.path) { continue }
            try manager.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try data.write(to: url, options: .atomic)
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
