import Foundation

/// Asks Claude Code, the GitHub CLI and git about themselves, off the main thread, with free local commands only
/// (see `Requirements`). One shared model, checked once at launch and again on "Check again".
@MainActor
final class RequirementsModel: ObservableObject {
    static let shared = RequirementsModel()

    @Published private(set) var states: [Requirements.Tool: Requirements.State] =
        Dictionary(uniqueKeysWithValues: Requirements.Tool.allCases.map { ($0, .checking) })
    private var checking = false

    func state(_ tool: Requirements.Tool) -> Requirements.State { states[tool] ?? .checking }

    /// Checks once; later calls do nothing until `check()` is asked for again.
    func checkOnce() {
        guard states.values.allSatisfy({ $0 == .checking }), !checking else { return }
        check()
    }

    func check() {
        guard !checking else { return }
        checking = true
        for tool in Requirements.Tool.allCases { states[tool] = .checking }
        Task {
            async let claude = Self.claude()
            async let github = Self.github()
            async let git = Self.git()
            let (claudeState, githubState, gitState) = await (claude, github, git)
            states = [.claude: claudeState, .github: githubState, .git: gitState]
            checking = false
        }
    }

    private nonisolated static func output(_ result: Shell.Result) -> Requirements.Output {
        Requirements.Output(status: result.status, output: result.output, error: result.error)
    }

    /// `-claudeStatus missing|signedOut` fakes the answer; a missing `-claudeExecutable` is found missing for real.
    private nonisolated static func claude() async -> Requirements.State {
        if let faked = Requirements.faked(UserDefaults.standard.string(forKey: "claudeStatus")) { return faked }
        guard let executable = ClaudeSession.locate() else { return .missing }
        async let version = Shell.run(executable.path, ["--version"], timeout: 10)
        async let auth = Shell.run(executable.path, ["auth", "status", "--json"], timeout: 10)
        let (versionResult, authResult) = await (version, auth)
        return Requirements.claude(version: output(versionResult), auth: output(authResult))
    }

    /// `-ghStatus missing|signedOut` fakes the answer.
    private nonisolated static func github() async -> Requirements.State {
        if let faked = Requirements.faked(UserDefaults.standard.string(forKey: "ghStatus")) { return faked }
        return Requirements.github(output(await Shell.run("gh", ["auth", "status"], timeout: 10)))
    }

    private nonisolated static func git() async -> Requirements.State {
        Requirements.git(output(await Shell.run("git", ["--version"], timeout: 10)))
    }
}
