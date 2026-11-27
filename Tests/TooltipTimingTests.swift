import XCTest

/// The tooltip rules: wind up when cold, a short dwell while warm, warm a moment after one goes, cold at once on a
/// click, key or scroll.
final class TooltipTimingTests: XCTestCase {
    typealias T = TooltipTiming

    func testColdWaitsTheWholeWindUp() {
        let timing = T()
        XCTAssertFalse(timing.isWarm(at: 0))
        XCTAssertEqual(timing.delay(at: 0), T.windUp)
    }

    func testWhileOneShowsTheNextOnlyDwells() {
        var timing = T()
        timing.shown()
        XCTAssertTrue(timing.isWarm(at: 100), "showing is warm however long it has shown")
        XCTAssertEqual(timing.delay(at: 100), T.dwell)
    }

    func testWarmForAMomentAfterOneGoesThenCold() {
        var timing = T()
        timing.shown()
        timing.hidden(at: 10)
        XCTAssertFalse(timing.isShowing)
        XCTAssertEqual(timing.delay(at: 10), T.dwell)
        XCTAssertEqual(timing.delay(at: 10 + T.warmFor - 0.01), T.dwell)
        XCTAssertEqual(timing.delay(at: 10 + T.warmFor), T.windUp, "normal navigation lets it go cold")
        XCTAssertEqual(timing.delay(at: 20), T.windUp)
    }

    func testHidingWithNothingShownDoesNotWarm() {
        var timing = T()
        timing.hidden(at: 5) // a waiting tooltip dropped: nothing was shown
        XCTAssertEqual(timing.delay(at: 5), T.windUp)
    }

    func testAClickKeyOrScrollIsColdAtOnce() {
        var timing = T()
        timing.shown()
        timing.relax()
        XCTAssertEqual(timing.delay(at: 0), T.windUp)
        timing.shown()
        timing.hidden(at: 3)
        timing.relax()
        XCTAssertEqual(timing.delay(at: 3.05), T.windUp, "a click right after a tooltip goes is not warm")
    }

    func testShowingAgainEndsTheWarmCountdown() {
        var timing = T()
        timing.shown()
        timing.hidden(at: 1)
        timing.shown()
        XCTAssertNil(timing.warmUntil)
        XCTAssertTrue(timing.isWarm(at: 99))
    }

    /// Moving along a row of buttons: each leave lingers, the next shows after the dwell, so the tooltip swaps
    /// without going off. Pausing off the buttons for longer than linger and warm lets it go cold.
    func testAlongARowOfButtons() {
        var timing = T()
        timing.shown() // the first button, after the wind-up
        // Leave it, reach the next within the linger: still showing, so only the dwell.
        XCTAssertEqual(timing.delay(at: 2.05), T.dwell)
        timing.shown() // the next button's tooltip takes over the lingering one
        // Leave, nothing next: the linger ends and it hides.
        timing.hidden(at: 3 + T.linger)
        XCTAssertEqual(timing.delay(at: 3 + T.linger + 0.2), T.dwell, "a short gap is still warm")
        XCTAssertEqual(timing.delay(at: 3 + T.linger + T.warmFor + 0.01), T.windUp, "a longer one is cold")
    }

    func testTheValuesFitTogether() {
        XCTAssertLessThan(T.dwell, T.windUp, "warm must be quicker than cold")
        XCTAssertLessThan(T.linger, T.warmFor, "a lingering tooltip goes while it is still warm")
        XCTAssertGreaterThanOrEqual(T.windUp, 0.4, "passing over a control must not show its tooltip")
        XCTAssertGreaterThanOrEqual(T.dwell, 0.05, "a pointer sweeping across controls must not stop on each")
    }
}
