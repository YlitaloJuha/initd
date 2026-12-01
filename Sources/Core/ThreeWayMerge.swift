import Foundation

/// One place where the two sides of a merge changed their common ancestor (the base): only yours, only theirs, both
/// the same way, or both differently, which is a conflict. Line ranges are 0-based, in each version as
/// `VersionLines.split` gives it. Between two chunks all three versions have the same lines.
struct MergeChunk: Equatable {
    enum Kind: Equatable { case ours, theirs, same, conflict }

    var kind: Kind
    var base: Range<Int>
    var ours: Range<Int>
    var theirs: Range<Int>
    var baseLines: [String]
    var oursLines: [String]
    var theirsLines: [String]

    var isConflict: Bool { kind == .conflict }
    /// Yours (the left column) changed something here.
    var oursChanged: Bool { kind != .theirs }
    /// Theirs (the right column) changed something here.
    var theirsChanged: Bool { kind != .ours }

    /// The lines an accept puts into the result. Both is yours then theirs; for a change only one side made, it is
    /// that side's lines.
    func lines(_ choice: MergeChoice) -> [String] {
        switch choice {
        case .base: return baseLines
        case .yours: return oursLines
        case .theirs: return theirsLines
        case .both:
            switch kind {
            case .ours, .same: return oursLines
            case .theirs: return theirsLines
            case .conflict: return oursLines + theirsLines
            }
        }
    }

    /// What the chunk's lines in the result amount to. `proposal` is Claude's answer for it, if any; `reviewed` says
    /// the user decided the chunk on purpose (left a change out, or accepted Claude's answer).
    func status(of content: [String], proposal: [String]?, reviewed: Bool) -> MergeChunkStatus {
        if let proposal, content == proposal { return reviewed ? .claude : .proposed }
        switch kind {
        case .conflict:
            if content == oursLines { return .yours }
            if content == theirsLines { return .theirs }
            if content == oursLines + theirsLines || content == theirsLines + oursLines { return .both }
        case .ours:
            if content == oursLines { return .yours }
        case .theirs:
            if content == theirsLines { return .theirs }
        case .same:
            if content == oursLines { return .both }
        }
        if content == baseLines { return reviewed ? .ignored : .pending }
        return .edited
    }
}

/// What an accept takes into the result.
enum MergeChoice: String, Equatable, CaseIterable {
    case yours, theirs, both, base
}

/// Where a chunk of the result stands, worked out from its lines each time (so undo and typing are always right).
enum MergeChunkStatus: String, Equatable {
    /// Still the base's lines and nobody decided: a conflict left to resolve, or a change not applied yet.
    case pending
    /// The base's lines on purpose: a change left out.
    case ignored
    case yours, theirs, both
    /// Typed by the user.
    case edited
    /// Claude's answer, waiting for the user to accept it.
    case proposed
    /// Claude's answer, accepted.
    case claude

    /// Decided: neither waiting nor Claude's unreviewed answer.
    var isDecided: Bool { self != .pending && self != .proposed }
}

/// Three versions of a file merged line by line, as git's own merge does: the changes each side made to the base,
/// side by side. Changes that overlap or touch (no unchanged line between them) are one chunk, a conflict unless
/// both sides made the same change. Git counts touching changes as a conflict too, so the chunks here are the
/// conflicts git reported.
struct ThreeWayMerge: Equatable {
    let base: [String]
    let ours: [String]
    let theirs: [String]
    let chunks: [MergeChunk]

    init(base: String, ours: String, theirs: String) {
        self.init(base: VersionLines.split(base), ours: VersionLines.split(ours), theirs: VersionLines.split(theirs))
    }

    init(base: [String], ours: [String], theirs: [String]) {
        self.base = base
        self.ours = ours
        self.theirs = theirs
        chunks = Self.chunks(base: base, ours: ours, theirs: theirs)
    }

    var conflictCount: Int { chunks.filter(\.isConflict).count }
    /// Chunk indexes of the conflicts, in order.
    var conflicts: [Int] { chunks.indices.filter { chunks[$0].isConflict } }

    /// Lines added or deleted as a block can often sit in more than one place (a new function added between two:
    /// "}", "", "function…" or "function…", "}", ""). Like git, each such block is slid down as far as its lines
    /// allow, so the chunks are the ones git reports and a block reads as whole functions.
    static func slid(_ hunks: [LineHunk], old: [String], new: [String]) -> [LineHunk] {
        var out = hunks
        for k in out.indices {
            var hunk = out[k]
            let nextOld = k + 1 < out.count ? out[k + 1].old.lowerBound : old.count
            let nextNew = k + 1 < out.count ? out[k + 1].new.lowerBound : new.count
            if hunk.old.isEmpty, !hunk.new.isEmpty {
                // Added lines move down while the line after them is the same as their first.
                while hunk.new.upperBound < nextNew, hunk.old.upperBound < nextOld, new[hunk.new.upperBound] == new[hunk.new.lowerBound] {
                    hunk.old = (hunk.old.lowerBound + 1)..<(hunk.old.upperBound + 1)
                    hunk.new = (hunk.new.lowerBound + 1)..<(hunk.new.upperBound + 1)
                }
                hunk.newLines = Array(new[hunk.new])
            } else if hunk.new.isEmpty, !hunk.old.isEmpty {
                while hunk.old.upperBound < nextOld, hunk.new.upperBound < nextNew, old[hunk.old.upperBound] == old[hunk.old.lowerBound] {
                    hunk.old = (hunk.old.lowerBound + 1)..<(hunk.old.upperBound + 1)
                    hunk.new = (hunk.new.lowerBound + 1)..<(hunk.new.upperBound + 1)
                }
                hunk.oldLines = Array(old[hunk.old])
            }
            out[k] = hunk
        }
        return out
    }

    private static func chunks(base: [String], ours: [String], theirs: [String]) -> [MergeChunk] {
        let mine = slid(LineDiff.hunks(old: base, new: ours), old: base, new: ours)
        let other = slid(LineDiff.hunks(old: base, new: theirs), old: base, new: theirs)
        var out: [MergeChunk] = []
        var i = 0, j = 0
        // How far each side's line numbers have moved from the base's, after the chunks so far.
        var oursShift = 0, theirsShift = 0
        while i < mine.count || j < other.count {
            var groupOurs: [LineHunk] = [], groupTheirs: [LineHunk] = []
            let lo: Int
            var hi: Int
            // The group starts with whichever change starts first in the base.
            if j >= other.count || (i < mine.count && mine[i].old.lowerBound <= other[j].old.lowerBound) {
                lo = mine[i].old.lowerBound
                hi = mine[i].old.upperBound
                groupOurs.append(mine[i])
                i += 1
            } else {
                lo = other[j].old.lowerBound
                hi = other[j].old.upperBound
                groupTheirs.append(other[j])
                j += 1
            }
            // Every change of either side that overlaps or touches the group joins it, until none does.
            var grew = true
            while grew {
                grew = false
                while i < mine.count, mine[i].old.lowerBound <= hi {
                    hi = max(hi, mine[i].old.upperBound)
                    groupOurs.append(mine[i])
                    i += 1
                    grew = true
                }
                while j < other.count, other[j].old.lowerBound <= hi {
                    hi = max(hi, other[j].old.upperBound)
                    groupTheirs.append(other[j])
                    j += 1
                    grew = true
                }
            }
            func range(_ hunks: [LineHunk], shift: inout Int) -> Range<Int> {
                guard let first = hunks.first, let last = hunks.last else { return (lo + shift)..<(hi + shift) }
                // Lines of the group before the first change and after the last are the base's, moved as far as the
                // changes around them moved them.
                let start = first.new.lowerBound - (first.old.lowerBound - lo)
                let end = last.new.upperBound + (hi - last.old.upperBound)
                shift = last.new.upperBound - last.old.upperBound
                return start..<end
            }
            let oursRange = range(groupOurs, shift: &oursShift)
            let theirsRange = range(groupTheirs, shift: &theirsShift)
            let oursLines = Array(ours[oursRange]), theirsLines = Array(theirs[theirsRange])
            let kind: MergeChunk.Kind
            if groupTheirs.isEmpty { kind = .ours } else if groupOurs.isEmpty { kind = .theirs } else { kind = oursLines == theirsLines ? .same : .conflict }
            out.append(MergeChunk(kind: kind, base: lo..<hi, ours: oursRange, theirs: theirsRange,
                                  baseLines: Array(base[lo..<hi]), oursLines: oursLines, theirsLines: theirsLines))
        }
        return out
    }

    // MARK: The result

    /// The result's lines with each chunk's lines from `content` (by chunk index), and where each chunk sits in them.
    func compose(_ content: (Int) -> [String]) -> (lines: [String], ranges: [Range<Int>]) {
        var lines: [String] = []
        var ranges: [Range<Int>] = []
        var at = 0
        for (index, chunk) in chunks.enumerated() {
            lines += base[at..<chunk.base.lowerBound]
            let start = lines.count
            lines += content(index)
            ranges.append(start..<lines.count)
            at = chunk.base.upperBound
        }
        lines += base[at...]
        return (lines, ranges)
    }

    /// The result as both tools start it: the base, with every change still to be taken (JetBrains' Merge dialog).
    var start: (lines: [String], ranges: [Range<Int>]) { compose { chunks[$0].baseLines } }

    /// Line boundaries that match across yours, the result and theirs: the top and bottom of each chunk, then the
    /// end. Each column scrolls with the others through them (`MergeScroll`).
    func boundaries(result ranges: [Range<Int>], resultCount: Int) -> (ours: [Int], result: [Int], theirs: [Int]) {
        var o = [0], r = [0], t = [0]
        for (chunk, range) in zip(chunks, ranges) {
            o += [chunk.ours.lowerBound, chunk.ours.upperBound]
            r += [range.lowerBound, range.upperBound]
            t += [chunk.theirs.lowerBound, chunk.theirs.upperBound]
        }
        o.append(ours.count)
        r.append(resultCount)
        t.append(theirs.count)
        return (o, r, t)
    }
}

/// Keeps each chunk's place in the result while the user edits it. An edit is turned into whole lines changed
/// (`lineEdit`), trimmed to the lines that really differ, and each chunk's range is moved or stretched by it: lines
/// typed inside a chunk belong to it, lines added just before or after it do not, except into a chunk with no lines
/// (an addition still to take, a deletion taken), which takes what is typed where it is.
enum MergeTracking {
    /// One edit of the characters of `lines` (as `VersionLines.split` gives them; UTF-16 offsets) as whole lines: the
    /// lines it touched before and after, and the lines afterwards.
    static func lineEdit(lines: [String], location: Int, length: Int, replacement: String) -> (hunk: LineHunk, lines: [String]) {
        let starts = VersionLines.starts(lines)
        let total = starts[lines.count] - 1
        let from = min(max(location, 0), total)
        let to = min(from + max(length, 0), total)
        func line(at offset: Int) -> Int {
            var low = 0, high = lines.count - 1
            while low < high {
                let middle = (low + high + 1) / 2
                if starts[middle] <= offset { low = middle } else { high = middle - 1 }
            }
            return low
        }
        let first = line(at: from), last = line(at: to)
        let old = Array(lines[first...last])
        let joined = VersionLines.join(old) as NSString
        let replaced = joined.replacingCharacters(in: NSRange(location: from - starts[first], length: to - from), with: replacement)
        let new = VersionLines.split(replaced)
        var after = lines
        after.replaceSubrange(first...last, with: new)
        return (LineHunk(old: first..<(last + 1), new: first..<(first + new.count), oldLines: old, newLines: new), after)
    }

    /// The lines that really changed: lines alike at the start and end of the edit are left out. Nil when nothing did.
    static func trimmed(_ hunk: LineHunk) -> LineHunk? {
        var oldLines = hunk.oldLines[...], newLines = hunk.newLines[...]
        var prefix = 0
        while let a = oldLines.first, let b = newLines.first, a == b {
            oldLines = oldLines.dropFirst()
            newLines = newLines.dropFirst()
            prefix += 1
        }
        while let a = oldLines.last, let b = newLines.last, a == b {
            oldLines = oldLines.dropLast()
            newLines = newLines.dropLast()
        }
        if oldLines.isEmpty, newLines.isEmpty { return nil }
        let oldStart = hunk.old.lowerBound + prefix, newStart = hunk.new.lowerBound + prefix
        return LineHunk(old: oldStart..<(oldStart + oldLines.count), new: newStart..<(newStart + newLines.count),
                        oldLines: Array(oldLines), newLines: Array(newLines))
    }

    /// Where a chunk's lines are after an edit. `hunk` is the trimmed edit; `editStart` is the first line the edit
    /// touched before trimming, which says whether lines added at the chunk's edge were typed inside it.
    static func map(_ range: Range<Int>, through hunk: LineHunk, editStart: Int) -> Range<Int> {
        let a = hunk.old.lowerBound, b = hunk.old.upperBound
        let delta = hunk.new.count - hunk.old.count
        let s = range.lowerBound, e = range.upperBound
        if a == b { // lines added at `a`
            let inside: Bool
            if s == e { inside = a == s } // a chunk with no lines takes what is added at its place
            else if a == s { inside = editStart >= s && editStart < e } // above its first line: only if typed in it
            else if a == e { inside = editStart >= s && editStart < e } // below its last line: only if typed in it
            else { inside = a > s && a < e }
            if inside { return s..<(e + delta) }
            if a <= s { return (s + delta)..<(e + delta) }
            return range
        }
        // Lines changed or deleted: `a..<b` became `hunk.new`. A chunk the change reaches into takes the new lines
        // on that side.
        let start = s <= a ? s : s >= b ? s + delta : hunk.new.lowerBound
        let end = e <= a ? e : e >= b ? e + delta : hunk.new.upperBound
        return start..<max(start, end)
    }

    /// The ranges after an edit made by an accept: chunk `index` now has `count` lines and the chunks after it move.
    static func replaced(_ index: Int, count: Int, in ranges: [Range<Int>]) -> [Range<Int>] {
        guard ranges.indices.contains(index) else { return ranges }
        let delta = count - ranges[index].count
        return ranges.enumerated().map { k, range in
            if k < index { return range }
            if k == index { return range.lowerBound..<(range.lowerBound + count) }
            return (range.lowerBound + delta)..<(range.upperBound + delta)
        }
    }
}

/// Scrolling the three columns together. Matching points (the top and bottom of each chunk in each column, as
/// offsets from the top) pair up; between two points a column moves in proportion, so a chunk of ten lines on one
/// side passes while two lines of the result do, as in JetBrains' merge.
enum MergeScroll {
    /// The offset in the other column for `y` in this one. `from` and `to` are the matching points, top to bottom,
    /// as many in each; past the last point both columns move alike.
    static func map(_ y: Double, from: [Double], to: [Double]) -> Double {
        guard from.count == to.count, let firstFrom = from.first, let firstTo = to.first else { return y }
        if y <= firstFrom { return firstTo + (y - firstFrom) }
        for k in 0..<(from.count - 1) where y <= from[k + 1] {
            let span = from[k + 1] - from[k]
            guard span > 0 else { continue }
            return to[k] + (y - from[k]) / span * (to[k + 1] - to[k])
        }
        return to[to.count - 1] + (y - from[from.count - 1])
    }
}
