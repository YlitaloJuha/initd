import XCTest

/// The one-shot answer cache on disk: its format, what expires, and how the first cache moves over.
final class OneShotStoreTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)
    private let day: TimeInterval = 24 * 3600

    private func entry(_ value: String, usedDaysAgo days: Double) -> OneShotStore.Entry {
        OneShotStore.Entry(value: value, job: "branches", model: "claude-haiku-5-5", costUSD: 0.0002, createdAt: now - 90 * day, usedAt: now - days * day)
    }

    func testEntriesNobodyReadsExpire() {
        let entries = ["fresh": entry("a", usedDaysAgo: 1), "old but read": entry("b", usedDaysAgo: 59), "unread": entry("c", usedDaysAgo: 61)]
        XCTAssertEqual(Set(OneShotStore.pruned(entries, now: now).keys), ["fresh", "old but read"])
    }

    func testTheFileHasACeilingThatKeepsTheMostRecentlyUsed() {
        let entries = ["a": entry("a", usedDaysAgo: 3), "b": entry("b", usedDaysAgo: 1), "c": entry("c", usedDaysAgo: 2)]
        XCTAssertEqual(Set(OneShotStore.pruned(entries, now: now, maximum: 2).keys), ["b", "c"])
    }

    func testEncodeAndDecodeRoundTrip() throws {
        let entries = ["k": entry("Rounds each line.", usedDaysAgo: 0)]
        let data = try XCTUnwrap(OneShotStore.encode(entries))
        XCTAssertTrue(String(decoding: data, as: UTF8.self).hasPrefix(#"{"entries":{"k":{"costUSD":0.0002,"createdAt":""#))
        XCTAssertEqual(OneShotStore.decode(data), entries)
        XCTAssertNil(OneShotStore.decode(Data(#"{"branch:x":"old format"}"#.utf8)), "the first cache's format is not read as this one")
    }
}
