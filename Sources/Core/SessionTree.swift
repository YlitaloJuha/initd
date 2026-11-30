import Foundation

/// What a session has changed so far, kept on its record so the Agent Sessions tool window can show its files and
/// line counts without reading its transcript again. Worked out from the git snapshots every turn already takes
/// (`TurnRecord`): from the tree before the session's first changing turn to the tree after its latest turn, for
/// the files its turns touched. Files changed back to how they were drop off the list but stay `touched`, so a later
/// change to them shows again.
struct SessionChanges: Codable, Equatable {
    /// The tree before the first turn that changed something.
    var from: String
    /// The tree after the latest turn.
    var to: String
    /// Every repo path a turn of this session changed, in the order first touched.
    var touched: [String]
    /// The files that differ between `from` and `to`, with their line counts.
    var files: [TurnFile]

    var added: Int { files.compactMap(\.added).reduce(0, +) }
    var removed: Int { files.compactMap(\.removed).reduce(0, +) }

    /// What to ask git after a turn: the trees to compare and the paths to compare them for. Nil when the turn has
    /// nothing to add (no snapshots, or nothing touched so far), and the record keeps what it had.
    static func next(after turn: TurnRecord, previous: SessionChanges?) -> (from: String, to: String, paths: [String])? {
        guard let to = turn.endTree, let from = previous?.from ?? turn.startTree else { return nil }
        var paths = previous?.touched ?? []
        for file in turn.files where !file.outsideRepo && !paths.contains(file.path) { paths.append(file.path) }
        guard !paths.isEmpty else { return nil }
        return (from, to, paths)
    }

    /// The changes from git's answers for `next`: `git diff --numstat --no-renames` and `--name-status`.
    static func make(from: String, to: String, paths: [String], numstat: String, nameStatus: String) -> SessionChanges {
        let statuses = TurnBuilder.nameStatus(nameStatus)
        let files = TurnBuilder.numstat(numstat).map { entry in
            TurnFile(path: entry.path, change: statuses[entry.path] ?? .modified, added: entry.added, removed: entry.removed, byTool: true)
        }
        return SessionChanges(from: from, to: to, touched: paths, files: files)
    }
}

/// The Agent Sessions tool window, JetBrains Air style: the workspace's sessions grouped by project, each with its
/// state, title, line counts, cost and age, folding out to the files it changed. The tabs above the conversation are
/// the sessions that are open; this tree is the overview. Grouping, order and the words are decided here.
enum SessionTree {
    struct Project: Equatable {
        /// The repo's folder (`Repo.id`).
        let repo: String
        let name: String
        /// Open sessions, in the order of their tabs (`SessionTabs.open`).
        let sessions: [SessionRecord]
        /// Put aside, most recently used first.
        let putAside: [SessionRecord]
    }

    /// Every repo of the workspace with sessions: the selected one first (with its draft, when that is in front),
    /// then the others by the session used most recently in each, newest first. `repos` are id and name, in the
    /// workspace's order (the tie-break). `filter` keeps the sessions whose title holds it, any case.
    static func projects(_ records: [SessionRecord], repos: [(id: String, name: String)], selected: String?, current: String?,
                         filter: String = "") -> [Project] {
        let words = filter.trimmingCharacters(in: .whitespaces)
        func keeps(_ record: SessionRecord) -> Bool {
            words.isEmpty || record.displayTitle.range(of: words, options: [.caseInsensitive, .diacriticInsensitive]) != nil
        }
        let found = repos.enumerated().compactMap { index, repo -> (Project, Date, Int)? in
            let open = SessionTabs.open(records, repo: repo.id, current: repo.id == selected ? current : nil).filter(keeps)
            let aside = SessionTabs.putAside(records, repo: repo.id).filter(keeps)
            guard !open.isEmpty || !aside.isEmpty else { return nil }
            let latest = (open + aside).map(\.lastUsed).max() ?? .distantPast
            return (Project(repo: repo.id, name: repo.name, sessions: open, putAside: aside), latest, index)
        }
        return found.sorted { a, b in
            if (a.0.repo == selected) != (b.0.repo == selected) { return a.0.repo == selected }
            return (a.1, -a.2) > (b.1, -b.2)
        }.map(\.0)
    }

    /// "now", "12m ago", "3h ago", "1d ago", "2w ago", "4mo ago", "1y ago": how long since the session was last used.
    static func age(_ date: Date, now: Date = Date()) -> String {
        let seconds = max(0, now.timeIntervalSince(date))
        let minutes = Int(seconds / 60)
        let hours = minutes / 60
        let days = hours / 24
        if minutes < 1 { return "now" }
        if hours < 1 { return "\(minutes)m ago" }
        if days < 1 { return "\(hours)h ago" }
        if days < 14 { return "\(days)d ago" }
        if days < 60 { return "\(days / 7)w ago" }
        if days < 365 { return "\(days / 30)mo ago" }
        return "\(days / 365)y ago"
    }

    /// "$0.14": the cost the tabs' tooltips and the chat show (`SessionCost.label`); nil when there is none.
    static func cost(_ record: SessionRecord) -> String? {
        SessionCost.label(record.costUSD)
    }

    /// "+12" and "−3" for the row, nil when the session changed no lines.
    static func lines(_ record: SessionRecord) -> (added: String, removed: String)? {
        guard let changes = record.changes, changes.added + changes.removed > 0 else { return nil }
        return ("+\(changes.added)", "−\(changes.removed)")
    }

    /// The row's name for VoiceOver and `scripts/press.swift`: "Session: Fix the cart, Working, +12 −3, $0.14, 2h ago".
    static func label(_ record: SessionRecord, state: NeedsYou.State, now: Date = Date()) -> String {
        var parts = ["Session: " + record.displayTitle]
        if !state.line.isEmpty { parts.append(state.line) }
        if let lines = lines(record) { parts.append(lines.added + " " + lines.removed) }
        if let cost = cost(record) { parts.append(cost) }
        parts.append(age(record.lastUsed, now: now))
        return parts.joined(separator: ", ")
    }

    /// The session's diff of one of its files: from before its first change to after its latest turn.
    static func diff(_ file: TurnFile, of record: SessionRecord) -> DiffSubject? {
        guard let changes = record.changes else { return nil }
        return DiffSubject(.session(from: changes.from, to: changes.to, title: record.displayTitle), file: file.path)
    }
}
