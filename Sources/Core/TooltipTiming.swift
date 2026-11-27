import Foundation

/// When our tooltips show (`Tooltips`, Sources/App/Tooltip.swift). Every wait counts from the pointer resting on a
/// control: each move restarts it, so a pointer that only passes over a control shows nothing. That includes the
/// icons that appear in a row as the pointer moves down a list, such as a section's "New session" button.
///
/// - Cold, a tooltip waits the whole wind-up (`windUp`).
/// - Warm (a tooltip shows, or one went less than `warmFor` ago), it waits only a short dwell, so moving along a row
///   of buttons swaps their tooltips without the wait.
/// - A shown tooltip stays `linger` after the pointer leaves, so crossing the gap to the next control does not
///   flicker; another control's tooltip takes its place when it shows.
/// - A click, a key or a scroll is the user getting on with something else: the tooltip goes and it is cold at once.
///
/// Times are seconds of system uptime, so the rules can be tested without a clock.
struct TooltipTiming: Equatable {
    /// The rest before the first tooltip: long enough that passing over a control shows nothing.
    static let windUp: TimeInterval = 0.5
    /// The rest before the next one while warm: enough to tell aiming from passing.
    static let dwell: TimeInterval = 0.08
    /// How long after a tooltip goes the next is still quick.
    static let warmFor: TimeInterval = 0.4
    /// How long a shown tooltip stays after the pointer leaves its control.
    static let linger: TimeInterval = 0.12

    /// A tooltip is on screen (lingering included).
    private(set) var isShowing = false
    /// Until when tooltips stay warm after the last one went; nil when cold.
    private(set) var warmUntil: TimeInterval?

    /// Whether the next tooltip needs only the dwell.
    func isWarm(at now: TimeInterval) -> Bool {
        isShowing || (warmUntil.map { now < $0 } ?? false)
    }

    /// How long the pointer must rest on a control, from now, before its tooltip shows.
    func delay(at now: TimeInterval) -> TimeInterval {
        isWarm(at: now) ? Self.dwell : Self.windUp
    }

    /// A tooltip came on screen.
    mutating func shown() {
        isShowing = true
        warmUntil = nil
    }

    /// The tooltip went (its linger over, or put away): warm for `warmFor` more.
    mutating func hidden(at now: TimeInterval) {
        guard isShowing else { return }
        isShowing = false
        warmUntil = now + Self.warmFor
    }

    /// A click, a key or a scroll: cold at once.
    mutating func relax() {
        isShowing = false
        warmUntil = nil
    }
}
