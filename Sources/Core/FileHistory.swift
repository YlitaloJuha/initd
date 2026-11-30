import Foundation

/// A file's history as git tells it, for the popovers on files (the tree, the editor's tabs, the status bar's path)
/// and on the status bar's line: who changed it last and when, how often, by whom, and who last changed the line the
/// cursor is on. The git output is read here so it can be tested; `TipLoads` asks git, off the main thread.
enum FileHistory {
    struct Commit: Equatable {
        let hash: String
        let author: String
        let date: Date
        let subject: String
    }

    /// What one line's blame says. `uncommitted` when the line was changed since the last commit.
    struct Blame: Equatable {
        let commit: Commit?
        var uncommitted: Bool { commit == nil }
    }

    /// `git log --format=` for `commits(_:)`: short hash, author, author time, subject, split by the unit separator.
    static let logFormat = "%h%x1f%an%x1f%at%x1f%s"

    static func commits(_ output: String) -> [Commit] {
        output.split(separator: "\n").compactMap { line in
            let parts = line.split(separator: "\u{1f}", maxSplits: 3, omittingEmptySubsequences: false).map(String.init)
            guard parts.count == 4, let seconds = TimeInterval(parts[2]) else { return nil }
            return Commit(hash: parts[0], author: parts[1], date: Date(timeIntervalSince1970: seconds), subject: parts[3])
        }
    }

    /// `git shortlog -sn HEAD -- <path>`: "    12\tAiko" a line, most commits first.
    static func authors(_ output: String) -> [(name: String, commits: Int)] {
        output.split(separator: "\n").compactMap { line in
            let parts = line.trimmingCharacters(in: .whitespaces).split(separator: "\t", maxSplits: 1).map(String.init)
            guard parts.count == 2, let count = Int(parts[0].trimmingCharacters(in: .whitespaces)) else { return nil }
            return (parts[1], count)
        }
    }

    /// `git blame --porcelain -L n,n -- <path>`: the line's commit, or uncommitted (git's all-zero hash). Nil when
    /// git said nothing usable (not a repo, the line is past the file's end).
    static func blame(_ porcelain: String) -> Blame? {
        let lines = porcelain.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        guard let header = lines.first?.split(separator: " ").first, header.count >= 7,
              header.allSatisfy({ $0.isHexDigit }) else { return nil }
        if header.allSatisfy({ $0 == "0" }) { return Blame(commit: nil) }
        func field(_ name: String) -> String? {
            lines.first { $0.hasPrefix(name + " ") }.map { String($0.dropFirst(name.count + 1)) }
        }
        guard let author = field("author"), let time = field("author-time").flatMap(TimeInterval.init) else { return nil }
        return Blame(commit: Commit(hash: String(header.prefix(7)), author: author, date: Date(timeIntervalSince1970: time),
                                    subject: field("summary") ?? ""))
    }
}

extension TipText {
    /// How many authors a file's popover names before "and 2 others".
    static let authorLimit = 3

    /// A file's popover with its history added: the last change, then how many commits and by whom. A file git has
    /// no commits for says so; outside a repo (`tracked` false) nothing is added.
    static func history(_ base: TipDetail, last: FileHistory.Commit?, commits: Int, authors: [(name: String, commits: Int)],
                        tracked: Bool = true, now: Date = Date()) -> TipDetail {
        guard tracked else { return base }
        guard let last else { return base.adding(["Not committed yet"]) }
        var lines = ["Last changed \(SessionTree.age(last.date, now: now)) by \(last.author)",
                     "· \(last.subject) (\(last.hash))"]
        if commits > 0 {
            var line = count(commits, "commit")
            let named = authors.prefix(authorLimit).map { "\($0.name) (\($0.commits))" }
            if authors.count > 1 {
                line += " by " + named.joined(separator: ", ")
                if authors.count > authorLimit { line += " and \(count(authors.count - authorLimit, "other"))" }
            }
            lines.append(line)
        }
        return base.adding(lines)
    }

    /// The status bar's line with its blame added: who last changed the line the cursor is on, and in what commit.
    static func blame(_ base: TipDetail, line: Int, _ blame: FileHistory.Blame?, now: Date = Date()) -> TipDetail {
        guard let blame else { return base }
        guard let commit = blame.commit else { return base.adding(["Line \(line) has changes not committed yet"]) }
        return base.adding(["Line \(line) last changed \(SessionTree.age(commit.date, now: now)) by \(commit.author)",
                            "· \(commit.subject) (\(commit.hash))"])
    }
}
