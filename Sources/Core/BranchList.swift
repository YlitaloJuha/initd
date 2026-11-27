import Foundation

/// A branch as the Branches tool window lists it, read from `git for-each-ref` (`BranchList.refsArguments`).
struct BranchRef: Equatable, Identifiable {
    /// `refs/heads/feat/x` or `refs/remotes/origin/feat/x`.
    let ref: String
    /// What git takes as the name: `feat/x` for a local branch, `origin/feat/x` for a remote one.
    let name: String
    /// The remote it is on; nil for a local branch.
    let remote: String?
    let sha: String
    let isCurrent: Bool
    /// A local branch's upstream, as `origin/feat/x`.
    let upstream: String?
    /// Commits the local branch has that its upstream hasn't, and the other way round.
    let ahead: Int
    let behind: Int
    /// The upstream was deleted on the remote.
    let upstreamGone: Bool
    /// The worktree that has this branch checked out, if any (the repo's own folder counts).
    let worktree: String?
    /// "3 days ago".
    let age: String
    let subject: String

    var id: String { ref }
    var isRemote: Bool { remote != nil }
    /// The name without its remote: `feat/x` for `origin/feat/x`.
    var shortName: String { remote.map { String(name.dropFirst($0.count + 1)) } ?? name }
}

/// A working copy of the repo, from `git worktree list --porcelain`. The first is the repo's own folder.
struct Worktree: Equatable, Identifiable {
    let path: String
    let head: String
    /// `feat/x`; nil when the worktree is on a detached HEAD.
    let branch: String?
    let isMain: Bool
    let isLocked: Bool
    /// Its folder is gone; `git worktree prune` would forget it.
    let isPrunable: Bool

    var id: String { path }
}

/// A file that differs between two branches, from `git diff --name-status -z`.
struct FileDifference: Equatable, Identifiable {
    /// One letter: A added, D deleted, M modified, R renamed, C copied, T type changed.
    let status: String
    let path: String
    /// The name it had before a rename or copy.
    let oldPath: String?

    var id: String { path }
    var name: String { (path as NSString).lastPathComponent }
    var folder: String { (path as NSString).deletingLastPathComponent }
}

/// The Branches tool window's facts: parsing what git prints, grouping and filtering it. `Shell.run` runs git, on
/// the user's click; the arguments are here so they can be tested (`BranchCommand`).
enum BranchList {
    /// Fields split by the unit separator and records by the record separator, so a subject can hold anything.
    static let refsFormat = ["%(refname)", "%(objectname)", "%(HEAD)", "%(upstream:short)", "%(upstream:track,nobracket)",
                             "%(worktreepath)", "%(committerdate:relative)", "%(subject)"].joined(separator: "%1f") + "%1e"
    static let refsArguments = ["for-each-ref", "--format=" + refsFormat, "refs/heads", "refs/remotes"]
    static let remotesArguments = ["remote"]
    static let worktreesArguments = ["worktree", "list", "--porcelain"]

    /// Every branch in `refsArguments`' output. `remotes` (from `git remote`) tells a remote whose name has a slash
    /// from a branch whose name has one. Remotes' HEAD pointers are left out: they are not branches.
    static func refs(_ output: String, remotes: [String]) -> [BranchRef] {
        output.split(separator: "\u{1e}").compactMap { record in
            let fields = record.trimmingCharacters(in: .newlines).split(separator: "\u{1f}", omittingEmptySubsequences: false).map(String.init)
            guard fields.count >= 8 else { return nil }
            let ref = fields[0]
            let name: String
            var remote: String?
            if ref.hasPrefix("refs/heads/") {
                name = String(ref.dropFirst("refs/heads/".count))
            } else if ref.hasPrefix("refs/remotes/") {
                name = String(ref.dropFirst("refs/remotes/".count))
                let owner = remotes.filter { name.hasPrefix($0 + "/") }.max { $0.count < $1.count }
                remote = owner ?? name.split(separator: "/").first.map(String.init)
                guard let remote, name.count > remote.count + 1, name.dropFirst(remote.count + 1) != "HEAD" else { return nil }
            } else {
                return nil
            }
            let track = tracking(fields[4])
            return BranchRef(ref: ref, name: name, remote: remote, sha: fields[1], isCurrent: fields[2] == "*",
                             upstream: fields[3].isEmpty ? nil : fields[3], ahead: track.ahead, behind: track.behind, upstreamGone: track.gone,
                             worktree: fields[5].isEmpty ? nil : fields[5], age: fields[6], subject: fields[7])
        }
    }

    /// `%(upstream:track,nobracket)`: "ahead 2, behind 1", "ahead 2", "behind 1", "gone", or nothing when in step.
    static func tracking(_ text: String) -> (ahead: Int, behind: Int, gone: Bool) {
        var ahead = 0, behind = 0
        for part in text.split(separator: ",") {
            let words = part.split(separator: " ")
            guard words.count == 2, let count = Int(words[1]) else { continue }
            if words[0] == "ahead" { ahead = count } else if words[0] == "behind" { behind = count }
        }
        return (ahead, behind, text.trimmingCharacters(in: .whitespaces) == "gone")
    }

    /// The remotes, one a line, from `git remote`.
    static func remotes(_ output: String) -> [String] {
        output.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }

    /// Worktrees from `git worktree list --porcelain`: one block of lines each, blank lines between. Bare entries
    /// have no files to show and are left out.
    static func worktrees(_ porcelain: String) -> [Worktree] {
        var found: [Worktree] = []
        let blocks = porcelain.components(separatedBy: "\n\n").filter { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
        for (index, block) in blocks.enumerated() {
            var path: String?, head = "", branch: String?, bare = false, locked = false, prunable = false
            for line in block.split(whereSeparator: \.isNewline) {
                let (key, value) = split(String(line))
                switch key {
                case "worktree": path = value
                case "HEAD": head = value
                case "branch": branch = value.hasPrefix("refs/heads/") ? String(value.dropFirst("refs/heads/".count)) : value
                case "bare": bare = true
                case "locked": locked = true
                case "prunable": prunable = true
                default: break
                }
            }
            guard let path, !bare else { continue }
            // git lists the repo's own folder first.
            found.append(Worktree(path: path, head: head, branch: branch, isMain: index == 0, isLocked: locked, isPrunable: prunable))
        }
        return found
    }

    private static func split(_ line: String) -> (String, String) {
        guard let space = line.firstIndex(of: " ") else { return (line, "") }
        return (String(line[..<space]), String(line[line.index(after: space)...]))
    }

    /// Files from `git diff --name-status -z`: a status, then one path, or two after a rename or copy, each ended by NUL.
    static func differences(_ output: String) -> [FileDifference] {
        let fields = output.split(separator: "\0", omittingEmptySubsequences: false).map(String.init)
        var found: [FileDifference] = []
        var index = 0
        while index < fields.count {
            let status = fields[index].trimmingCharacters(in: .whitespacesAndNewlines)
            guard let letter = status.first, letter.isLetter else { index += 1; continue }
            let paired = letter == "R" || letter == "C"
            guard index + (paired ? 2 : 1) < fields.count else { break }
            if paired {
                found.append(FileDifference(status: String(letter), path: fields[index + 2], oldPath: fields[index + 1]))
                index += 3
            } else {
                found.append(FileDifference(status: String(letter), path: fields[index + 1], oldPath: nil))
                index += 2
            }
        }
        return found
    }

    // MARK: Groups

    /// The tool window's three groups, with `filter` applied.
    struct Groups: Equatable {
        struct Remote: Equatable {
            let name: String
            let branches: [BranchRef]
        }

        var local: [BranchRef]
        var remotes: [Remote]
        var worktrees: [Worktree]

        var remoteCount: Int { remotes.reduce(0) { $0 + $1.branches.count } }
        var isEmpty: Bool { local.isEmpty && remotes.isEmpty && worktrees.isEmpty }
    }

    /// Local branches by name, then each remote's in the order `git remote` lists them, then the worktrees with the
    /// repo's own folder first. A filter keeps what contains it, ignoring case: a branch by its name (a remote one
    /// by its name with or without the remote), a worktree by its branch or folder.
    static func groups(_ refs: [BranchRef], worktrees: [Worktree], remotes: [String], filter: String) -> Groups {
        let query = filter.trimmingCharacters(in: .whitespacesAndNewlines)
        func matches(_ texts: String...) -> Bool {
            query.isEmpty || texts.contains { $0.range(of: query, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
        }
        let byName: (BranchRef, BranchRef) -> Bool = { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        let local = refs.filter { !$0.isRemote && matches($0.name) }.sorted(by: byName)
        let remote = refs.filter { $0.isRemote && matches($0.name) }
        let named = remotes + Set(remote.compactMap(\.remote)).subtracting(remotes).sorted()
        let groups = named.compactMap { name -> Groups.Remote? in
            let branches = remote.filter { $0.remote == name }.sorted { $0.shortName.localizedStandardCompare($1.shortName) == .orderedAscending }
            return branches.isEmpty ? nil : Groups.Remote(name: name, branches: branches)
        }
        let trees = worktrees.filter { matches($0.branch ?? "", ($0.path as NSString).lastPathComponent) }
        return Groups(local: local, remotes: groups, worktrees: trees)
    }

    // MARK: Worktrees and sessions

    /// The sessions that work in a folder, most recently used first: for a worktree, the session on its branch; for
    /// the repo's own folder, the sessions without a folder of their own. Put-aside sessions, drafts and read-only
    /// sessions (they look at someone else's branch, not at what the folder has checked out) don't count.
    static func sessions(in folder: String, among records: [SessionRecord]) -> [SessionRecord] {
        let place = ReaderPaths.normal(folder)
        return records.filter { !$0.archived && !$0.isEmpty && !$0.isReadOnly && ReaderPaths.normal($0.workingCopy) == place }
            .sorted(by: SessionOrder.newestFirst)
    }

    /// Who lives in a worktree, in a few words: the session's title, "Fix totals and 2 more", or nil for nobody.
    static func occupants(_ sessions: [SessionRecord]) -> String? {
        guard let first = sessions.first else { return nil }
        return sessions.count == 1 ? first.displayTitle : "\(first.displayTitle) and \(sessions.count - 1) more"
    }

    /// A worktree's folder as the list shows it: inside the repo, its path there (`.claude/worktrees/fix-totals`);
    /// the repo's own folder by its name; anywhere else with the home folder as `~`.
    static func displayPath(_ path: String, repo: String, home: String = NSHomeDirectory()) -> String {
        let path = ReaderPaths.normal(path), repo = ReaderPaths.normal(repo)
        if path == repo { return (repo as NSString).lastPathComponent }
        if let inside = ReaderPaths.relative(path, to: repo) { return inside }
        let home = ReaderPaths.normal(home)
        if let inside = ReaderPaths.relative(path, to: home) { return "~/" + inside }
        return path
    }

    /// A worktree's folder split as a file row splits a path: its name, then where it is (`displayPath`'s folder),
    /// so a narrow list cuts the where, never the name. The repo's own folder has no where.
    static func folderLabel(_ path: String, repo: String, home: String = NSHomeDirectory()) -> (name: String, location: String) {
        let shown = displayPath(path, repo: repo, home: home)
        let name = (ReaderPaths.normal(path) as NSString).lastPathComponent
        guard shown != name else { return (name, "") }
        return (name, (shown as NSString).deletingLastPathComponent)
    }

    // MARK: Words

    /// "↑2 ↓1": how far a local branch is from its upstream; empty when in step or without one.
    static func aheadBehind(_ ref: BranchRef) -> String {
        [ref.ahead > 0 ? "↑\(ref.ahead)" : nil, ref.behind > 0 ? "↓\(ref.behind)" : nil].compactMap { $0 }.joined(separator: " ")
    }

    /// The same in a sentence, for the tooltip and VoiceOver.
    static func upstreamSentence(_ ref: BranchRef) -> String? {
        guard !ref.isRemote else { return nil }
        guard let upstream = ref.upstream else { return "Not pushed yet" }
        if ref.upstreamGone { return "\(upstream) was deleted on the remote" }
        func commits(_ count: Int) -> String { count == 1 ? "1 commit" : "\(count) commits" }
        switch (ref.ahead, ref.behind) {
        case (0, 0): return "Up to date with \(upstream)"
        case (let ahead, 0): return "\(commits(ahead)) to push to \(upstream)"
        case (0, let behind): return "\(commits(behind)) to pull from \(upstream)"
        case (let ahead, let behind): return "\(commits(ahead)) to push and \(behind) to pull, against \(upstream)"
        }
    }

    /// What git said when it refused, plainly: its hints and "error:" or "fatal:" prefixes left out, file lists kept.
    static func message(_ stderr: String, limit: Int = 8) -> String {
        let lines = stderr.split(whereSeparator: \.isNewline).map(String.init)
            .filter { !$0.hasPrefix("hint:") }
            .map { line -> String in
                var line = line
                for prefix in ["error: ", "fatal: "] where line.hasPrefix(prefix) { line = String(line.dropFirst(prefix.count)) }
                return line.hasPrefix("\t") ? "    " + line.trimmingCharacters(in: .whitespaces) : line.trimmingCharacters(in: .whitespaces)
            }
            .filter { !$0.isEmpty && $0 != "Aborting" }
        guard !lines.isEmpty else { return "Git didn't say why." }
        let shown = lines.prefix(limit)
        return shown.joined(separator: "\n") + (lines.count > limit ? "\n…" : "")
    }
}
