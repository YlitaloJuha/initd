import XCTest

/// Glim's drawings are data: every state is drawn, every drawing is a clean grid, every pixel is a known ink, and the
/// accent belongs to needs you alone.
final class GlimTests: XCTestCase {
    private var actionDrawings: [Glim.Drawing] { Glim.Action.allCases.flatMap { Glim.loop($0).map(\.drawing) } + Glim.hop.map(\.drawing) }
    private var allDrawings: [Glim.Drawing] { Glim.State.allCases.flatMap(Glim.frames) + actionDrawings + [Glim.icon, Glim.iconSmall] }

    // MARK: Actions

    func testEveryActionLoopMovesOnTheSixteenGrid() {
        for action in Glim.Action.allCases {
            let loop = Glim.loop(action)
            XCTAssertGreaterThanOrEqual(Set(loop.map(\.drawing)).count, 2, "\(action) does not move")
            XCTAssertTrue(loop.allSatisfy { $0.ticks > 0 }, "\(action) has a step with no time")
            for step in loop {
                XCTAssertEqual(step.drawing.height, Glim.grid, "\(action) height")
                XCTAssertTrue(step.drawing.rows.allSatisfy { $0.count == Glim.grid }, "\(action) has a row that is not \(Glim.grid) wide")
            }
        }
    }

    func testActionsLookDifferentFromEachOther() {
        let firsts = Glim.Action.allCases.map { Glim.loop($0)[0].drawing.rows.joined() }
        XCTAssertEqual(Set(firsts).count, firsts.count, "two actions start on the same drawing")
    }

    func testOnlyWaitingUsesTheAccent() {
        for action in Glim.Action.allCases {
            let inks = Glim.loop(action).reduce(Set<Glim.Ink>()) { $0.union($1.drawing.inks) }
            XCTAssertEqual(inks.contains(.accent), action == .waiting, "\(action)")
        }
        XCTAssertTrue(Glim.hop.allSatisfy { $0.drawing.inks.isDisjoint(with: [.accent, .glow]) }, "the hop has accent pixels")
    }

    func testActionsAndTheHopStayInsideTheStatesBox() {
        XCTAssertEqual(Glim.stateBox, Glim.box(of: Glim.State.allCases.flatMap(Glim.frames)), "an action drawing widened the box")
    }

    func testLoopsCycleAndTheHopEndsReady() {
        let reading = Glim.loop(.reading)
        XCTAssertEqual(Glim.drawing(in: reading, at: 0), Glim.readingLeft)
        XCTAssertEqual(Glim.drawing(in: reading, at: 4), Glim.readingRight)
        XCTAssertEqual(Glim.drawing(in: reading, at: 8), Glim.readingLeft, "round again")
        XCTAssertEqual(Glim.drawing(once: Glim.hop, at: 0), Glim.hopUp)
        XCTAssertEqual(Glim.drawing(once: Glim.hop, at: 1_000), Glim.ready, "the hop holds its last drawing")
        XCTAssertEqual(Glim.length(of: Glim.hop), 7)
    }

    func testToolsMapToActions() {
        XCTAssertEqual(Glim.Action.of(tool: "Read"), .reading)
        XCTAssertEqual(Glim.Action.of(tool: "Grep"), .reading)
        XCTAssertEqual(Glim.Action.of(tool: "Edit"), .writing)
        XCTAssertEqual(Glim.Action.of(tool: "Write"), .writing)
        XCTAssertEqual(Glim.Action.of(tool: "Bash"), .running)
        XCTAssertEqual(Glim.Action.of(tool: "mcp__github__create_issue"), .running)
        XCTAssertEqual(Glim.Action.of(tool: "AskUserQuestion"), .waiting)
    }

    // MARK: States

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
