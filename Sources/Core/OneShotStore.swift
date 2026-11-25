import Foundation

/// The on-disk form of the one-shot answer cache, `summaries-v2.json`, and the rules for what it keeps.
/// Keys come from `OneShot.key` (a hash of everything that decides an answer), so an input that changes simply
/// stops being asked for; such entries expire once nobody has read them for a while, and the file cannot grow forever.
enum OneShotStore {
    struct Entry: Codable, Equatable {
        var value: String
        /// "branches", "catch-up", "legacy" …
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

    /// Where an entry asked for by an old-style string key (`SummaryCache`) lives.
    static func legacyKey(_ key: String) -> String { OneShot.digest(["legacy", key]) }

    /// The first cache, `summaries.json`, was keyed by strings that the new code no longer builds. Pull request
    /// summaries are still asked for by those strings, so they move over under `legacyKey`. Branch and catch-up
    /// entries, and pull request overviews keyed by a per-launch `hashValue`, can never be read again and are dropped.
    static func migrated(version1 values: [String: String], now: Date) -> [String: Entry] {
        var moved: [String: Entry] = [:]
        for (key, value) in values where key.hasPrefix("pr:") {
            moved[legacyKey(key)] = Entry(value: value, job: "legacy", model: nil, costUSD: nil, createdAt: now, usedAt: now)
        }
        return moved
    }
}
