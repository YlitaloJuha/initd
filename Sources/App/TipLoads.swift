import Foundation

/// Detail popovers' slower half: what needs git to find out. Each returns a loader for `.tip(_:load:)`, which runs it
/// off the main thread once the popover shows; the words are `TipText`'s (Core).
enum TipLoads {
    /// The status bar's "↑2 ↓1": the subjects of the commits to push and to pull.
    static func sync(repo: URL, ahead: Int, behind: Int, hasUpstream: Bool, branch: String?) -> @Sendable () async -> TipDetail? {
        {
            let limit = "-n\(TipText.listLimit)"
            let push: [String]
            if hasUpstream {
                push = ahead > 0 ? TipText.subjects(await Shell.run("git", ["log", "--format=%s", limit, "@{upstream}..HEAD"], in: repo).output) : []
            } else {
                // Never pushed: what is not on any remote branch.
                push = TipText.subjects(await Shell.run("git", ["log", "--format=%s", limit, "HEAD", "--not", "--remotes"], in: repo).output)
            }
            let pull = hasUpstream && behind > 0
                ? TipText.subjects(await Shell.run("git", ["log", "--format=%s", limit, "HEAD..@{upstream}"], in: repo).output) : []
            return TipText.sync(ahead: ahead, behind: behind, hasUpstream: hasUpstream, branch: branch, toPush: push, toPull: pull)
        }
    }

    /// A changed file's letter: whether it is staged, and its lines added and removed.
    static func fileStatus(repo: URL, path: String, letter: String) -> @Sendable () async -> TipDetail? {
        {
            if letter == "U" || letter == "?" {
                let lines = (try? String(contentsOf: repo.appendingPathComponent(path), encoding: .utf8))?.split(separator: "\n", omittingEmptySubsequences: false).count
                return TipText.fileStatus(letter, staged: false, added: lines.map { max($0 - 1, 0) }, removed: lines.map { _ in 0 })
            }
            let unstaged = TipText.numstat(await Shell.run("git", ["diff", "--numstat", "--", path], in: repo).output)
            let staged = TipText.numstat(await Shell.run("git", ["diff", "--cached", "--numstat", "--", path], in: repo).output)
            let isStaged: Bool? = staged != nil && unstaged == nil ? true : unstaged != nil && staged == nil ? false : nil
            var tip = TipText.fileStatus(letter, staged: isStaged,
                                         added: (staged?.added ?? 0) + (unstaged?.added ?? 0), removed: (staged?.removed ?? 0) + (unstaged?.removed ?? 0))
            if staged != nil && unstaged != nil { tip = tip.adding(["Partly staged: some changes are in the index"]) }
            return tip
        }
    }

    /// The status bar's "3 changed": how many are staged and untracked.
    static func changes(repo: URL, count: Int) -> @Sendable () async -> TipDetail? {
        {
            let counts = TipText.statusCounts(await Shell.run("git", ["status", "--porcelain", "--untracked-files=all"], in: repo).output)
            return TipText.changes(count, staged: counts.staged, untracked: counts.untracked)
        }
    }

    /// A branch row in the Branches tool window: the subjects of its commits ahead of and behind its upstream.
    static func branchSync(repo: URL, branch: String, upstream: String, base: TipDetail) -> @Sendable () async -> TipDetail? {
        {
            let limit = "-n\(TipText.listLimit)"
            let ahead = TipText.subjects(await Shell.run("git", ["log", "--format=%s", limit, "\(upstream)..\(branch)"], in: repo).output)
            let behind = TipText.subjects(await Shell.run("git", ["log", "--format=%s", limit, "\(branch)..\(upstream)"], in: repo).output)
            var more: [String] = []
            if !ahead.isEmpty { more += ["Not on \(upstream):"] + TipText.bullets(ahead, total: ahead.count) }
            if !behind.isEmpty { more += ["On \(upstream), not here:"] + TipText.bullets(behind, total: behind.count) }
            return base.adding(more)
        }
    }

    /// The toolbar's branch widget: the last commit, its age, and where the branch tracks.
    static func branch(repo: URL, name: String, base: TipDetail) -> @Sendable () async -> TipDetail? {
        {
            let last = await Shell.run("git", ["log", "-1", "--format=%s%n%cr · %an"], in: repo).output
            let upstream = await Shell.run("git", ["rev-parse", "--abbrev-ref", "@{upstream}"], in: repo)
            var lines = TipText.subjects(last).map { $0 }
            if lines.count >= 1 { lines[0] = "Last commit: " + lines[0] }
            lines.append(upstream.ok ? "Tracks " + upstream.output.trimmingCharacters(in: .whitespacesAndNewlines) : "Not pushed yet")
            return base.adding(lines)
        }
    }

    /// A file or folder: its last change, how many commits and by whom. Git runs in the item's own folder, so a file
    /// in a worktree or another repo answers for its own repo.
    static func history(of url: URL, base: TipDetail) -> @Sendable () async -> TipDetail? {
        {
            let isFolder = (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true
            let folder = isFolder ? url : url.deletingLastPathComponent()
            let name = isFolder ? "." : url.lastPathComponent
            let log = await Shell.run("git", ["log", "-n1", "--format=" + FileHistory.logFormat, "--", name], in: folder)
            guard log.ok else { return TipText.history(base, last: nil, commits: 0, authors: [], tracked: false) }
            let count = Int(await Shell.run("git", ["rev-list", "--count", "HEAD", "--", name], in: folder).output
                .trimmingCharacters(in: .whitespacesAndNewlines)) ?? 0
            let authors = FileHistory.authors(await Shell.run("git", ["shortlog", "-sn", "HEAD", "--", name], in: folder).output)
            return TipText.history(base, last: FileHistory.commits(log.output).first, commits: count, authors: authors)
        }
    }

    /// The status bar's line: who last changed the line the cursor is on (as saved on disk).
    static func blame(of url: URL, line: Int, base: TipDetail) -> @Sendable () async -> TipDetail? {
        {
            let result = await Shell.run("git", ["blame", "--porcelain", "-L", "\(line),\(line)", "--", url.lastPathComponent],
                                         in: url.deletingLastPathComponent())
            return TipText.blame(base, line: line, result.ok ? FileHistory.blame(result.output) : nil)
        }
    }
}
