import Foundation

/// What `rewind_files` says it would restore (a dry run), or did.
struct RewindPreview: Equatable {
    var canRewind: Bool
    /// Absolute paths.
    var filesChanged: [String] = []
    /// Lines the rewind adds back and takes out.
    var insertions = 0
    var deletions = 0
    var error: String?

    /// From the control response's payload: `{"canRewind":true,"filesChanged":[…],"insertions":0,"deletions":1}`.
    static func parse(ok: Bool, payload: JSONValue?, error: String?) -> RewindPreview {
        guard ok, let payload else { return RewindPreview(canRewind: false, error: error ?? "Claude Code did not answer") }
        let files = payload["filesChanged"]?.array?.compactMap(\.string) ?? []
        return RewindPreview(
            canRewind: payload["canRewind"]?.bool ?? false,
            filesChanged: files,
            insertions: payload["insertions"]?.int ?? 0,
            deletions: payload["deletions"]?.int ?? 0,
            error: payload["error"]?.string ?? error
        )
    }
}

/// Undo this turn: restoring the files Claude's edit tools changed, through the CLI's file checkpoints
/// (`rewind_files`). Pure rules: when it is offered, what the confirmation says, and the note afterwards.
enum TurnUndo {
    enum Availability: Equatable {
        case available
        /// A turn is running in this conversation.
        case running
        /// Only the latest turn can be undone: earlier ones have later changes on top.
        case notLatest
        case alreadyUndone
        /// The Claude session that holds the checkpoints has ended (the app was relaunched, or New Session).
        case sessionEnded
        /// Nothing in the turn was changed through Claude's edit tools.
        case nothingToRestore
    }

    static func availability(_ record: TurnRecord, isLatest: Bool, running: Bool, sessionOpen: Bool) -> Availability {
        if record.undone != nil { return .alreadyUndone }
        if running { return .running }
        if !isLatest { return .notLatest }
        if !record.files.contains(where: \.byTool) { return .nothingToRestore }
        if !sessionOpen { return .sessionEnded }
        return .available
    }

    /// The tooltip on a disabled "Undo turn".
    static func help(_ availability: Availability) -> String {
        switch availability {
        case .available: "Put back the files Claude edited in this turn"
        case .running: "Wait for Claude to finish this turn"
        case .notLatest: "Only the latest turn can be undone"
        case .alreadyUndone: "This turn was undone"
        case .sessionEnded: "The Claude session that made these changes has ended, so its checkpoints are gone"
        case .nothingToRestore: "Claude's edit tools changed nothing in this turn; commands' changes cannot be undone here"
        }
    }

    /// What an undo would do, from the record and the dry run.
    struct Plan: Equatable {
        /// Repo-relative where possible.
        var restore: [String]
        var insertions: Int
        var deletions: Int
        /// Changed by commands: not covered by checkpoints.
        var notCovered: [String]
        /// Commits made in the turn stay; the files go back, so they show as uncommitted changes.
        var commits: [String]
    }

    static func plan(_ record: TurnRecord, preview: RewindPreview, root: String) -> Plan {
        let base = TurnPaths.normal(root)
        let restore = preview.filesChanged.map { path -> String in
            let normal = TurnPaths.normal(path)
            return ReaderPaths.relative(normal, to: base) ?? normal
        }
        let restored = Set(restore)
        let notCovered = record.files.filter { !$0.byTool && !restored.contains($0.path) }.map(\.path)
        return Plan(restore: restore, insertions: preview.insertions, deletions: preview.deletions, notCovered: notCovered, commits: record.commits)
    }

    /// The confirmation: a title, what will happen and what will not.
    static func confirmation(_ plan: Plan) -> (title: String, body: String) {
        var lines: [String] = []
        if plan.restore.isEmpty {
            lines.append("Nothing to restore: the files are already as they were before this turn.")
        } else {
            lines.append("Restores \(TurnText.files(plan.restore.count)) to how they were before this turn (+\(plan.insertions) −\(plan.deletions)):")
            lines += plan.restore.prefix(12).map { "• " + $0 }
            if plan.restore.count > 12 { lines.append("• and \(plan.restore.count - 12) more") }
        }
        if !plan.notCovered.isEmpty {
            lines.append("")
            lines.append("Not undone (changed by commands, which checkpoints do not cover):")
            lines += plan.notCovered.prefix(8).map { "• " + $0 }
            if plan.notCovered.count > 8 { lines.append("• and \(plan.notCovered.count - 8) more") }
        }
        if !plan.commits.isEmpty {
            lines.append("")
            lines.append(plan.commits.count == 1 ? "The commit made in this turn stays; its changes come back as uncommitted edits."
                : "The \(plan.commits.count) commits made in this turn stay; their changes come back as uncommitted edits.")
        }
        lines.append("")
        lines.append("The conversation is kept, and Claude is told on your next message.")
        return ("Undo this turn?", lines.joined(separator: "\n"))
    }

    /// The note in the transcript afterwards.
    static func note(_ plan: Plan) -> String {
        var text = plan.restore.isEmpty ? "Undid this turn: nothing needed restoring." : "Undid this turn: restored \(list(plan.restore))."
        if !plan.notCovered.isEmpty { text += " Not undone: \(list(plan.notCovered)) (changed by commands)." }
        return text
    }

    /// One line of data put before the next message, so Claude's picture of the files matches the disk.
    static func contextLine(_ plan: Plan) -> String {
        var text = "[The user undid your previous turn: " + (plan.restore.isEmpty ? "no files needed restoring" : "\(plan.restore.joined(separator: ", ")) restored to how they were before it")
        if !plan.notCovered.isEmpty { text += "; \(plan.notCovered.joined(separator: ", ")) not restored" }
        return text + ".]"
    }

    /// "README.md", "README.md and notes.md", "a, b and 3 more".
    static func list(_ paths: [String]) -> String {
        let names = paths.prefix(3)
        let rest = paths.count - names.count
        if rest > 0 { return names.joined(separator: ", ") + " and \(rest) more" }
        if names.count <= 1 { return names.first ?? "" }
        return names.dropLast().joined(separator: ", ") + " and " + names.last!
    }
}
