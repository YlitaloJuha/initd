import Foundation

/// A button that does something meaningful: an intent. Pressing one plays a short motion that says it happened
/// (the push arrow lifts, ▶ nudges forward, the merge icon joins, a message flies up); a failure shakes instead,
/// where the result is known. Navigation and disclosure (opening a file, a tool window, a dropdown or a tree row,
/// selecting a tab, opening settings) are not intents and never move: principle 5, motion only when something
/// happened.
enum Intent: String, CaseIterable {
    case commit, commitAndPush, push, pull, fetch, merge, checkout, createBranch
    case run, stop, send, approve, answer, createPullRequest, review, rollback

    /// The motion each intent plays.
    var motion: IntentMotion {
        switch self {
        case .commit, .checkout, .createBranch, .approve, .answer, .review, .stop: return .pop
        case .commitAndPush, .push, .createPullRequest: return .lift
        case .pull, .fetch: return .drop
        case .merge: return .join
        case .run: return .nudge
        case .send: return .fly
        case .rollback: return .rewind
        }
    }

    /// The intent a menu command or button action runs, by its selector's name ("pushBranch:"); nil for navigation,
    /// disclosure and everything else that only shows something. Unknown names are not intents: a button moves only
    /// when it is named here.
    static func of(action name: String) -> Intent? {
        actions[name]
    }

    static let actions: [String: Intent] = [
        "commitChanges:": .commit, "pushBranch:": .push, "openPullRequest:": .createPullRequest,
        "runConfiguration:": .run, "runCurrentFile:": .run, "runSelectedFile:": .run, "run:": .run,
        "stopRuns:": .stop, "stopScript:": .stop, "stopSession:": .stop, "sendOrStop:": .send,
        "reviewLastTurn:": .review, "undoLastTurn:": .rollback,
    ]

    /// Actions that only show, open, select or fold something. Listed so a test can hold them still for good: none
    /// of these may ever become an intent.
    static let navigation: Set<String> = [
        "showPalette:", "showFiles:", "showProblems:", "showPullRequests:", "showSettings:", "showAbout:",
        "toggleRunTool:", "toggleProblemsTool:", "toggleBrowser:", "toggleBranchesTool:", "toggleCommitTool:",
        "toggleEditorTool:", "togglePinsTool:", "toggleProjectTool:", "togglePullRequestsTool:", "toggleSidebarPane:",
        "showNextReaderTab:", "showPreviousReaderTab:", "goBackInReader:", "goForwardInReader:", "collapseAllFolders:",
        "nextChange:", "previousChange:", "revealOpenFile:", "showModelMenu:", "showEffortMenu:", "focusComposer:",
        "showFullTranscript:", "showDecisions:", "showNextNeedingYou:", "quickLookSelectedFile:", "toggleStatusBar:",
    ]
}

/// How an intent button moves when pressed. A pose over time: `pose(at:)` gives where it is at each point of the
/// motion (0…1), so the SwiftUI effect and the AppKit layer animation draw the same thing and a test can check that
/// every motion starts and ends at rest.
enum IntentMotion: String, CaseIterable {
    /// A bubbly scale pop: in a little, out past full size, settle.
    case pop
    /// Up and back: the push arrow lifting.
    case lift
    /// Down and back: pull and fetch bring something in.
    case drop
    /// Forward and back: ▶ nudging.
    case nudge
    /// The merge icon joining: squeezed sideways, then back.
    case join
    /// Send flying up: further than a lift, and a little smaller as it goes.
    case fly
    /// Back and forth to the left: rolling a turn back.
    case rewind
    /// A failure: side to side, a few times.
    case shake

    /// Where the button is: scale and offset in points (y up is negative, as on screen).
    struct Pose: Equatable {
        var scale = 1.0
        var scaleX = 1.0
        var dx = 0.0
        var dy = 0.0

        static let rest = Pose()
    }

    /// The sizes the motion uses; the app passes `Motion`'s tokens.
    struct Sizes: Equatable {
        var press = 0.9
        var pop = 1.08
        var travel = 3.0
        var fly = 6.0
        var shake = 4.0
        var shakeCount = 3
    }

    /// The pose at `t` (0…1) of the motion. At 0 and 1 it is at rest.
    func pose(at t: Double, sizes: Sizes = Sizes()) -> Pose {
        let t = min(max(t, 0), 1)
        // Out and back: up to the peak by 40 %, back by the end, eased both ways.
        let there = t < 0.4 ? Self.ease(t / 0.4) : 1 - Self.ease((t - 0.4) / 0.6)
        switch self {
        case .pop:
            // Pressed in (to 25 %), out past full size (to 60 %), settle.
            if t < 0.25 { return Pose(scale: 1 + (sizes.press - 1) * Self.ease(t / 0.25)) }
            if t < 0.6 { return Pose(scale: sizes.press + (sizes.pop - sizes.press) * Self.ease((t - 0.25) / 0.35)) }
            return Pose(scale: sizes.pop + (1 - sizes.pop) * Self.ease((t - 0.6) / 0.4))
        case .lift: return Pose(dy: -sizes.travel * there)
        case .drop: return Pose(dy: sizes.travel * there)
        case .nudge: return Pose(dx: sizes.travel * there)
        case .rewind: return Pose(dx: -sizes.travel * there)
        case .join: return Pose(scaleX: 1 - (1 - sizes.press) * there)
        case .fly: return Pose(scale: 1 - (1 - sizes.press) * there, dy: -sizes.fly * there)
        case .shake:
            // Damped: each swing smaller than the one before.
            let swings = Double(max(sizes.shakeCount, 1))
            return Pose(dx: sizes.shake * (1 - t) * sin(t * swings * 2 * .pi))
        }
    }

    /// Ease in and out (smoothstep).
    static func ease(_ x: Double) -> Double {
        let x = min(max(x, 0), 1)
        return x * x * (3 - 2 * x)
    }

    /// `count` + 1 poses evenly over the motion, for a keyframe animation.
    func samples(_ count: Int = 12, sizes: Sizes = Sizes()) -> [Pose] {
        (0...max(count, 1)).map { pose(at: Double($0) / Double(max(count, 1)), sizes: sizes) }
    }
}
