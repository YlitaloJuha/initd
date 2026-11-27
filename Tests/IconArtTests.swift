import XCTest

/// The app's own icons: every one parses, has something to draw, and keeps its strokes inside the 16-point box.
final class IconArtTests: XCTestCase {
    func testEveryIconParsesAndStaysInItsBox() throws {
        let half = IconArt.stroke / 2
        for name in IconArt.Name.allCases {
            let parts = IconArt.parts(name)
            XCTAssertFalse(parts.isEmpty, "\(name) draws nothing")
            for part in parts {
                if case .path(let d) = part.shape {
                    let segments = try XCTUnwrap(IconArt.segments(d), "\(name): \(d) does not parse")
                    XCTAssertEqual(segments.first.map { if case .move = $0 { return true } else { return false } }, true, "\(name) starts with M")
                }
                // A stroke reaches half its width past its line; a fill only to its edge.
                let margin = part.filled ? 0 : half
                for (x, y) in IconArt.points(part) {
                    XCTAssert((margin...IconArt.grid - margin).contains(x), "\(name): x \(x) leaves the box")
                    XCTAssert((margin...IconArt.grid - margin).contains(y), "\(name): y \(y) leaves the box")
                }
            }
        }
    }

    func testThePathSubset() {
        XCTAssertEqual(IconArt.segments("M1 2 H5 V6 L7 8 C1 2 3 4 5 6 Z"),
                       [.move(1, 2), .line(5, 2), .line(5, 6), .line(7, 8), .curve(1, 2, 3, 4, 5, 6), .close])
        XCTAssertEqual(IconArt.segments("M1 1 2 2"), [.move(1, 1), .line(2, 2)], "points after M are lines")
        XCTAssertNil(IconArt.segments("M1 1 A2 2 0 0 1 3 3"), "arcs are outside the subset")
        XCTAssertNil(IconArt.segments("M1"))
    }

    func testEverySymbolNamedHasAnIcon() {
        for (symbol, name) in IconArt.symbols {
            XCTAssertFalse(IconArt.parts(name).isEmpty, "\(symbol)")
        }
        XCTAssertEqual(IconArt.symbols["arrow.triangle.pull"], .pullRequest)
    }
}
