import XCTest

/// Glim's drawings are data: every state is drawn, every drawing is a clean grid, every pixel is a known ink, and the
/// accent belongs to needs you alone.
final class GlimTests: XCTestCase {
    private var allDrawings: [Glim.Drawing] { Glim.State.allCases.flatMap(Glim.frames) + [Glim.icon, Glim.iconSmall] }

    func testEveryStateHasFramesOnTheSixteenGrid() {
        for state in Glim.State.allCases {
            let frames = Glim.frames(state)
            XCTAssertFalse(frames.isEmpty, "\(state) has no drawing")
            for frame in frames {
                XCTAssertEqual(frame.height, Glim.grid, "\(state) height")
                XCTAssertTrue(frame.rows.allSatisfy { $0.count == Glim.grid }, "\(state) has a row that is not \(Glim.grid) wide")
            }
        }
        XCTAssertEqual(Glim.frames(.working).count, 2, "the working loop is two frames")
        XCTAssertEqual(Glim.icon.width, Glim.grid)
    }

    func testEveryPixelIsAKnownInk() {
        let known = Set(Glim.Ink.allCases.map(\.rawValue) + ["."])
        for drawing in allDrawings {
            XCTAssertTrue(drawing.rows.allSatisfy { $0.count == drawing.width }, "ragged rows")
            for row in drawing.rows {
                for character in row { XCTAssertTrue(known.contains(character), "unknown ink \(character)") }
            }
        }
    }

    func testTheSmallIconFitsTheSixteenPixelShape() {
        // The 16 px icon's shape leaves 12 pixels; the drawing keeps a pixel clear on each side.
        XCTAssertLessThanOrEqual(Glim.iconSmall.width, 10)
        XCTAssertLessThanOrEqual(Glim.iconSmall.height, 10)
    }

    func testOnlyNeedsYouUsesTheAccent() {
        for state in Glim.State.allCases {
            XCTAssertEqual(Glim.usesAccent(state), state == .needsYou, "\(state)")
            let inks = Glim.frames(state).reduce(Set<Glim.Ink>()) { $0.union($1.inks) }
            if state != .needsYou { XCTAssertTrue(inks.isDisjoint(with: [.accent, .glow]), "\(state) has accent pixels") }
        }
        XCTAssertNotEqual(Glim.swatch(.fault), Swatch.accent)
        XCTAssertEqual(Glim.swatch(.accent), Swatch.accent)
    }

    func testStatesDifferInShapeNotOnlyColour() {
        // The menu bar is monochrome: each state must differ from the others in its template (alpha) pixels.
        func shape(_ drawing: Glim.Drawing) -> [String] {
            drawing.rows.map { String($0.map { Glim.Ink(rawValue: $0).map { $0.templateAlpha >= 0.9 ? "X" : "o" } ?? "." }) }
        }
        let shapes = Glim.State.allCases.map { shape(Glim.frames($0)[0]) }
        XCTAssertEqual(Set(shapes.map { $0.joined() }).count, shapes.count, "two states share a monochrome shape")
        XCTAssertNotEqual(shape(Glim.working1), shape(Glim.working2), "the working frames do not move")
    }

    func testStatesShareOneBoxSoNothingJumps() {
        let box = Glim.stateBox
        XCTAssertGreaterThan(box.width, 0)
        XCTAssertLessThanOrEqual(box.width, Glim.grid)
        XCTAssertLessThanOrEqual(box.height, Glim.grid)
        for drawing in Glim.State.allCases.flatMap(Glim.frames) {
            let own = Glim.box(of: [drawing])
            XCTAssertGreaterThanOrEqual(own.row, box.row)
            XCTAssertGreaterThanOrEqual(own.column, box.column)
            XCTAssertLessThanOrEqual(own.column + own.width, box.column + box.width)
            XCTAssertLessThanOrEqual(own.row + own.height, box.row + box.height)
        }
    }

    func testTheLoopIsCalm() {
        XCTAssertGreaterThanOrEqual(Glim.frameDuration, 0.5)
    }

    func testConversationStatesMap() {
        XCTAssertEqual(Glim.state(.idle), .quiet)
        XCTAssertEqual(Glim.state(.stopped), .quiet)
        XCTAssertEqual(Glim.state(.working("Reading")), .working)
        XCTAssertEqual(Glim.state(.waiting(.permission, "Wants to run ls")), .needsYou)
        XCTAssertEqual(Glim.state(.ready("Done")), .ready)
        XCTAssertEqual(Glim.state(.failed("API Error")), .failed)
    }

    func testAppStateIsTheMostUrgent() {
        XCTAssertEqual(Glim.appState([]), .quiet)
        XCTAssertEqual(Glim.appState([.idle, .stopped]), .quiet)
        XCTAssertEqual(Glim.appState([.ready("x"), .working(nil)]), .working)
        XCTAssertEqual(Glim.appState([.working(nil), .waiting(.question, "Asks: x"), .failed("y")]), .needsYou)
        XCTAssertEqual(Glim.appState([.failed("y"), .working(nil)]), .failed)
        XCTAssertEqual(Glim.appState([.ready("x"), .idle]), .ready)
    }
}
