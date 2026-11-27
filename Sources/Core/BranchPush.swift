import Foundation

extension Push {
    /// Pushes a local branch that need not be checked out, as the Branches tool window's Push does: to the branch
    /// its upstream names when it has one, else to origin under its own name, which becomes its upstream. Files are
    /// not mentioned: only the checked-out branch has uncommitted ones, and that one goes through `run(_:)`.
    static func run(branch: String, _ git: Git) async -> Outcome {
        let local = "refs/heads/" + branch
        let remote: String
        let commits: Int
        let arguments: [String]
        let upstream = await git(["rev-parse", "--abbrev-ref", "--symbolic-full-name", "\(local)@{upstream}"])
        if upstream.ok, !upstream.text.isEmpty {
            let configured = await git(["config", "--get", "branch.\(branch).remote"]).text
            guard configured != "." else { return Outcome(ok: false, lines: ["\(branch) follows a branch in this repo, so there is nowhere to push it."]) }
            remote = configured.isEmpty ? String(upstream.text.split(separator: "/").first ?? "origin") : configured
            let merge = await git(["config", "--get", "branch.\(branch).merge"]).text
            commits = Int(await git(["rev-list", "--count", "\(local)@{upstream}..\(local)"]).text) ?? 0
            arguments = ["push", remote, "\(local):\(merge.isEmpty ? local : merge)"]
        } else {
            let remotes = await git(["remote"]).text.split(separator: "\n").map(String.init)
            guard remotes.contains("origin") else { return Outcome(ok: false, lines: ["Push failed: this repo has no remote called origin."]) }
            remote = "origin"
            commits = Int(await git(["rev-list", "--count", local, "--not", "--remotes=origin"]).text) ?? 0
            arguments = ["push", "-u", "origin", "\(local):\(local)"]
        }
        let pushed = await git(arguments)
        guard pushed.ok else { return Outcome(ok: false, lines: ["Push failed: " + firstErrorLine(pushed.error)]) }
        return Outcome(ok: true, lines: [pushedLine(branch: branch, remote: remote, commits: commits)])
    }
}
