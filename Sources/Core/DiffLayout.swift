import Foundation

/// What a line of a diff is to the reader: unchanged, a line only one side has, or one side of a changed block
/// (removed lines followed at once by added ones are the same lines edited).
enum DiffChange: Equatable {
    case unchanged, inserted, deleted, changedBefore, changedAfter

    var isChange: Bool { self != .unchanged }
}

/// Unchanged lines left out of view: a run of them between changes, or lines git did not print at all.
struct DiffFold: Equatable {
    /// Where the hidden run starts among the diff's lines; stable while other folds open and close.
    var id: Int
    /// How many lines are hidden.
    var count: Int
    /// The first hidden line's number on each side.
    var oldStart: Int
    var newStart: Int
    /// False for lines git left out (between two hunks): there is no text to show.
    var canUnfold: Bool

    /// "12 unchanged lines".
    var title: String { count == 1 ? "1 unchanged line" : "\(count) unchanged lines" }
}

/// One row of the editor's unified diff: a line with its numbers, or a fold.
enum DiffRow: Equatable {
    case line(DiffLine, DiffChange)
    case fold(DiffFold)

    var numbers: (old: Int?, new: Int?) {
        switch self {
        case .line(let line, _): return (line.oldNumber, line.newNumber)
        case .fold: return (nil, nil)
        }
    }

    var change: DiffChange {
        if case .line(_, let change) = self { return change }
        return .unchanged
    }
}

/// How one file's diff reads in the editor, JetBrains style: the whole file, its changes banded, unchanged runs
/// longer than a few lines folded around them, old and new numbers in the gutter. Git is asked for the whole file as
/// context (`DiffSubject.arguments`); the folding happens here, so a fold opens without asking git again.
struct DiffLayout: Equatable {
    /// Unchanged lines kept in view on each side of a change.
    static let context = 4
    /// A run must hide at least this many lines to fold: folding two lines saves nothing.
    static let minimumFold = 3

    private(set) var rows: [DiffRow] = []
    /// The row where each change starts, top to bottom: where the previous and next change buttons go.
    private(set) var changes: [Int] = []
    /// The largest number on each side, for the gutter's width.
    private(set) var maxOld = 0
    private(set) var maxNew = 0

    var hasFolds: Bool { rows.contains { if case .fold(let fold) = $0 { return fold.canUnfold } else { return false } } }

    /// Lays out one file. `unfolded` names folds (by id) the reader opened; `all` opens every one.
    init(_ file: DiffFile, context: Int = DiffLayout.context, unfolded: Set<Int> = [], all: Bool = false) {
        // Every line in order, with what changed; git's "\ No newline" notes are not lines of the file.
        var lines: [(DiffLine, DiffChange)] = []
        /// A gap git left out before the line at this index: (old start, new start, count).
        var gaps: [Int: (Int, Int, Int)] = [:]
        var oldNext = 1, newNext = 1
        for hunk in file.hunks {
            let kept = hunk.lines.filter { $0.kind != .noNewline }
            // Lines before the hunk that git did not print are unchanged, so both sides skip the same number.
            if let first = kept.first {
                let missing = first.newNumber.map { $0 - newNext } ?? (first.oldNumber ?? oldNext) - oldNext
                if missing > 0 { gaps[lines.count] = (oldNext, newNext, missing) }
            }
            lines += zip(kept, Self.changes(kept)).map { ($0, $1) }
            for line in kept {
                if let old = line.oldNumber { oldNext = old + 1 }
                if let new = line.newNumber { newNext = new + 1 }
            }
        }

        // Which unchanged lines stay in view: those within `context` of a change.
        var shown = [Bool](repeating: false, count: lines.count)
        let changed = lines.indices.filter { lines[$0].1.isChange }
        if changed.isEmpty {
            shown = shown.map { _ in true }
        }
        for index in changed {
            for near in max(0, index - context)...min(lines.count - 1, index + context) { shown[near] = true }
        }

        var index = 0
        while index < lines.count {
            if let gap = gaps[index] {
                rows.append(.fold(DiffFold(id: -1 - index, count: gap.2, oldStart: gap.0, newStart: gap.1, canUnfold: false)))
            }
            guard !shown[index] else {
                rows.append(.line(lines[index].0, lines[index].1))
                index += 1
                continue
            }
            var end = index
            while end < lines.count, !shown[end], end == index || gaps[end] == nil { end += 1 }
            let count = end - index
            if all || unfolded.contains(index) || count < Self.minimumFold {
                rows += lines[index..<end].map { .line($0.0, $0.1) }
            } else {
                let first = lines[index].0
                rows.append(.fold(DiffFold(id: index, count: count, oldStart: first.oldNumber ?? 0, newStart: first.newNumber ?? 0, canUnfold: true)))
            }
            index = end
        }

        for (row, item) in rows.enumerated() where item.change.isChange {
            if row == 0 || !rows[row - 1].change.isChange { changes.append(row) }
        }
        for line in lines.map(\.0) {
            maxOld = max(maxOld, line.oldNumber ?? 0)
            maxNew = max(maxNew, line.newNumber ?? 0)
        }
    }

    /// Runs of removed lines followed at once by added lines are one block edited; a run of only one kind is lines
    /// inserted or deleted.
    static func changes(_ lines: [DiffLine]) -> [DiffChange] {
        var out = [DiffChange](repeating: .unchanged, count: lines.count)
        var index = 0
        while index < lines.count {
            guard lines[index].kind == .removed || lines[index].kind == .added else { index += 1; continue }
            var end = index
            while end < lines.count, lines[end].kind == .removed || lines[end].kind == .added { end += 1 }
            let block = lines[index..<end]
            let both = block.contains { $0.kind == .removed } && block.contains { $0.kind == .added }
            for at in index..<end {
                let removed = lines[at].kind == .removed
                out[at] = both ? (removed ? .changedBefore : .changedAfter) : (removed ? .deleted : .inserted)
            }
            index = end
        }
        return out
    }

    // MARK: Moving between changes

    /// The first change below `row`, or nil at the last one.
    func nextChange(after row: Int?) -> Int? {
        guard let row else { return changes.first }
        return changes.first { $0 > row }
    }

    /// The last change above `row`, or nil at the first one.
    func previousChange(before row: Int?) -> Int? {
        guard let row else { return changes.last }
        return changes.last { $0 < row }
    }

    /// Which change (0-based) holds or comes last above `row`, for "2 of 5".
    func changeIndex(at row: Int) -> Int? {
        changes.lastIndex { $0 <= row }
    }

    /// "3 changes", "1 change", "No changes".
    var changeSummary: String {
        switch changes.count {
        case 0: return "No changes"
        case 1: return "1 change"
        default: return "\(changes.count) changes"
        }
    }
}
