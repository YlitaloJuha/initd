import Foundation

/// The on-disk form of the one-shot answer cache, `summaries-v2.json`, and the rules for what it keeps.
/// Keys come from `OneShot.key` (a hash of everything that decides an answer), so an input that changes simply
/// stops being asked for; such entries expire once nobody has read them for a while, and the file cannot grow forever.
enum OneShotStore {
    struct Entry: Codable, Equatable {
        var value: String
        /// "branches", "catch-up", "pull-requests" …
        var job: String
        /// The model that answered, from the CLI's own report.
        var model: String?
        /// This answer's share of the call that made it.
        var costUSD: Double?
        var createdAt: Date
        var usedAt: Date
    }

    private struct Contents: Codable {
        var version: Int
        var entries: [String: Entry]
    }

    static let fileName = "summaries-v2.json"
    static let version1FileName = "summaries.json"
    static let unusedLifetime: TimeInterval = 60 * 24 * 3600
    static let maximumEntries = 4000
    /// A read records the use only when the last record is older than this, so reading does not rewrite the file.
    static let useResolution: TimeInterval = 24 * 3600

    static func decode(_ data: Data) -> [String: Entry]? {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        guard let contents = try? decoder.decode(Contents.self, from: data), contents.version == 2 else { return nil }
        return contents.entries
    }

    static func encode(_ entries: [String: Entry]) -> Data? {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.sortedKeys]
        return try? encoder.encode(Contents(version: 2, entries: entries))
    }

    /// Drops entries nobody has read for `unusedLifetime`, then the least recently used beyond `maximum`.
    static func pruned(_ entries: [String: Entry], now: Date, maximum: Int = maximumEntries) -> [String: Entry] {
        let kept = entries.filter { now.timeIntervalSince($0.value.usedAt) < unusedLifetime }
        guard kept.count > maximum else { return kept }
        let newest = kept.sorted { ($0.value.usedAt, $0.key) > ($1.value.usedAt, $1.key) }.prefix(maximum)
        return Dictionary(uniqueKeysWithValues: newest.map { ($0.key, $0.value) })
    }
}
