import Foundation

/// Pushing is decided entirely by the repo's state, so the Push button runs git itself instead of asking Claude:
/// `git push` when the branch has an upstream, `git push -u origin HEAD` when it has none.
enum Push {
    struct GitOutput {
        let status: Int32
        let output: String
        let error: String
        var ok: Bool { status == 0 }
        var text: String { output.trimmingCharacters(in: .whitespacesAndNewlines) }
    }

    /// Runs `git <arguments>` in the repo. The app passes `Shell.run` with a timeout; tests pass a plain process.
    typealias Git = ([String]) async -> GitOutput

    struct Outcome: Equatable {
        /// True when the remote now has the branch (also when there was nothing new to send).
        let ok: Bool
        let lines: [String]
        var text: String { lines.joined(separator: "\n") }
    }

    static func run(_ git: Git) async -> Outcome {
        let head = await git(["symbolic-ref", "--quiet", "--short", "HEAD"])
        guard head.ok, !head.text.isEmpty else { return Outcome(ok: false, lines: ["Not on a branch, so there is nothing to push."]) }
        let branch = head.text

        let remote: String
        let commits: Int
        let arguments: [String]
        let upstream = await git(["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"])
        if upstream.ok, !upstream.text.isEmpty {
            let configured = await git(["config", "--get", "branch.\(branch).remote"]).text
            remote = configured.isEmpty ? String(upstream.text.split(separator: "/").first ?? "origin") : configured
            commits = Int(await git(["rev-list", "--count", "@{upstream}..HEAD"]).text) ?? 0
            arguments = ["push"]
        } else {
            let remotes = await git(["remote"]).text.split(separator: "\n").map(String.init)
            guard remotes.contains("origin") else { return Outcome(ok: false, lines: ["Push failed: this repo has no remote called origin."]) }
            remote = "origin"
            commits = Int(await git(["rev-list", "--count", "HEAD", "--not", "--remotes=origin"]).text) ?? 0
            arguments = ["push", "-u", "origin", "HEAD"]
        }

        let pushed = await git(arguments)
        // After a failure the next step is to deal with git's reason, so the line about uncommitted files waits.
        guard pushed.ok else { return Outcome(ok: false, lines: ["Push failed: " + firstErrorLine(pushed.error)]) }
        let uncommitted = await git(["status", "--porcelain", "--untracked-files=all"]).text.split(separator: "\n").count
        return Outcome(ok: true, lines: [pushedLine(branch: branch, remote: remote, commits: commits)] + (uncommittedLine(uncommitted).map { [$0] } ?? []))
    }

    static func pushedLine(branch: String, remote: String, commits: Int) -> String {
        if commits == 0 { return "Nothing to push: \(branch) is up to date with \(remote)." }
        return "Pushed \(branch) → \(remote) · \(commits) \(commits == 1 ? "commit" : "commits")"
    }

    static func uncommittedLine(_ count: Int) -> String? {
        switch count {
        case 0: return nil
        case 1: return "1 uncommitted file was not pushed; press Commit first."
        default: return "\(count) uncommitted files were not pushed; press Commit first."
        }
    }

    /// The line of git's error output that says what went wrong. git prints "To <remote>" first and hints last, so
    /// prefer the rejection or the error line over the first line.
    static func firstErrorLine(_ stderr: String) -> String {
        let lines = stderr.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        let markers = ["! ", "fatal:", "error:", "remote: error:", "remote: fatal:"]
        guard var line = lines.first(where: { line in markers.contains { line.hasPrefix($0) } }) ?? lines.first else { return "git push failed." }
        for prefix in ["remote: ", "fatal: ", "error: ", "! "] where line.hasPrefix(prefix) {
            line = String(line.dropFirst(prefix.count))
        }
        return line.split(separator: " ", omittingEmptySubsequences: true).joined(separator: " ")
    }
}
