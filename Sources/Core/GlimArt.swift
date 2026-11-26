import Foundation

/// Glim, the app's keeper: a small round figure holding a crook with a lamp hanging from it. The lamp is its status
/// light, so Glim shows the same state as the rest of the app (`NeedsYou`): dozing when quiet, a lamp that sways while
/// Claude works, orange only when something needs you, a happy face when work is ready to look at.
///
/// This file holds the drawings as data, one character per pixel, so they can be read here and checked by tests.
/// `Sources/App/Glim.swift` turns them into images; `scripts/glim-icon.sh` renders the app icon from the same rows.
enum Glim {
    /// What Glim can show. A failed turn must not look like a finished one; drifting is the model watcher's quiet
    /// state, shown only in the status bar of the conversation in front.
    enum State: String, CaseIterable {
        case quiet, working, needsYou, ready, failed, drifting

        /// The words for VoiceOver and for launch actions' reports.
        var label: String {
            switch self {
            case .quiet: return "Quiet"
            case .working: return "Claude is working"
            case .needsYou: return "Needs you"
            case .ready: return "Ready for review"
            case .failed: return "Stopped with an error"
            case .drifting: return "Signs of drift"
            }
        }
    }

    /// What a pixel is, so the same drawing can be coloured for dark, light or the menu bar's template image.
    enum Ink: Character, CaseIterable {
        /// The keeper, its crook and hand.
        case body = "#"
        /// The lamp out, while it dozes.
        case lampOff = "l"
        /// The lamp lit.
        case lampOn = "L"
        /// The lamp between breaths: the second frame of the working loop.
        case lampDim = "M"
        /// Needs you: the only ink drawn in the accent.
        case accent = "A"
        /// The lamp's glow around an accent lamp, at sizes where there is room for it.
        case glow = "h"
        /// A failed turn: the lamp drawn as an empty ring in the error colour.
        case fault = "x"

        /// The share of opacity in a template image, where the system chooses the colour (the menu bar).
        var templateAlpha: Double {
            switch self {
            case .body, .lampOn, .accent, .fault: return 1
            case .lampDim: return 0.6
            case .lampOff: return 0.45
            case .glow: return 0.3
            }
        }
    }

    /// One drawing: equal-length rows, top to bottom; "." is clear.
    struct Drawing: Equatable {
        let rows: [String]

        var width: Int { rows.first?.count ?? 0 }
        var height: Int { rows.count }

        /// The ink at a pixel, or nil where it is clear (or outside the drawing).
        func ink(row: Int, column: Int) -> Ink? {
            guard rows.indices.contains(row) else { return nil }
            let line = Array(rows[row])
            guard line.indices.contains(column) else { return nil }
            return Ink(rawValue: line[column])
        }

        /// Every pixel that is not clear.
        var pixels: [(row: Int, column: Int, ink: Ink)] {
            rows.enumerated().flatMap { row, line in
                Array(line).enumerated().compactMap { column, character in Ink(rawValue: character).map { (row, column, $0) } }
            }
        }

        var inks: Set<Ink> { Set(pixels.map(\.ink)) }
    }

    /// The rows and columns a set of drawings covers, so every state is placed the same and nothing jumps.
    struct Box: Equatable {
        var row: Int, column: Int, width: Int, height: Int
    }

    static func box(of drawings: [Drawing]) -> Box {
        let pixels = drawings.flatMap(\.pixels)
        guard let top = pixels.map(\.row).min(), let bottom = pixels.map(\.row).max(),
              let left = pixels.map(\.column).min(), let right = pixels.map(\.column).max() else { return Box(row: 0, column: 0, width: 0, height: 0) }
        return Box(row: top, column: left, width: right - left + 1, height: bottom - top + 1)
    }

    /// The grid every state drawing sits on.
    static let grid = 16

    /// How long each frame of the working loop shows. Slow on purpose: it should breathe, not blink.
    static let frameDuration: TimeInterval = 0.7

    /// Below this many pixels per cell the glow is left out: at one pixel per cell it smears the lamp into a blob.
    static let glowFromCell = 2

    /// The frames of a state; only working has more than one. Reduce Motion shows the first.
    static func frames(_ state: State) -> [Drawing] {
        switch state {
        case .quiet: return [quiet]
        case .working: return [working1, working2]
        case .needsYou: return [needsYou]
        case .ready: return [ready]
        case .failed: return [failed]
        case .drifting: return [drifting]
        }
    }

    /// The box all state drawings share.
    static let stateBox = box(of: State.allCases.flatMap(frames))

    /// Whether a state uses the accent. Only needs you does: orange is for Claude and for what needs the user.
    static func usesAccent(_ state: State) -> Bool { frames(state).contains { $0.inks.contains(.accent) } }

    // MARK: The drawings (16 × 16)

    // The keeper is a dome that sits on the ground (a round body with feet read as a skull at 16 px); its eyes are
    // holes, so a template image keeps them. The crook's staff is the right-hand column, the lamp hangs from its hook.

    /// Dozing: low, closed eyes; the lamp out.
    static let quiet = Drawing(rows: [
        "...........###..",
        "...........#..#.",
        "..........lll.#.",
        "..........lll.#.",
        "..........lll.#.",
        "..............#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..##########..#.",
        "..##..##..#####.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    /// Working, frame 1: eyes open, the lamp lit.
    static let working1 = Drawing(rows: [
        "...........###..",
        "...........#..#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "..............#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..###.##.###..#.",
        "..###.##.######.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    /// Working, frame 2: the lamp swings one pixel on its hook and dims between breaths.
    static let working2 = Drawing(rows: [
        "..........####..",
        "..........#...#.",
        ".........MMM..#.",
        ".........MMM..#.",
        ".........MMM..#.",
        "..............#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..###.##.###..#.",
        "..###.##.######.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    /// Needs you: keeper and lamp in the accent, eyes wide, the lamp glowing.
    static let needsYou = Drawing(rows: [
        "...........###..",
        "..........h#h.#.",
        ".........hAAAh#.",
        ".........hAAAh#.",
        ".........hAAAh#.",
        "..........hhh.#.",
        "....AAAAAA....#.",
        "...AAAAAAAA...#.",
        "..AAA.AA.AAA..#.",
        "..AAA.AA.AAA..#.",
        "..AAA.AA.AAA###.",
        "..AAAAAAAAAA..#.",
        "..AAAAAAAAAA..#.",
        "..AAAAAAAAAA..#.",
        "..AAAAAAAAAA..#.",
        "................",
    ])

    /// Ready for review: smiling eyes, the lamp lit, still and shining. The three rays tell it from working by shape,
    /// not only by the eyes: at 16 px in the monochrome menu bar the eyes alone were too close.
    static let ready = Drawing(rows: [
        "...........###..",
        ".........L.#..#.",
        "..........LLL.#.",
        "........L.LLL.#.",
        "..........LLL.#.",
        ".........L....#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..##.####.##..#.",
        "..#.#.##.#.####.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    /// A failed turn: eyes closed, the lamp an empty ring in the error colour.
    static let failed = Drawing(rows: [
        "...........###..",
        "...........#..#.",
        "..........xxx.#.",
        "..........x.x.#.",
        "..........xxx.#.",
        "..............#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..##########..#.",
        "..##..##..#####.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    /// Signs of drift: the eyes glance aside and the lamp, dimmed, has swung off to the left on its hook. Quiet, no
    /// accent: it is a note to read when convenient, not a call.
    static let drifting = Drawing(rows: [
        "..........####..",
        "..........#...#.",
        "........MMM...#.",
        "........MMM...#.",
        "........MMM...#.",
        "..............#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..#.##.#####..#.",
        "..#.##.########.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    // MARK: The app icon

    /// The colour of each ink, for renderers without `Theme` (the icon script). The app's drawer uses the `Theme`
    /// colours of the same names.
    static func swatch(_ ink: Ink) -> Hex {
        switch ink {
        case .body: return Swatch.text
        case .lampOff: return Swatch.indentGuide
        case .lampOn: return Swatch.strong
        case .lampDim: return Swatch.faint
        case .accent: return Swatch.accent
        case .glow: return Swatch.accentBorder
        case .fault: return Swatch.removed
        }
    }

    /// The 16 px icon: its shape leaves 12 pixels, too few for the full drawing, so this one is drawn for that
    /// size. A smaller dome with two one-pixel eyes, the hand on the staff and a two-by-two lamp.
    static let iconSmall = Drawing(rows: [
        "......####",
        ".....AA..#",
        ".....AA..#",
        ".........#",
        ".#####...#",
        "#######..#",
        "##.#.#####",
        "#######..#",
        "#######..#",
        "#######..#",
    ])

    /// The app icon from 32 px up: awake, the lamp lit in the accent (orange is Claude's colour, and this is its keeper).
    static let icon = Drawing(rows: [
        "...........###..",
        "..........h#h.#.",
        ".........hAAAh#.",
        ".........hAAAh#.",
        ".........hAAAh#.",
        "..........hhh.#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..###.##.###..#.",
        "..###.##.######.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])
}
