import Foundation

extension ChatProvider {
    var executable: URL? {
        #if DEBUG
        if let path = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)[rawValue + "Executable"] as? String {
            return FileManager.default.isExecutableFile(atPath: path) ? URL(fileURLWithPath: path) : nil
        }
        #endif
        if self == .claude, let url = ClaudeSession.locate() { return url }
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        var dirs = ["\(home)/.local/bin", "\(home)/.codex/bin", "\(home)/.npm-global/bin", "\(home)/.volta/bin",
                    "\(home)/.bun/bin", "/opt/homebrew/bin", "/usr/local/bin"]
        dirs += (ProcessInfo.processInfo.environment["PATH"] ?? "").split(separator: ":").map(String.init).filter { $0.hasPrefix("/") }
        if self == .codex {
            dirs += ["/Applications/Codex.app/Contents/Resources",
                     "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS"]
        }
        for directory in dirs {
            let path = (directory as NSString).appendingPathComponent(rawValue)
            if FileManager.default.isExecutableFile(atPath: path) { return URL(fileURLWithPath: path) }
        }
        return nil
    }

    func probe() async -> ProviderState {
        #if DEBUG
        switch UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)[rawValue + "Status"] as? String {
        case "missing": return .missing
        case "signedOut": return .signedOut
        case "ready" where executable?.lastPathComponent.hasPrefix("fake-") == true: return .ready(subscription)
        default: break
        }
        #endif
        guard let executable else { return .missing }
        let info = await Shell.run(executable.path, status, in: FileManager.default.temporaryDirectory, timeout: 12,
                                   environment: Self.subscriptionEnvironment(ClaudeSession.environment))
        return account(exit: info.status, output: info.output, error: info.error)
    }
}

/// One operation per provider. The CLI owns its browser flow and credential storage.
/// Only a user click can install software or start a login. Closing the sheet is safe.
@MainActor
final class ProviderAccounts: ObservableObject {
    static let shared = ProviderAccounts()
    @Published private var accounts: [ChatProvider: ProviderState] = [:]
    private var running: [ChatProvider: Process] = [:]
    private var generations: [ChatProvider: UUID] = [:]

    func state(_ provider: ChatProvider) -> ProviderState { accounts[provider] ?? .checking }

    func checkOnce() {
        for provider in ChatProvider.allCases where accounts[provider] == nil { check(provider) }
    }

    func check(_ provider: ChatProvider) {
        guard running[provider] == nil else { return }
        let generation = UUID()
        generations[provider] = generation
        accounts[provider] = .checking
        Task {
            let result = await provider.probe()
            guard generations[provider] == generation else { return }
            accounts[provider] = result
            if provider == .codex && result.ready { CodexModels.refresh() }
        }
    }

    func cancel(_ provider: ChatProvider) {
        guard let process = running.removeValue(forKey: provider) else { return }
        if process.isRunning { process.terminate() }
        check(provider)
    }

    func begin(_ provider: ChatProvider, install: Bool) {
        guard running[provider] == nil, !state(provider).busy else { return }
        let task = Process()
        if install {
            guard state(provider) == .missing else { return }
            task.executableURL = URL(fileURLWithPath: "/bin/bash")
            task.arguments = ["-o", "pipefail", "-c", provider.installCommand]
        } else {
            guard let executable = provider.executable else { accounts[provider] = .missing; return }
            task.executableURL = executable
            task.arguments = provider.login
        }
        task.environment = ChatProvider.subscriptionEnvironment(ClaudeSession.environment)
        task.currentDirectoryURL = FileManager.default.temporaryDirectory
        task.standardInput = FileHandle.nullDevice
        task.standardOutput = FileHandle.nullDevice
        task.standardError = FileHandle.nullDevice
        task.terminationHandler = { [weak self] child in
            DispatchQueue.main.async {
                guard let self, self.running[provider] === child else { return }
                self.running[provider] = nil
                if child.terminationStatus == 0 { self.check(provider) }
                else { self.accounts[provider] = .failed(install ? "Install failed. Check the command below." : "Sign-in didn’t finish. Retry or use Terminal.") }
            }
        }
        do {
            try task.run()
            running[provider] = task
            accounts[provider] = install ? .installing : .signingIn
            DispatchQueue.main.asyncAfter(deadline: .now() + 300) { [weak self, weak task] in
                guard let self, let task, self.running[provider] === task else { return }
                self.cancel(provider)
            }
        } catch { accounts[provider] = .failed("Couldn’t start the CLI. Check the command below.") }
    }
}
