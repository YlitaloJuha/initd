import XCTest

/// Which folders stay pinned at the top of the file tree as it scrolls.
final class StickyFoldersTests: XCTestCase {
    /// A tree as visible rows, by indentation:
    ///  0 src/            8 docs/
    ///  1   app/          9   guide.md
    ///  2     a.swift    10 README.md
    ///  3     b.swift
    ///  4     c.swift
    ///  5   core/
    ///  6     d.swift
    ///  7   main.swift
    private let outline: [(level: Int, folder: Bool)] = [
        (0, true), (1, true), (2, false), (2, false), (2, false), (1, true), (2, false), (1, false),
        (0, true), (1, false), (0, false),
    ]

    private func layout(_ top: Double, max: Int = 5) -> StickyFolders.Layout {
        let rows = outline.map { TreeRow(level: $0.level, isFolder: $0.folder, isExpanded: $0.folder) }
        let parents: [Int?] = rows.indices.map { index in
            let level = rows[index].level
            guard level > 0 else { return nil }
            return (0..<index).last { rows[$0].level == level - 1 }
        }
        return StickyFolders.layout(top: top, count: rows.count, maxRows: max, row: { rows[$0] }, parent: { parents[$0] }, end: { index in
            StickyFolders.end(of: index, count: rows.count, row: { rows[$0] })
        })
    }

    func testNothingIsPinnedAtTheTop() {
        XCTAssertEqual(layout(0).rows, [])
    }

    func testAFolderScrolledHalfOutIsPinned() {
        // src is half out; app, half under src's pinned row, is pinned below it.
        XCTAssertEqual(layout(0.5).rows, [0, 1])
    }

    func testNestedFoldersPinOutermostFirst() {
        // Scrolled to b.swift: src and app hold it.
        XCTAssertEqual(layout(2.0), StickyFolders.Layout(rows: [0, 1], push: 0))
    }

    func testARowExactlyInItsSlotIsNotPinnedAgain() {
        // core sits exactly in the second slot, so only src is pinned above it.
        XCTAssertEqual(layout(4).rows, [0])
    }

    func testTheInnerFolderIsPushedUpAsItsLastRowLeaves() {
        // Slot 1's edge is at 4.5, half through c.swift, app's last row: app is pushed up by half a row.
        XCTAssertEqual(layout(3.5), StickyFolders.Layout(rows: [0, 1], push: 0.5))
    }

    func testOnlyTheOuterFolderAfterTheInnerOneEnds() {
        // Slot 1's edge is at 7: main.swift belongs to src directly.
        XCTAssertEqual(layout(6).rows, [0])
    }

    func testTheNextTopLevelFolderTakesOver() {
        // src's last row is 7; at 7.5 it is pushed up, at 8.5 docs is pinned.
        XCTAssertEqual(layout(7.5), StickyFolders.Layout(rows: [0], push: 0.5))
        XCTAssertEqual(layout(8.5).rows, [8])
    }

    func testFilesAtTheTopLevelPinNothing() {
        XCTAssertEqual(layout(10).rows, [])
    }

    func testTheLimitCapsHowManyArePinned() {
        XCTAssertEqual(layout(2.0, max: 1).rows, [0])
        XCTAssertEqual(layout(2.0, max: 0).rows, [])
    }

    func testClosedFoldersAreNeverPinned() {
        let rows = [TreeRow(level: 0, isFolder: true, isExpanded: false), TreeRow(level: 0, isFolder: false, isExpanded: false)]
        let result = StickyFolders.layout(top: 0.5, count: 2, maxRows: 3, row: { rows[$0] }, parent: { _ in nil }, end: { $0 })
        XCTAssertEqual(result.rows, [])
    }

    func testEndOfAFolderIsItsLastDescendant() {
        let rows = outline.map { TreeRow(level: $0.level, isFolder: $0.folder, isExpanded: $0.folder) }
        XCTAssertEqual(StickyFolders.end(of: 0, count: rows.count, row: { rows[$0] }), 7)
        XCTAssertEqual(StickyFolders.end(of: 1, count: rows.count, row: { rows[$0] }), 4)
        XCTAssertEqual(StickyFolders.end(of: 9, count: rows.count, row: { rows[$0] }), 9)
    }

    func testClickingAPinnedFolderPutsItInItsSlot() {
        XCTAssertEqual(StickyFolders.scrollTarget(row: 5, slot: 1), 4)
        XCTAssertEqual(layout(StickyFolders.scrollTarget(row: 5, slot: 1)).rows, [0])
        XCTAssertEqual(StickyFolders.scrollTarget(row: 0, slot: 0), 0)
    }
}
