import Foundation

/// One file's history, newest first, as the History tool window lists it: each commit that changed the file, and the
/// file's name in that commit, since `--follow` crosses renames. The git output is read here so it can be tested;
/// the window asks git, off the main thread.
enum FileLog {
    struct Revision: Equatable, Identifiable {
        let hash: String
        let author: String
        let date: Date
        let subject: String
        /// The file's path inside the repo in this commit.
        let path: String
        /// Its path before this commit, when this commit renamed it.
        let oldPath: String?
        /// git's letter: A added, M modified, D deleted, R renamed, C copied, T type changed.
        let change: Character

        var id: String { hash }
        var short: String { DiffSubject.short(hash) }
    }

    /// How many commits the window lists; a file older than that says so at the foot.
    static let limit = 500

    private static let record = "\u{1e}"
    private static let field = "\u{1f}"

    /// The git arguments: renames followed, the name and status of the file in each commit after its header.
    static func arguments(path: String, limit: Int = FileLog.limit) -> [String] {
        ["log", "--follow", "-M", "--no-color", "--max-count=\(limit)", "--name-status",
         "--format=\(record)%H\(field)%an\(field)%at\(field)%s", "--", path]
    }

    /// Reads `git log` as `arguments` asks for it: a record separator, the header, a blank line, then one name-status
    /// line (`M\tpath`, `R087\told\tnew`). Commits git prints without a status line (a merge) keep the path before them.
    static func revisions(_ output: String, path: String) -> [Revision] {
        var out: [Revision] = []
        var current = path
        for chunk in output.components(separatedBy: record) where !chunk.isEmpty {
            let lines = chunk.components(separatedBy: "\n")
            let header = lines[0].components(separatedBy: field)
            guard header.count == 4, let seconds = TimeInterval(header[2]) else { continue }
            var change: Character = "M"
            var newPath = current
            var oldPath: String?
            if let status = lines.dropFirst().first(where: { !$0.isEmpty }) {
                let parts = status.components(separatedBy: "\t")
                if let letter = parts.first?.first, parts.count >= 2 {
                    change = letter
                    if (letter == "R" || letter == "C"), parts.count >= 3 {
                        oldPath = parts[1]
                        newPath = parts[2]
                    } else {
                        newPath = parts[1]
                    }
                }
            }
            out.append(Revision(hash: header[0], author: header[1], date: Date(timeIntervalSince1970: seconds),
                                subject: header[3], path: newPath, oldPath: oldPath, change: change))
            // Older commits know the file by the name it had before this one renamed it.
            if let oldPath { current = oldPath } else { current = newPath }
        }
        return out
    }

    /// What to open for one row: the commit's change to the file.
    static func change(_ revision: Revision) -> DiffSubject {
        DiffSubject(.commit(hash: revision.hash, subject: revision.subject), file: revision.path, oldFile: revision.oldPath)
    }

    /// Two rows compared, the older on the left, whichever was picked first. The file is named as the newer has it.
    static func compare(_ a: Revision, _ b: Revision, in list: [Revision]) -> DiffSubject {
        let ai = list.firstIndex(of: a) ?? 0, bi = list.firstIndex(of: b) ?? 0
        // The list is newest first, so the larger index is the older.
        let (older, newer) = ai > bi ? (a, b) : (b, a)
        return DiffSubject(.versions(from: older.hash, to: newer.hash), file: newer.path, oldFile: older.path)
    }

    /// A row against the file as it is now on disk; `currentPath` is the file's name today.
    static func compareWithCurrent(_ revision: Revision, currentPath: String) -> DiffSubject {
        DiffSubject(.versions(from: revision.hash, to: nil), file: currentPath, oldFile: revision.path)
    }
}
