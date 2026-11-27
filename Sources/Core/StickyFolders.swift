import Foundation

/// Sticky folders, as VS Code's explorer has them: while you scroll inside open folders, the folders that hold the
/// rows at the top stay pinned there, outermost first, one row each. The view asks this which rows to pin; the rule
/// works in row units so it is tested without a view.
enum StickyFolders {
    struct Layout: Equatable {
        /// The pinned rows, outermost folder first. Slot `i` shows `rows[i]`.
        var rows: [Int] = []
        /// How far, in rows (0 up to 1), the last pinned row is pushed up because its folder's last row is leaving
        /// the top: the next folder down slides it out of the way rather than overlapping it.
        var push: Double = 0
    }

    /// - Parameters:
    ///   - top: how far the tree is scrolled, in rows (2.5 is halfway through the third row).
    ///   - count: the number of visible rows.
    ///   - maxRows: the most folders pinned at once.
    ///   - row: a visible row's facts.
    ///   - parent: the row of a row's parent folder, or nil at the top level.
    ///   - end: the last row inside an open folder (its last visible descendant).
    static func layout(top: Double, count: Int, maxRows: Int, row: (Int) -> TreeRow, parent: (Int) -> Int?, end: (Int) -> Int) -> Layout {
        var layout = Layout()
        guard count > 0, maxRows > 0, top > 0 else { return layout }
        for slot in 0..<maxRows {
            let edge = top + Double(slot) // the slot's top edge, in content rows
            let under = Int(edge.rounded(.down))
            guard under < count else { break }
            // The folder for this slot: the ancestor at this depth of the row under the slot, or that row itself
            // when it is an open folder at this depth with rows inside.
            guard let folder = ancestor(of: under, level: slot, count: count, row: row, parent: parent) else { break }
            // It must continue the chain above it, and be at least partly scrolled under the slot.
            if let above = layout.rows.last, parent(folder) != above { break }
            guard Double(folder) < edge else { break }
            let last = end(folder)
            // Its last row's bottom edge is `last + 1`; the pinned row may not hang below it.
            let overhang = edge + 1 - Double(last + 1)
            layout.rows.append(folder)
            if overhang > 0 {
                layout.push = min(1, overhang)
                break
            }
        }
        return layout
    }

    /// The folder at `level` holding `index` (or `index` itself when it is an open folder at that level with rows).
    private static func ancestor(of index: Int, level: Int, count: Int, row: (Int) -> TreeRow, parent: (Int) -> Int?) -> Int? {
        var current: Int? = index
        let facts = row(index)
        if facts.level == level {
            let open = facts.isFolder && facts.isExpanded && index + 1 < count && row(index + 1).level > facts.level
            return open ? index : nil
        }
        while let at = current, row(at).level > level { current = parent(at) }
        guard let found = current, row(found).level == level else { return nil }
        return found
    }

    /// The last row inside the folder at `index`, by scanning levels: for callers without a faster way.
    static func end(of index: Int, count: Int, row: (Int) -> TreeRow) -> Int {
        let level = row(index).level
        var last = index
        while last + 1 < count, row(last + 1).level > level { last += 1 }
        return last
    }

    /// Where to scroll, in rows, so a pinned folder sits exactly in its slot: its ancestors stay pinned above it and
    /// it shows as an ordinary row again.
    static func scrollTarget(row: Int, slot: Int) -> Double {
        Double(max(0, row - slot))
    }
}
