import Foundation

/// The file tree's keys, as VS Code's explorer has them. The view maps key presses to these, and the launch action
/// `treekey:` sends the same values, so what a key does is decided here and tested without a keyboard.
enum TreeKey: String, CaseIterable {
    case up, down
    /// → expands a folder, or moves into an open one.
    case right
    /// ← (and ⌘↑) closes a folder, or moves to the parent.
    case left
    case home, end, pageUp = "pageup", pageDown = "pagedown"
    /// Space: opens or closes a folder; on a file, Quick Look.
    case space
    /// Return (and ⌘↓): opens a file, or opens or closes a folder.
    case open
    /// ⌘←: close every folder.
    case collapseAll = "collapseall"
}

/// What the tree needs to know about a visible row to move around it.
struct TreeRow: Equatable {
    let level: Int
    let isFolder: Bool
    let isExpanded: Bool
}

/// What a key does.
enum TreeMove: Equatable {
    case none
    case select(Int)
    case expand(Int)
    case collapse(Int)
    case toggle(Int)
    /// Show the file in the reader.
    case open(Int)
    case quickLook(Int)
    case collapseAll
}

enum TreeNavigation {
    /// - Parameters:
    ///   - selected: the selected row, if any.
    ///   - count: the number of visible rows.
    ///   - pageSize: how many rows fit in the view.
    ///   - row: a visible row's facts.
    ///   - parent: the row of a row's parent folder, or nil at the top level.
    static func move(_ key: TreeKey, selected: Int?, count: Int, pageSize: Int, row: (Int) -> TreeRow, parent: (Int) -> Int?) -> TreeMove {
        guard count > 0 else { return .none }
        if key == .collapseAll { return .collapseAll }
        guard let current = selected, current >= 0, current < count else {
            // Nothing selected yet: the movement keys start at an end, the rest wait for a selection.
            switch key {
            case .down, .home, .pageDown: return .select(0)
            case .up, .end, .pageUp: return .select(count - 1)
            default: return .none
            }
        }
        let facts = row(current)
        switch key {
        case .up: return current > 0 ? .select(current - 1) : .none
        case .down: return current < count - 1 ? .select(current + 1) : .none
        case .home: return current != 0 ? .select(0) : .none
        case .end: return current != count - 1 ? .select(count - 1) : .none
        case .pageUp: return current > 0 ? .select(max(0, current - max(1, pageSize))) : .none
        case .pageDown: return current < count - 1 ? .select(min(count - 1, current + max(1, pageSize))) : .none
        case .right:
            guard facts.isFolder else { return .none }
            if !facts.isExpanded { return .expand(current) }
            if current + 1 < count, row(current + 1).level > facts.level { return .select(current + 1) }
            return .none
        case .left:
            if facts.isFolder, facts.isExpanded { return .collapse(current) }
            return parent(current).map { .select($0) } ?? .none
        case .space: return facts.isFolder ? .toggle(current) : .quickLook(current)
        case .open: return facts.isFolder ? .toggle(current) : .open(current)
        case .collapseAll: return .collapseAll
        }
    }

    /// The folder whose indent guide is drawn strongest: the selected folder when it is open, otherwise the selected
    /// row's parent (VS Code's "active" guide).
    static func activeFolder(selected: Int?, count: Int, row: (Int) -> TreeRow, parent: (Int) -> Int?) -> Int? {
        guard let current = selected, current >= 0, current < count else { return nil }
        let facts = row(current)
        if facts.isFolder, facts.isExpanded, current + 1 < count, row(current + 1).level > facts.level { return current }
        return parent(current)
    }
}

/// Type-to-select: typing a name's first letters selects the next row that starts with them. Typing the same letter
/// again moves on to the next row with that letter, as in Finder and VS Code. A pause starts a new search.
struct TypeSelect {
    /// Seconds after the last key that a new search starts.
    static let timeout: TimeInterval = 1.0

    private(set) var typed = ""
    private var last: TimeInterval = -.infinity

    /// True while a search is under way: Space then belongs to the name being typed.
    func isTyping(at time: TimeInterval) -> Bool { !typed.isEmpty && time - last <= Self.timeout }

    /// The row to select after typing `text` at `time`, or nil when nothing matches (the selection stays).
    mutating func type(_ text: String, at time: TimeInterval, count: Int, current: Int?, name: (Int) -> String) -> Int? {
        if time - last > Self.timeout { typed = "" }
        last = time
        typed += text.lowercased()
        guard count > 0, !typed.isEmpty else { return nil }
        let first = typed.first!
        let repeating = typed.count > 1 && typed.allSatisfy { $0 == first }
        let prefix = repeating ? String(first) : typed
        // A new or repeated letter looks past the current row; a longer prefix may still match the current row.
        let start = current.map { repeating || typed.count == 1 ? $0 + 1 : $0 } ?? 0
        for step in 0..<count {
            let index = (start + step) % count
            if name(index).range(of: prefix, options: [.caseInsensitive, .diacriticInsensitive, .anchored]) != nil { return index }
        }
        return nil
    }

    mutating func reset() {
        typed = ""
        last = -.infinity
    }
}
