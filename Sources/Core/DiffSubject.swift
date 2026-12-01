import Foundation

/// What one file's diff compares: the one description every diff in the editor is built from, whether it shows the
/// working tree's changes, a commit, two branches or a pull request. It gives the git arguments, the words on the
/// tab, and what to say when there is nothing to show; the reader only runs and draws them.
///
/// Only the working tree's diff follows the files on disk. Every other kind names commits that never change, so
/// its tab is read-only and is not watched.
struct DiffSubject: Codable, Equatable {
    enum Sides: Codable, Equatable {
        /// The file on disk against the last commit.
        case workingTree
        /// A commit against its first parent (a first commit against nothing).
        case commit(hash: String, subject: String)
        /// The file as `to` has it against `from`, both as they are now: Compare with Current.
        case refs(from: String, to: String)
        /// A pull request: from where its head left its base to its head, the three-dot diff GitHub shows.
        /// `base` and `head` are commits; `branches` reads "main ← chore/ci-cache".
        case pullRequest(number: Int, base: String, head: String, branches: String)
        /// What a session changed: the tree before its first changing turn against the tree after its latest
        /// (`SessionChanges`). Trees, not commits, so uncommitted work counts; `title` is the session's.
        case session(from: String, to: String, title: String)
        /// Two versions of a file from its history (`FileLog`): commit `from` against commit `to`, or against the file
        /// as it is now on disk when `to` is nil.
        case versions(from: String, to: String?)
        /// Versions from the file's local history (`LocalHistory`): `from` against `to`, or against the file as it is
        /// now on disk when `to` is nil. Each is a blob of the local store, or "" for the file not being there; git
        /// compares them written out as files. `title` names the version: "Claude: Fix rounding, 14:02".
        case local(from: String, to: String?, title: String)
    }

    let sides: Sides
    /// The file as git names it inside the repo, on the newer side.
    let file: String
    /// Its name on the older side, when it was renamed; git needs both to pair them up.
    var oldFile: String?

    init(_ sides: Sides, file: String, oldFile: String? = nil) {
        self.sides = sides
        self.file = file
        self.oldFile = oldFile == file ? nil : oldFile
    }

    /// The working tree's diff follows the disk; every other one is history and never takes edits.
    var followsDisk: Bool { sides == .workingTree }

    /// The paths after `--`: both names of a renamed file, so git still sees the rename.
    private var paths: [String] { (oldFile.map { [$0] } ?? []) + [file] }

    /// The whole file as context, so the editor shows all of it and folds the unchanged runs itself (`DiffLayout`).
    /// Longer files than this come back as hunks with gaps, which the editor marks as lines left out.
    static let wholeFile = "--unified=100000"

    /// The git arguments for the diff.
    var arguments: [String] {
        switch sides {
        case .workingTree:
            return ["diff", "--no-color", Self.wholeFile, "HEAD", "--"] + paths
        case .commit(let hash, _):
            // `show` handles a first commit (all added) and, with first-parent, a merge, which plain `diff A^ A` can't.
            return ["show", "--format=", "--no-color", Self.wholeFile, "-M", "--diff-merges=first-parent", hash, "--"] + paths
        case .refs(let from, let to):
            return ["diff", "--no-color", Self.wholeFile, "-M", from, to, "--"] + paths
        case .pullRequest(_, let base, let head, _):
            return ["diff", "--no-color", Self.wholeFile, "-M", "\(base)...\(head)", "--"] + paths
        case .session(let from, let to, _):
            return ["diff", "--no-color", Self.wholeFile, "-M", from, to, "--"] + paths
        case .versions(let from, let to):
            return ["diff", "--no-color", Self.wholeFile, "-M", from] + (to.map { [$0] } ?? []) + ["--"] + paths
        case .local(let from, let to, _):
            return ["diff", "--no-color", Self.wholeFile, "--no-index", "--", LocalHistory.checkoutPath(from), to.map(LocalHistory.checkoutPath) ?? file]
        }
    }

    /// Whether git's exit status means it worked: comparing two files outside the repo (`--no-index`) ends with 1
    /// when they differ, as diff(1) does.
    func succeeded(_ status: Int32) -> Bool {
        if case .local = sides { return status == 0 || status == 1 }
        return status == 0
    }

    /// When the diff prints nothing, what to run instead: an untracked file is all new, which `git diff HEAD` leaves out.
    var fallback: [String]? {
        sides == .workingTree ? ["diff", "--no-color", Self.wholeFile, "--no-index", "--", "/dev/null", file] : nil
    }

    /// The quiet word after the file's name on its tab: "diff", "a1b2c3d", "main", "#12".
    var label: String {
        switch sides {
        case .workingTree: return "diff"
        case .commit(let hash, _): return Self.short(hash)
        case .refs(_, let to): return to
        case .pullRequest(let number, _, _, _): return "#\(number)"
        case .session: return "session"
        case .versions(let from, let to): return Self.short(from) + "…" + (to.map(Self.short) ?? "now")
        case .local(_, let to, _): return to == nil ? "local…now" : "local"
        }
    }

    /// The tab's tooltip, after the file's path.
    var detail: String {
        switch sides {
        case .workingTree:
            return "changes since the last commit"
        case .commit(let hash, let subject):
            let words = subject.trimmingCharacters(in: .whitespacesAndNewlines)
            return "commit \(Self.short(hash))" + (words.isEmpty ? "" : ": " + words)
        case .refs(let from, let to):
            return "\(to) compared with \(from)"
        case .pullRequest(let number, _, _, let branches):
            return "pull request #\(number)" + (branches.isEmpty ? "" : ", " + branches)
        case .session(_, _, let title):
            return "what the session “\(title)” changed"
        case .versions(let from, let to):
            return "commit \(Self.short(from)) compared with " + (to.map { "commit \(Self.short($0))" } ?? "the file as it is now")
        case .local(_, let to, let title):
            return to == nil ? "local version “\(title)” compared with the file as it is now" : "local change “\(title)”"
        }
    }

    /// What the editor says when git prints no changes for the file.
    var empty: String {
        switch sides {
        case .workingTree: return "No changes since the last commit."
        case .commit: return "No changes to this file in the commit."
        case .refs(let from, let to): return "This file is the same in \(to) and \(from)."
        case .pullRequest: return "No changes to this file in the pull request."
        case .session: return "The session's changes to this file were undone since."
        case .versions(_, let to): return to == nil ? "The file is the same now as in that commit." : "The file is the same in both commits."
        case .local(_, let to, _): return to == nil ? "The file is the same now as in that version." : "The file is the same in both versions."
        }
    }

    /// What the editor says when git refuses, before git's own words.
    var failure: String {
        switch sides {
        case .workingTree: return "git couldn't show this file's changes"
        case .commit(let hash, _): return "git couldn't show commit \(Self.short(hash))"
        case .refs(let from, let to): return "git couldn't compare \(to) with \(from)"
        case .pullRequest: return "git couldn't show this pull request's changes"
        case .session: return "git couldn't show this session's changes"
        case .versions: return "git couldn't compare these versions of the file"
        case .local: return "git couldn't compare the local versions of this file"
        }
    }

    /// Seven characters, as git abbreviates a commit in most repos.
    static func short(_ hash: String) -> String { String(hash.prefix(7)) }

    // MARK: Saved tabs

    private enum CodingKeys: String, CodingKey { case sides, file, oldFile }
    /// How a pull request's file tab was saved before there were other kinds: its commits, file and words.
    private enum Earlier: String, CodingKey { case base, head, file, label, detail }

    init(from decoder: Decoder) throws {
        if let container = try? decoder.container(keyedBy: CodingKeys.self), container.contains(.sides) {
            self.init(try container.decode(Sides.self, forKey: .sides), file: try container.decode(String.self, forKey: .file),
                      oldFile: try container.decodeIfPresent(String.self, forKey: .oldFile))
            return
        }
        let earlier = try decoder.container(keyedBy: Earlier.self)
        let label = try earlier.decode(String.self, forKey: .label)
        let detail = try earlier.decode(String.self, forKey: .detail)
        let number = Int(label.drop { $0 == "#" }) ?? 0
        let branches = detail.components(separatedBy: ", ").dropFirst().joined(separator: ", ")
        self.init(.pullRequest(number: number, base: try earlier.decode(String.self, forKey: .base),
                               head: try earlier.decode(String.self, forKey: .head), branches: branches),
                  file: try earlier.decode(String.self, forKey: .file))
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(sides, forKey: .sides)
        try container.encode(file, forKey: .file)
        try container.encodeIfPresent(oldFile, forKey: .oldFile)
    }
}
