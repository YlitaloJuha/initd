import Foundation

/// Finds the git repos under a workspace folder. Pure file reads, no processes: it never runs git.
///
/// Repos are found up to two folders below the root (the root itself counts too). Hidden folders, dependency and
/// build folders, and folders that are themselves repos are not descended into, and at most `entryLimit` directory
/// entries are read, so a huge folder costs a bounded amount of time.
enum RepoScan {
    struct Found: Equatable {
        let url: URL
        /// The checked-out branch, or the first seven characters of a detached HEAD; nil when HEAD is unreadable.
        let branch: String?
    }

    static let maxDepth = 2
    static let entryLimit = 2_000
    /// Folders that hold dependencies or build output, never a repo worth listing.
    static let skipped: Set<String> = ["node_modules", ".venv", "venv", "build", "DerivedData", "Pods", "target", "dist"]

    static func scan(_ root: URL, fileManager fm: FileManager = .default) -> [Found] {
        var found: [URL] = []
        var budget = entryLimit
        if isRepo(root, fm) { found.append(root) }
        // Breadth first, so the entry cap spends itself on the shallow folders people mean.
        var level: [URL] = [root]
        for _ in 1...maxDepth {
            var next: [URL] = []
            for folder in level where budget > 0 {
                // The root is a repo, but its subfolders may hold more (a workspace that is also a repo).
                if folder != root, isRepo(folder, fm) { continue }
                for child in children(of: folder, fm, budget: &budget) {
                    if isRepo(child, fm) { found.append(child) } else { next.append(child) }
                }
            }
            level = next
        }
        return found
            .map { Found(url: $0, branch: branch(of: $0)) }
            .sorted { $0.url.lastPathComponent.localizedCaseInsensitiveCompare($1.url.lastPathComponent) == .orderedAscending }
    }

    static func isRepo(_ folder: URL, _ fm: FileManager = .default) -> Bool {
        fm.fileExists(atPath: folder.appendingPathComponent(".git").path)
    }

    /// Visible subfolders worth looking into, spending one unit of `budget` per entry read.
    private static func children(of folder: URL, _ fm: FileManager, budget: inout Int) -> [URL] {
        guard let items = try? fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.isDirectoryKey, .isSymbolicLinkKey], options: [.skipsHiddenFiles]) else { return [] }
        let read = Array(items.prefix(budget))
        budget -= read.count
        return read.filter { item in
            guard !skipped.contains(item.lastPathComponent) else { return false }
            let values = try? item.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
            // Symbolic links are not followed: they can loop, or lead out of the workspace.
            return values?.isDirectory == true && values?.isSymbolicLink != true
        }
    }

    /// Reads `.git/HEAD` directly. In a worktree `.git` is a file naming its git folder; HEAD is read there.
    static func branch(of repo: URL) -> String? {
        let dotGit = repo.appendingPathComponent(".git")
        var head = dotGit.appendingPathComponent("HEAD")
        if let pointer = try? String(contentsOf: dotGit, encoding: .utf8),
           let folder = SessionWorktree.gitDir(dotGitFile: pointer, in: repo.path) {
            head = URL(fileURLWithPath: folder).appendingPathComponent("HEAD")
        }
        guard let text = try? String(contentsOf: head, encoding: .utf8) else { return nil }
        let line = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let prefix = "ref: refs/heads/"
        return line.hasPrefix(prefix) ? String(line.dropFirst(prefix.count)) : String(line.prefix(7))
    }
}
