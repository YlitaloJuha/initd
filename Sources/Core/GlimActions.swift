import Foundation

/// Glim acting out what Claude is doing, beside the working line: eyes up while it thinks, scanning while it reads,
/// looking down at its work while it writes, the lamp swinging while a command runs, glowing while it waits for you.
/// And two little hops when a turn finishes well. Motion here always says something happened or is happening; it
/// never runs for decoration, and Reduce Motion shows each loop's first drawing still.
extension Glim {
    /// What Claude is doing, as Glim shows it.
    enum Action: String, CaseIterable {
        case thinking, reading, writing, running, waiting

        /// The action for a tool call, by the tool's name.
        static func of(tool name: String) -> Action {
            switch name {
            case "Read", "Grep", "Glob", "LS", "WebFetch", "WebSearch", "BashOutput": return .reading
            case "Edit", "MultiEdit", "Write", "NotebookEdit", "TodoWrite": return .writing
            case "AskUserQuestion", "ExitPlanMode": return .waiting
            default: return .running // Bash, subagents, skills, MCP tools
            }
        }
    }

    /// One step of a loop: a drawing and how many ticks it holds.
    struct Step: Equatable {
        let drawing: Drawing
        let ticks: Int
    }

    /// The beat every action loop and the hop count in. Short, so a loop can hold a drawing for a few beats and
    /// still change quickly where it should (writing taps along faster than thinking breathes).
    static let tick: TimeInterval = 0.15

    /// An action's loop, played round and round while Claude does it.
    static func loop(_ action: Action) -> [Step] {
        switch action {
        case .thinking: return [Step(drawing: thinking1, ticks: 4), Step(drawing: thinking2, ticks: 4)]
        case .reading: return [Step(drawing: readingLeft, ticks: 4), Step(drawing: readingRight, ticks: 4)]
        case .writing: return [Step(drawing: writing1, ticks: 2), Step(drawing: writing2, ticks: 2)]
        case .running: return [Step(drawing: working1, ticks: 5), Step(drawing: working2, ticks: 5)]
        case .waiting: return [Step(drawing: needsYou, ticks: 5), Step(drawing: waitingDim, ticks: 5)]
        }
    }

    /// Played once when a turn finishes well, ending on `ready`.
    static let hop: [Step] = [
        Step(drawing: hopUp, ticks: 2), Step(drawing: ready, ticks: 2), Step(drawing: hopUp, ticks: 2), Step(drawing: ready, ticks: 1),
    ]

    /// The drawing a loop shows at a tick counted from its start.
    static func drawing(in steps: [Step], at tick: Int) -> Drawing {
        let length = steps.reduce(0) { $0 + $1.ticks }
        guard length > 0 else { return steps.first?.drawing ?? quiet }
        var left = ((tick % length) + length) % length
        for step in steps {
            if left < step.ticks { return step.drawing }
            left -= step.ticks
        }
        return steps[0].drawing
    }

    /// The drawing a one-shot sequence shows at a tick, holding its last drawing once it is over.
    static func drawing(once steps: [Step], at tick: Int) -> Drawing {
        var left = max(0, tick)
        for step in steps {
            if left < step.ticks { return step.drawing }
            left -= step.ticks
        }
        return steps.last?.drawing ?? quiet
    }

    /// How many ticks a one-shot sequence lasts.
    static func length(of steps: [Step]) -> Int { steps.reduce(0) { $0 + $1.ticks } }

    // MARK: The drawings (16 × 16, the same box as the states)

    /// Thinking: eyes turned up, the lamp lit.
    static let thinking1 = Drawing(rows: [
        "...........###..",
        "...........#..#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "..............#.",
        "....######....#.",
        "...########...#.",
        "..###.##.###..#.",
        "..###.##.###..#.",
        "..#############.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    /// Thinking, between breaths: the lamp dims.
    static let thinking2 = Drawing(rows: [
        "...........###..",
        "...........#..#.",
        "..........MMM.#.",
        "..........MMM.#.",
        "..........MMM.#.",
        "..............#.",
        "....######....#.",
        "...########...#.",
        "..###.##.###..#.",
        "..###.##.###..#.",
        "..#############.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    /// Reading: eyes to the left of the line…
    static let readingLeft = Drawing(rows: [
        "...........###..",
        "...........#..#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "..............#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..##.##.####..#.",
        "..##.##.#######.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    /// …and along to its right.
    static let readingRight = Drawing(rows: [
        "...........###..",
        "...........#..#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "..............#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..####.##.##..#.",
        "..####.##.#####.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    /// Writing: eyes down on the work, the lamp up…
    static let writing1 = Drawing(rows: [
        "...........###..",
        "...........#..#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "..............#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..##########..#.",
        "..###.##.######.",
        "..###.##.###..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    /// …and bobbing down a pixel on its chain, quickly, like typing.
    static let writing2 = Drawing(rows: [
        "...........###..",
        "...........#..#.",
        "...........#..#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "..........LLL.#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..##########..#.",
        "..###.##.######.",
        "..###.##.###..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "................",
    ])

    /// Waiting for you, between pulses: the accent figure with its glow off.
    static let waitingDim = Drawing(rows: needsYou.rows.map { $0.replacingOccurrences(of: "h", with: ".") })

    /// The top of a hop: the whole keeper a pixel up, smiling, its feet off the ground and its hand up the staff.
    static let hopUp = Drawing(rows: [
        "...........###..",
        ".........L.#..#.",
        "..........LLL.#.",
        "........L.LLL.#.",
        "..........LLL.#.",
        "....######....#.",
        "...########...#.",
        "..##########..#.",
        "..##.####.##..#.",
        "..#.#.##.#.####.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..##########..#.",
        "..............#.",
        "................",
    ])
}
