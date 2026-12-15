import Foundation

/// A one-off second opinion. Its only input is the brief the user inspected.
/// The Claude session, the editor and the project directory stay disconnected.
final class CouncilReview {
    enum State {
        case working
        case finished(CouncilVerdict)
        case failed(String)
    }

    let exchange: CouncilExchange
    let brief: String
    private(set) var state: State = .working
    private let process = Process()
    private var timeout: DispatchWorkItem?
    private var expired = false

    init(exchange: CouncilExchange, brief: String) {
        self.exchange = exchange
        self.brief = brief
    }

    static func locate() -> URL? {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let candidates = ["\(home)/.local/bin/codex", "/opt/homebrew/bin/codex", "/usr/local/bin/codex",
                          "/Applications/Codex.app/Contents/Resources/codex",
                          "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex"]
        return candidates.first { FileManager.default.isExecutableFile(atPath: $0) }.map { URL(fileURLWithPath: $0) }
    }

    func cancel() {
        timeout?.cancel()
        if process.isRunning { process.terminate() }
    }

    /// The caller can supply a fixture executable for an offline integration test.
    func start(executable: URL? = CouncilReview.locate(), completed: @escaping () -> Void) {
        guard let executable else {
            state = .failed("Codex CLI was not found. Install it and sign in to use Council.")
            completed()
            return
        }
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("initd-council-" + UUID().uuidString)
        let output = directory.appendingPathComponent("verdict.json")
        let schema = directory.appendingPathComponent("format.json")
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
            try Data(CouncilVerdict.schema.utf8).write(to: schema)
            process.currentDirectoryURL = directory
            process.executableURL = executable
            process.arguments = ["exec", "--ephemeral", "--ignore-user-config", "--skip-git-repo-check",
                                 "--sandbox", "read-only", "-c", "web_search=\"disabled\"",
                                 "--disable", "shell_tool", "--disable", "unified_exec", "--disable", "apps",
                                 "--disable", "plugins", "--disable", "hooks", "--disable", "multi_agent",
                                 "--output-schema", schema.path, "--output-last-message", output.path, "-"]
            var environment = ClaudeSession.environment
            for key in ["OPENAI_API_KEY", "CODEX_API_KEY", "OPENAI_BASE_URL"] { environment[key] = nil }
            process.environment = environment
            let input = Pipe()
            process.standardInput = input
            process.standardOutput = FileHandle.nullDevice
            process.standardError = FileHandle.nullDevice
            process.terminationHandler = { [weak self] process in
                let verdict = (try? Data(contentsOf: output)).flatMap(CouncilVerdict.parse)
                try? FileManager.default.removeItem(at: directory)
                DispatchQueue.main.async {
                    guard let self else { return }
                    self.timeout?.cancel()
                    if self.expired {
                        self.state = .failed("The review timed out. Try again with a shorter brief.")
                    } else if process.terminationStatus != 0 {
                        self.state = .failed("Codex exited with status \(process.terminationStatus). Check that the CLI is current and signed in.")
                    } else if let verdict {
                        self.state = .finished(verdict)
                    } else {
                        self.state = .failed("Codex returned no valid verdict. Review the brief and try again.")
                    }
                    completed()
                }
            }
            ClaudeSession.ignoreBrokenPipes()
            try process.run()
            let data = Data(CouncilVerdict.request(brief).utf8)
            DispatchQueue.global(qos: .userInitiated).async {
                try? input.fileHandleForWriting.write(contentsOf: data)
                try? input.fileHandleForWriting.close()
            }
            let timer = DispatchWorkItem { [weak self] in
                guard let self, self.process.isRunning else { return }
                self.expired = true
                self.cancel()
            }
            timeout = timer
            DispatchQueue.main.asyncAfter(deadline: .now() + 180, execute: timer)
        } catch {
            try? FileManager.default.removeItem(at: directory)
            state = .failed("Could not start Codex. " + error.localizedDescription)
            completed()
        }
    }
}
