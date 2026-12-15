import Foundation

/// Finds the git repos under a workspace folder. Pure file reads, no processes: it never runs git.
///
/// Breadth-first discovery is bounded on large roots. Expanding a folder or opening
/// a file can discover repositories beyond that first pass.
enum RepoScan {
    struct Found: Equatable {
        let url: URL
        /// The checked-out branch, or the first seven characters of a detached HEAD; nil when HEAD is unreadable.
        let branch: String?
    }

    static let entryLimit = 2_000
    /// Folders that hold dependencies or build output, never a repo worth listing.
    static let skipped: Set<String> = ["node_modules", ".venv", "venv", "build", "DerivedData", "Pods", "target", "dist"]

    static func scan(_ root: URL, entryBudget: Int = entryLimit, fileManager fm: FileManager = .default) -> [Found] {
        var found: [URL] = []
        var budget = entryBudget
        if isRepo(root, fm) { found.append(root) }
        // Breadth first, so the entry cap spends itself on the shallow folders people mean.
        var level: [URL] = [root]
        while !level.isEmpty, budget > 0, !Task.isCancelled {
            var next: [URL] = []
            for folder in level where budget > 0 {
                for child in children(of: folder, fm, budget: &budget) {
                    if isRepo(child, fm) { found.append(child) }
                    next.append(child)
                }
            }
            level = next
        }
        return found
            .map { Found(url: $0.standardizedFileURL, branch: branch(of: $0)) }
            .sorted { $0.url.path.localizedStandardCompare($1.url.path) == .orderedAscending }
    }

    /// Only probe the path being visited. Refuse to follow a link outside the tree.
    static func along(_ directory: URL, under root: URL, fileManager fm: FileManager = .default) -> [Found] {
        let path = directory.standardizedFileURL.path
        let base = root.standardizedFileURL.path
        guard ReaderPaths.contains(base, path) else { return [] }
        var current = root.standardizedFileURL
        var result: [Found] = []
        if isRepo(current, fm) { result.append(Found(url: current, branch: branch(of: current))) }
        for part in (ReaderPaths.relative(path, to: base) ?? "").split(separator: "/") {
            current.appendPathComponent(String(part), isDirectory: true)
            guard (try? current.resourceValues(forKeys: [.isSymbolicLinkKey]).isSymbolicLink) == false else { break }
            if isRepo(current, fm) { result.append(Found(url: current, branch: branch(of: current))) }
        }
        return result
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
