import Foundation

/// The Commit tool window's rules, JetBrains style: changed files with ticks, grouped into Changes and Unversioned
/// Files, a message, and Commit (or Commit and Push) for the ticked files only. Plain git, run by the app on the
/// user's click: nothing here asks Claude, and nothing is pushed unless the user chose Commit and Push.
enum CommitPlan {
    /// A changed file as `git status` reports it: M modified, A added, D deleted, R renamed, U untracked.
    struct File: Hashable {
        let path: String
        let status: String
    }

    enum Group: String, CaseIterable {
        case changes, unversioned

        var title: String { self == .changes ? "Changes" : "Unversioned Files" }

        static func of(_ status: String) -> Group { status == "U" ? .unversioned : .changes }
    }

    /// How a group's box reads: every file ticked, some, or none.
    enum Tick: Equatable { case all, some, none }

    /// Tracked changes start ticked; unversioned files do not, as in JetBrains: they may be build output.
    static func startsTicked(_ file: File) -> Bool { Group.of(file.status) == .changes }

    static func tick(of files: [File], ticked: Set<String>) -> Tick {
        let count = files.filter { ticked.contains($0.path) }.count
        if count == 0 { return .none }
        return count == files.count ? .all : .some
    }

    /// The ticks after the changed files were read again: a file still changed keeps its tick, a file seen for the
    /// first time gets its group's default, and a file no longer changed drops out.
    static func update(ticked: Set<String>, known: Set<String>, files: [File]) -> Set<String> {
        Set(files.filter { known.contains($0.path) ? ticked.contains($0.path) : startsTicked($0) }.map(\.path))
    }

    /// The git commands a commit runs, in order; nil when there is nothing to commit (an empty message, or no file
    /// ticked and not amending). Only the ticked files are committed (`git commit -- <paths>` leaves anything else
    /// that was staged where it is); they are added first, so new and deleted files go in too. Amending with nothing
    /// ticked rewrites only the last commit's message.
    ///
    /// `finishing`: git is in the middle of a merge, cherry-pick, revert or rebase. Git then refuses a commit of some
    /// paths only and an amend: the commit takes everything staged (what the merge brought in and the files marked
    /// resolved), plus the ticked files, added first.
    static func commands(message: String, files: [File], ticked: Set<String>, amend: Bool, finishing: Bool = false) -> [[String]]? {
        let message = message.trimmingCharacters(in: .whitespacesAndNewlines)
        let paths = files.filter { ticked.contains($0.path) }.map(\.path)
        guard !message.isEmpty else { return nil }
        if finishing {
            return (paths.isEmpty ? [] : [["add", "--all", "--"] + paths]) + [["commit", "-m", message]]
        }
        if paths.isEmpty {
            return amend ? [["commit", "--amend", "--only", "-m", message]] : nil
        }
        return [
            ["add", "--all", "--"] + paths,
            ["commit"] + (amend ? ["--amend"] : []) + ["-m", message, "--"] + paths,
        ]
    }

    /// What the panel says after a commit: "Committed 3 files".
    static func done(files count: Int, amend: Bool) -> String {
        if amend, count == 0 { return "Amended the last commit's message" }
        let files = count == 1 ? "1 file" : "\(count) files"
        return amend ? "Amended the last commit with \(files)" : "Committed \(files)"
    }
}
