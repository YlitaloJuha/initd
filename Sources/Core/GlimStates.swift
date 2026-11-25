import Foundation

/// How the app's conversation states (`NeedsYou`) map to what Glim shows. Kept apart from the drawings so the icon
/// script can compile `GlimArt.swift` on its own.
extension Glim {
    /// One conversation's state, as Glim shows it. Stopped by the user is quiet, like idle.
    static func state(_ state: NeedsYou.State) -> State {
        switch state {
        case .idle, .stopped: return .quiet
        case .working: return .working
        case .waiting: return .needsYou
        case .ready: return .ready
        case .failed: return .failed
        }
    }

    /// The app's state over all conversations: the most urgent one (needs you, failed, working, ready, quiet), in the
    /// same order as `NeedsYou.State.rank`.
    static func appState(_ states: [NeedsYou.State]) -> State {
        guard let top = states.min(by: { $0.rank < $1.rank }) else { return .quiet }
        return state(top)
    }
}
