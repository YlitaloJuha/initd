import Foundation

/// Shift pressed twice on its own, quickly: JetBrains' "Search everywhere". Feed it every modifier change and key
/// press; it answers true on the release that completes the second tap.
///
/// A tap is Shift going down and coming up with nothing else in between and without being held. Any other key or
/// modifier (typing a capital, ⇧⌘…) cancels the count, so ordinary typing never opens the palette.
struct DoubleShift {
    enum Event: Equatable {
        case shiftDown, shiftUp
        /// Any other key or modifier.
        case other
    }

    /// The longest a tap may be held, and the longest between the two taps.
    static let window: TimeInterval = 0.4

    private var downAt: TimeInterval?
    private var lastTap: TimeInterval?

    mutating func handle(_ event: Event, at time: TimeInterval) -> Bool {
        switch event {
        case .shiftDown:
            downAt = time
            return false
        case .shiftUp:
            guard let down = downAt, time - down <= Self.window else {
                downAt = nil
                lastTap = nil
                return false
            }
            downAt = nil
            if let last = lastTap, time - last <= Self.window {
                lastTap = nil
                return true
            }
            lastTap = time
            return false
        case .other:
            downAt = nil
            lastTap = nil
            return false
        }
    }
}
