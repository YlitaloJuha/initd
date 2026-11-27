import Foundation

/// The git behind a pull request's diffs and its Check out: plain commands, decided here so they can be tested.
/// Nothing here publishes anything: fetching reads from the remote, switching changes only this working copy.
enum PRGit {
    /// GitHub keeps every pull request's head at `refs/pull/<n>/head`, a fork's included, so this fetch works
    /// whoever's branch it is. `FETCH_HEAD` names what came.
    static func fetchPullHead(_ number: Int) -> [String] {
        ["fetch", "--no-tags", "--quiet", "origin", "refs/pull/\(number)/head"]
    }

    /// A branch of the repo's own remote, by name; also refreshes `origin/<name>`.
    static func fetchBranch(_ name: String) -> [String] {
        ["fetch", "--no-tags", "--quiet", "origin", "refs/heads/\(name)"]
    }

    /// Succeeds when the commit is here already, so nothing needs fetching.
    static func hasCommit(_ oid: String) -> [String] {
        ["cat-file", "-e", oid + "^{commit}"]
    }

    /// The commit the last fetch brought.
    static let fetched = ["rev-parse", "--verify", "--quiet", "FETCH_HEAD^{commit}"]

    /// One file's changes as the pull request has them: from where the branch left its base to its head, the same
    /// three-dot diff GitHub shows.
    static func diff(base: String, head: String, path: String) -> [String] {
        ["diff", "--no-color", "\(base)...\(head)", "--", path]
    }

    /// How to get each side of the diff: the commit GitHub named when it is here, else a fetch. The head is fetched
    /// by its pull request ref first (forks too) and by branch name if the remote has no such ref; the base by name.
    enum Source: Equatable {
        case commit(String)
        case fetch([[String]])
    }

    static func headSource(number: Int, head: String, oid: String, present: Bool) -> Source {
        if present, !oid.isEmpty { return .commit(oid) }
        return .fetch([fetchPullHead(number)] + (head.isEmpty ? [] : [fetchBranch(head)]))
    }

    static func baseSource(base: String, oid: String, present: Bool) -> Source {
        if present, !oid.isEmpty { return .commit(oid) }
        return .fetch([fetchBranch(base)])
    }

    // MARK: Check out

    /// The local branch a pull request is checked out to: its own name when it is this repo's branch; `pr/<n>` for a
    /// fork's, whose name could clash with one of yours.
    static func localBranch(number: Int, head: String, crossRepository: Bool) -> String {
        crossRepository || head.isEmpty ? "pr/\(number)" : head
    }

    /// The commands for Check out, in order, as JetBrains does it: fetch the branch, then switch to your branch of
    /// that name when you have one, else make one that tracks it. Your uncommitted changes go along with you, and
    /// git stops without changing anything when they would clash.
    static func checkout(number: Int, head: String, crossRepository: Bool, existsLocally: Bool) -> [[String]] {
        let local = localBranch(number: number, head: head, crossRepository: crossRepository)
        if crossRepository || head.isEmpty {
            return [fetchPullHead(number), existsLocally ? ["switch", local] : ["switch", "-c", local, "FETCH_HEAD"]]
        }
        return [
            ["fetch", "--no-tags", "--quiet", "origin", head],
            existsLocally ? ["switch", local] : ["switch", "-c", local, "--track", "origin/" + head],
        ]
    }

    /// Succeeds when the local branch exists.
    static func branchExists(_ name: String) -> [String] {
        ["rev-parse", "--verify", "--quiet", "refs/heads/\(name)"]
    }
}
