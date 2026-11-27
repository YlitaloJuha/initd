import Foundation

/// Runs `Push` (see `Sources/Core/Push.swift`) with plain git: no model turn and no permission prompt.
enum GitPush {
    static func run(in repo: URL) async -> Push.Outcome {
        await Push.run(git(in: repo))
    }

    /// A local branch that need not be checked out (the Branches tool window's Push).
    static func run(branch: String, in repo: URL) async -> Push.Outcome {
        await Push.run(branch: branch, git(in: repo))
    }

    private static func git(in repo: URL) -> Push.Git {
        { arguments in
            // A push can wait on a pre-push hook or a slow network; everything else here is local and quick.
            // GIT_TERMINAL_PROMPT=0 (in Shell's environment) makes a push that needs a password fail instead of hang.
            let timeout: TimeInterval = arguments.first == "push" ? 60 : 20
            let started = Date()
            let result = await Shell.run("git", arguments, in: repo, timeout: timeout)
            if !result.ok, Date().timeIntervalSince(started) >= timeout - 0.5 {
                return Push.GitOutput(status: result.status, output: result.output, error: "error: git \(arguments[0]) did not finish within \(Int(timeout)) seconds")
            }
            return Push.GitOutput(status: result.status, output: result.output, error: result.error)
        }
    }
}

/// Which repos have a push running, so the Push button and menu item can wait for it to finish.
@MainActor
final class PushState: ObservableObject {
    static let shared = PushState()

    @Published private(set) var pushing: Set<Repo.ID> = []

    /// False when a push is already running in that repo.
    func begin(_ repo: Repo.ID) -> Bool { pushing.insert(repo).inserted }

    func end(_ repo: Repo.ID) { pushing.remove(repo) }
}
