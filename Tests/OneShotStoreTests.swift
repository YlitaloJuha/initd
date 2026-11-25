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

    func testTheFirstCacheKeepsOnlyWhatCanStillBeAskedFor() {
        let version1 = [
            "branch:/ws/demo:origin/fix/cart-rounding@6067c6b": "Rounds each line.",
            "catchup:demo@abc:1": "One commit landed.",
            "pr-overview:-5693784146920252298": "Read #9 first.",
            "pr:owner/repo#9@1795579261.0": "Adds an icon.",
        ]
        let moved = OneShotStore.migrated(version1: version1, now: now)
        XCTAssertEqual(moved.count, 1)
        let kept = moved[OneShotStore.legacyKey("pr:owner/repo#9@1795579261.0")]
        XCTAssertEqual(kept?.value, "Adds an icon.")
        XCTAssertEqual(kept?.job, "legacy")
        XCTAssertEqual(kept?.usedAt, now, "moved entries start fresh, so they are not expired at once")
    }

    func testLegacyKeysAreStableAndApartFromContentKeys() {
        XCTAssertEqual(OneShotStore.legacyKey("pr:a#1@1.0"), OneShotStore.legacyKey("pr:a#1@1.0"))
        XCTAssertNotEqual(OneShotStore.legacyKey("pr:a#1@1.0"), OneShotStore.legacyKey("pr:a#1@2.0"))
        XCTAssertEqual(OneShotStore.legacyKey("x").count, 64)
    }
}
