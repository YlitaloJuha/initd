import Foundation

/// What can be done to a branch from the Branches tool window.
enum BranchAction: String, CaseIterable {
    case checkout, newBranch, showCommits, compare, update, push, rename, delete

    /// As the row's context menu and VoiceOver name it.
    var title: String {
        switch self {
        case .checkout: return "Checkout"
        case .newBranch: return "New Branch from Here…"
        case .showCommits: return "Show Commits"
        case .compare: return "Compare with Current"
        case .update: return "Update"
        case .push: return "Push"
        case .rename: return "Rename…"
        case .delete: return "Delete…"
        }
    }
}

/// What the Branches tool window knows about where it acts, for deciding what waits.
struct BranchContext: Equatable {
    /// A turn runs in this repo. Checkout, update, delete and push wait: a half-done edit or commit would go with them.
    var claudeWorking = false
    /// The working copy is a session's own worktree, which stays on its branch (`SessionWorktree`).
    var sessionWorktree = false
    /// A push is running in this working copy.
    var pushing = false
    /// The working copy's folder, to tell a branch checked out here from one checked out in another worktree.
    var place = ""
}

/// The rules for branch actions and the git arguments for each. Rules that must hold are code: a checkout is never
/// forced, and an unmerged branch is force-deleted only when the user ticked the box that says so.
enum BranchCommand {
    static let claudeWorking = "Waits while Claude works in this repo"

    /// The actions a branch offers, in menu order. Update is for the current branch; push, rename and delete for local ones.
    static func actions(for ref: BranchRef) -> [BranchAction] {
        var actions: [BranchAction] = [.checkout, .newBranch, .showCommits, .compare]
        if ref.isCurrent { actions.append(.update) }
        if !ref.isRemote { actions += [.push, .rename, .delete] }
        return actions
    }

    /// Why an action can't run now, in a few words for its tooltip; nil when it can.
    static func reason(_ action: BranchAction, for ref: BranchRef, in context: BranchContext) -> String? {
        let elsewhere = !ref.isRemote && ref.worktree.map { ReaderPaths.normal($0) != ReaderPaths.normal(context.place) } == true
        switch action {
        case .checkout:
            if ref.isCurrent { return "Already checked out" }
            if context.sessionWorktree { return "This session's worktree stays on its own branch" }
            if elsewhere { return "Checked out in another worktree" }
            return context.claudeWorking ? claudeWorking : nil
        case .newBranch:
            return nil
        case .showCommits, .compare:
            return ref.isCurrent ? "This is the current branch" : nil
        case .update:
            if !ref.isCurrent { return "Only the current branch updates" }
            if ref.upstream == nil { return "No upstream to update from" }
            if ref.upstreamGone { return "Its upstream was deleted on the remote" }
            return context.claudeWorking ? claudeWorking : nil
        case .push:
            if ref.isRemote { return "Already on the remote" }
            if context.claudeWorking { return claudeWorking }
            return context.pushing ? "A push is running" : nil
        case .rename:
            if ref.isRemote { return "Remote branches are renamed on the remote" }
            if ref.isCurrent && context.sessionWorktree { return "A session works on this branch" }
            return elsewhere ? "Checked out in another worktree" : nil
        case .delete:
            if ref.isRemote { return "Remote branches are deleted on the remote" }
            if ref.isCurrent { return "The current branch can't be deleted" }
            if elsewhere { return "Checked out in another worktree" }
            return context.claudeWorking ? claudeWorking : nil
        }
    }

    // MARK: Git arguments

    /// A local branch by name. A remote one gets a local branch that tracks it, unless one by that name exists:
    /// then that is checked out. Never `--force`: when local changes are in the way, git refuses and says why.
    static func checkout(_ ref: BranchRef, localNames: Set<String>) -> [String] {
        guard ref.isRemote else { return ["switch", ref.name] }
        return localNames.contains(ref.shortName) ? ["switch", ref.shortName] : ["switch", "--track", ref.name]
    }

    /// A new branch from `start`. `--no-track`: a branch made from `origin/main` must not push to it; its first push
    /// sets its own upstream (`Push`).
    static func create(_ name: String, from start: String, checkout: Bool) -> [String] {
        checkout ? ["switch", "--no-track", "-c", name, start] : ["branch", "--no-track", name, start]
    }

    static func rename(_ old: String, to new: String) -> [String] {
        ["branch", "-m", old, new]
    }

    /// `-d` lets git refuse a branch whose commits would be lost; `-D` only for an unmerged branch whose box was ticked.
    static func delete(_ name: String, unmerged: Int, force: Bool) -> [String] {
        ["branch", unmerged > 0 && force ? "-D" : "-d", name]
    }

    static let update = ["pull", "--ff-only"]
    static let fetch = ["fetch", "--all", "--prune"]

    /// The most commits a folded-out branch shows.
    static let commitLimit = 50

    /// The branch's commits that the current branch doesn't have, newest first; one more than shown, to know there are more.
    static func commits(of ref: String) -> [String] {
        ["log", BranchCommits.format, "-n", "\(commitLimit + 1)", "HEAD..\(ref)", "--"]
    }

    /// How many of the branch's commits the current branch doesn't have: none means it is merged.
    static func unmerged(_ ref: String) -> [String] {
        ["rev-list", "--count", "HEAD..\(ref)"]
    }

    /// The files that differ between the current branch and this one.
    static func compare(with ref: String) -> [String] {
        ["diff", "--name-status", "-z", "-M", "HEAD", ref, "--"]
    }

    /// The files one commit changed against its first parent, as `DiffSubject` diffs them: a first commit adds all
    /// of its files, a merge shows what it brought in.
    static func commitFiles(_ hash: String) -> [String] {
        ["show", "--format=", "--name-status", "-z", "-M", "--diff-merges=first-parent", hash, "--"]
    }

    // MARK: Words

    /// The heading over a folded-out branch: "3 commits beyond main", "No commits beyond main".
    /// The line over a branch's folded-out commits, short enough for a row three levels in: "1 commit ahead".
    /// The current branch's name is in `commitsDetail`, the line's tooltip.
    static func commitsHeading(_ count: Int, more: Bool) -> String {
        switch count {
        case 0: return "No commits ahead"
        case 1: return "1 commit ahead"
        default: return "\(more ? "Latest \(count)" : "\(count)") commits ahead"
        }
    }

    /// "1 commit ahead of main": the heading's tooltip, naming the branch it is counted against.
    static func commitsDetail(_ count: Int, more: Bool, current: String) -> String {
        count == 0 ? "No commits that \(current) does not have" : commitsHeading(count, more: more) + " of \(current)"
    }

    /// "2 files differ", "Same files": the line over a comparison's files; `filesDetail` names the branch.
    static func filesHeading(_ count: Int) -> String {
        switch count {
        case 0: return "Same files"
        case 1: return "1 file differs"
        default: return "\(count) files differ"
        }
    }

    /// "2 files differ from main", "Same files as main".
    static func filesDetail(_ count: Int, current: String) -> String {
        count == 0 ? "Same files as \(current)" : filesHeading(count) + " from \(current)"
    }

    /// What the delete dialog says about the branch's commits.
    static func deleteDetail(_ name: String, unmerged: Int, current: String) -> String {
        switch unmerged {
        case 0: return "Its commits are all in \(current), so nothing is lost."
        case 1: return "1 commit on \(name) isn't in \(current). Git keeps the branch unless you tick the box."
        default: return "\(unmerged) commits on \(name) aren't in \(current). Git keeps the branch unless you tick the box."
        }
    }

    /// The box an unmerged branch needs ticked before it is force-deleted.
    static func forceDeleteBox(unmerged: Int) -> String {
        "Delete it anyway and lose \(unmerged == 1 ? "that commit" : "those \(unmerged) commits") unless another branch has them"
    }
}
