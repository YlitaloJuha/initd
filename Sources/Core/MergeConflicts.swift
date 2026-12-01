import Foundation

/// A file git could not merge on its own (an unmerged path in `git status`), with what each side did to it.
struct ConflictedFile: Equatable, Hashable, Identifiable {
    /// The two letters `git status --porcelain` prints for an unmerged path: what happened in yours, then in theirs.
    enum Kind: String, Equatable, CaseIterable {
        case bothModified = "UU", bothAdded = "AA", deletedByUs = "DU", deletedByThem = "UD", addedByUs = "AU", addedByThem = "UA", bothDeleted = "DD"
    }

    /// Relative to the repo.
    let path: String
    let kind: Kind

    var id: String { path }
    var name: String { (path as NSString).lastPathComponent }
    var folder: String { (path as NSString).deletingLastPathComponent }

    /// The kind for a status line's two letters, or nil when the path is not unmerged.
    static func kind(index: Character, tree: Character) -> Kind? {
        Kind(rawValue: String([index, tree]))
    }

    /// Both sides have the file's text, so it can be merged line by line in the merge view. Otherwise one side
    /// deleted it (or only one side has it), and the choice is the whole file: yours or theirs.
    var canMerge: Bool { kind == .bothModified || kind == .bothAdded }

    /// What happened, in words: "Both changed", "Deleted by them".
    var summary: String {
        switch kind {
        case .bothModified: return "Both changed"
        case .bothAdded: return "Both added"
        case .deletedByUs: return "Deleted by you"
        case .deletedByThem: return "Deleted by them"
        case .addedByUs: return "Added by you"
        case .addedByThem: return "Added by them"
        case .bothDeleted: return "Both deleted"
        }
    }

    /// Whether a side has the file at all.
    func has(_ side: MergeChoice) -> Bool {
        switch side {
        case .yours: return ![.deletedByUs, .addedByThem, .bothDeleted].contains(kind)
        case .theirs: return ![.deletedByThem, .addedByUs, .bothDeleted].contains(kind)
        case .both, .base: return canMerge
        }
    }

    /// The git commands that take one side's whole file and mark the path resolved (JetBrains' Accept Yours and
    /// Accept Theirs): that side's version staged, or the file removed when that side deleted it.
    func acceptCommands(_ side: MergeChoice) -> [[String]] {
        guard side == .yours || side == .theirs else { return [] }
        guard has(side) else { return [["rm", "--quiet", "--", path]] }
        return [["checkout", side == .yours ? "--ours" : "--theirs", "--", path], MergeConflicts.markResolved(path)]
    }
}

/// What git is in the middle of, from the files it keeps in the repo's git folder while it waits for the user.
enum MergeOperation: String, Equatable {
    case merge, rebase, cherryPick, revert

    /// The operation under way, given whether a name exists in the git folder (`git rev-parse --absolute-git-dir`,
    /// which is the worktree's own folder in a worktree). A rebase stopped at a commit also has a REBASE_HEAD; it is
    /// checked first, since a rebase replays commits with cherry-picks.
    static func detect(_ exists: (String) -> Bool) -> MergeOperation? {
        if exists("rebase-merge") || exists("rebase-apply") { return .rebase }
        if exists("MERGE_HEAD") { return .merge }
        if exists("CHERRY_PICK_HEAD") { return .cherryPick }
        if exists("REVERT_HEAD") { return .revert }
        return nil
    }

    /// The ref of the commit being brought in: theirs.
    var head: String {
        switch self {
        case .merge: return "MERGE_HEAD"
        case .rebase: return "REBASE_HEAD"
        case .cherryPick: return "CHERRY_PICK_HEAD"
        case .revert: return "REVERT_HEAD"
        }
    }

    /// "merge", "cherry-pick".
    var noun: String { self == .cherryPick ? "cherry-pick" : rawValue }

    /// "Merging", for the Commit tool window's section.
    var doing: String {
        switch self {
        case .merge: return "Merging"
        case .rebase: return "Rebasing"
        case .cherryPick: return "Cherry-picking"
        case .revert: return "Reverting"
        }
    }

    /// What is left once every conflict is resolved. Nothing here commits or continues: that stays the user's step.
    var finish: String {
        switch self {
        case .merge: return "Commit to finish the merge."
        case .rebase: return "Continue the rebase to finish it: git rebase --continue."
        case .cherryPick: return "Commit to finish the cherry-pick."
        case .revert: return "Commit to finish the revert."
        }
    }

    /// What the Commit tool window says after a commit made while git was in the middle of this.
    var committed: String {
        switch self {
        case .merge: return "Committed: the merge is finished"
        case .rebase: return "Committed. Continue the rebase: git rebase --continue"
        case .cherryPick: return "Committed: the cherry-pick is finished"
        case .revert: return "Committed: the revert is finished"
        }
    }

    /// What yours and theirs are, for the merge view's column headers. In a rebase git's names swap round: yours is
    /// the branch being rebased onto and theirs is your own commit being replayed.
    var sides: (yours: String, theirs: String) {
        switch self {
        case .rebase: return ("The branch you are rebasing onto", "Your commit being replayed")
        case .merge: return ("Your branch", "The branch being merged in")
        case .cherryPick: return ("Your branch", "The commit being picked")
        case .revert: return ("Your branch", "The commit being reverted")
        }
    }

    /// The branch named in a merge's message ("Merge branch 'fix/cart-tax' into main"), for theirs' header.
    static func mergedName(fromMessage message: String) -> String? {
        let first = message.split(separator: "\n", maxSplits: 1).first.map(String.init) ?? ""
        let pattern = #"^Merge (?:remote-tracking branch|branch|commit|tag) '([^']+)'"#
        guard let match = first.range(of: pattern, options: .regularExpression) else { return nil }
        let text = first[match]
        guard let open = text.firstIndex(of: "'"), let close = text.lastIndex(of: "'"), open < close else { return nil }
        return String(text[text.index(after: open)..<close])
    }
}

/// The rules around resolving conflicts that are not about lines: which command marks a file resolved, and what the
/// user is told is left.
enum MergeConflicts {
    /// Marking a file resolved is staging it, as `git add` does after a merge tool. GitPolicy lets `git add` run
    /// without asking (it only stages); the app runs it on the user's click and never commits or continues.
    static func markResolved(_ path: String) -> [String] { ["add", "--", path] }

    /// What the user is told after a file is marked resolved, or above the conflicts list.
    static func progress(_ operation: MergeOperation?, conflictsLeft: Int) -> String {
        if conflictsLeft > 0 {
            return conflictsLeft == 1 ? "1 file still has conflicts." : "\(conflictsLeft) files still have conflicts."
        }
        return "All conflicts resolved. " + (operation?.finish ?? "Commit when you are ready.")
    }

    /// "2 of 5 conflicts", "5 conflicts", "No conflicts".
    static func counter(current: Int?, total: Int) -> String {
        guard total > 0 else { return "No conflicts" }
        let noun = total == 1 ? "conflict" : "conflicts"
        guard let current else { return "\(total) \(noun)" }
        return "\(current + 1) of \(total) \(noun)"
    }

    /// The merge view's summary: what is still to do, or that nothing is.
    static func summary(conflictsLeft: Int, changesLeft: Int, proposed: Int) -> String {
        var parts: [String] = []
        if conflictsLeft > 0 { parts.append(conflictsLeft == 1 ? "1 conflict left" : "\(conflictsLeft) conflicts left") }
        if proposed > 0 { parts.append(proposed == 1 ? "1 answer from Claude to review" : "\(proposed) answers from Claude to review") }
        if changesLeft > 0 { parts.append(changesLeft == 1 ? "1 change not applied" : "\(changesLeft) changes not applied") }
        return parts.isEmpty ? "All conflicts resolved" : parts.joined(separator: " · ")
    }
}

/// Git's conflict markers in a file's text: reading them (how many conflicts an open file still has) and writing
/// them (the conflicts left, as Claude is shown them).
enum ConflictMarkers {
    /// One conflict as markers: its lines (markers included) and each side's lines; `base` only in the diff3 style.
    struct Region: Equatable {
        var lines: Range<Int>
        var ours: [String]
        var base: [String]?
        var theirs: [String]
    }

    private static func marker(_ line: String, _ sign: Character) -> Bool {
        let plain = line.hasSuffix("\r") ? String(line.dropLast()) : line
        let run = String(repeating: sign, count: 7)
        guard plain.hasPrefix(run) else { return false }
        let rest = plain.dropFirst(7)
        // `=======` stands alone; the others may carry a label after a space.
        return sign == "=" ? rest.isEmpty : rest.isEmpty || rest.first == " "
    }

    /// The conflicts marked in `lines`, in order. A region that is not closed is not counted.
    static func parse(_ lines: [String]) -> [Region] {
        var out: [Region] = []
        var index = 0
        while index < lines.count {
            guard marker(lines[index], "<") else { index += 1; continue }
            let start = index
            var ours: [String] = [], base: [String]?, theirs: [String] = []
            var part = 0 // 0 ours, 1 base, 2 theirs
            var closed = false
            index += 1
            while index < lines.count {
                let line = lines[index]
                if marker(line, "<") { break } // a new region before this one closed: drop this one
                if part == 0, marker(line, "|") { part = 1; base = [] }
                else if part < 2, marker(line, "=") { part = 2 }
                else if part == 2, marker(line, ">") { closed = true; index += 1; break }
                else if part == 0 { ours.append(line) }
                else if part == 1 { base?.append(line) }
                else { theirs.append(line) }
                index += 1
            }
            if closed { out.append(Region(lines: start..<index, ours: ours, base: base, theirs: theirs)) }
        }
        return out
    }

    static func count(in text: String) -> Int { parse(VersionLines.split(text)).count }

    /// The result's lines with the chunks in `open` written as conflicts in the diff3 style, each numbered
    /// (`<<<<<<< yours (conflict 2)`), and the other chunks as their lines are now. `content` is a chunk's lines in
    /// the result.
    static func render(_ merge: ThreeWayMerge, result: [String], ranges: [Range<Int>], open: [Int]) -> [String] {
        var out: [String] = []
        var at = 0
        for (number, index) in open.sorted().enumerated() where ranges.indices.contains(index) {
            let range = ranges[index], chunk = merge.chunks[index]
            out += result[at..<range.lowerBound]
            out.append("<<<<<<< yours (conflict \(number + 1))")
            out += chunk.oursLines
            out.append("||||||| base")
            out += chunk.baseLines
            out.append("=======")
            out += chunk.theirsLines
            out.append(">>>>>>> theirs (conflict \(number + 1))")
            at = range.upperBound
        }
        out += result[at...]
        return out
    }
}
