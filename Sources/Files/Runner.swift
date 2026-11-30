import Foundation
import Combine

/// Runs scripts as plain child processes and hands their output back line by line.
/// No terminal: output becomes text in the conversation, and a localhost address opens the browser.
/// `list` names every run and times it (the status bar and the Scripts section in the Files tab show it).
final class RunManager: ObservableObject {
    var onOutput: ((String) -> Void)?
    var onLocalURL: ((String) -> Void)?
    var onChange: (() -> Void)?
    /// A run began: the window brings its Run tool window forward.
    var onStart: ((ScriptRun) -> Void)?

    @Published private(set) var list = ScriptRunList()
    /// Every run, as something the toolbar's run widget can repeat.
    @Published private(set) var configurations = RunConfigurationList() { didSet { saveConfigurations() } }
    /// The repo whose run configurations the widget shows; each repo keeps its own, saved between launches.
    var repoPath: String? {
        didSet {
            guard repoPath != oldValue else { return }
            let key = repoPath.map { RunConfigurationList.defaultsKey(repo: $0) }
            loading = true
            configurations = RunConfigurationList.decode(key.flatMap { UserDefaults.standard.data(forKey: $0) })
            loading = false
        }
    }
    private var loading = false

    private func saveConfigurations() {
        guard !loading, let repoPath, let data = configurations.encoded() else { return }
        UserDefaults.standard.set(data, forKey: RunConfigurationList.defaultsKey(repo: repoPath))
    }

    /// The run widget's ▶: the chosen configuration again.
    @discardableResult
    func rerun(_ configuration: RunConfiguration) -> ScriptRun {
        run(title: configuration.title, command: configuration.command, in: URL(fileURLWithPath: configuration.directory))
    }

    /// Picked in the run widget's menu.
    func choose(_ configuration: RunConfiguration) {
        configurations.choose(configuration.id)
    }
    private var running: [UUID: Process] = [:]
    var runningCount: Int { running.count }

    /// Each run's last lines and how many went before them, for Claude's `run_output` (the Run window keeps its own).
    private(set) var tails: [UUID: (lines: [String], dropped: Int)] = [:]
    private static let tailLines = 400
    /// Who waits for a run to end: called once, on the main thread, when it does.
    private var waiters: [UUID: [() -> Void]] = [:]

    private func keep(_ line: String, for id: UUID) {
        var tail = tails[id] ?? ([], 0)
        tail.lines.append(line)
        if tail.lines.count > Self.tailLines {
            tail.lines.removeFirst()
            tail.dropped += 1
        }
        tails[id] = tail
    }

    /// Waits until the run ends or `seconds` pass, whichever is first. Call on the main thread.
    func waitForEnd(_ id: UUID, seconds: Int) async {
        guard list.run(id)?.isRunning == true, seconds > 0 else { return }
        await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
            var resumed = false
            let resume = {
                guard !resumed else { return }
                resumed = true
                continuation.resume()
            }
            waiters[id, default: []].append(resume)
            DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(seconds), execute: resume)
        }
    }

    private static let maxLines = 400
    private static let localURL = try! NSRegularExpression(pattern: #"https?://(localhost|127\.0\.0\.1|0\.0\.0\.0)(:\d+)?[^\s'")\]]*"#)

    @discardableResult
    func run(title: String, command: [String], in directory: URL) -> ScriptRun {
        let process = Process()
        let pipe = Pipe()
        var environment = ClaudeSession.environment
        environment["PYTHONUNBUFFERED"] = "1"
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = command
        process.currentDirectoryURL = directory
        process.environment = environment
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = pipe
        process.standardError = pipe

        // Show paths relative to where the command runs; the full path is noise.
        let shown = command.map { $0.hasPrefix(directory.path + "/") ? String($0.dropFirst(directory.path.count + 1)) : ($0.hasPrefix("/") ? ($0 as NSString).lastPathComponent : $0) }
        let run = list.start(name: title, detail: ScriptRun.detail(name: title, shownCommand: shown), at: Date())
        configurations.record(RunConfiguration(title: title, command: command, directory: directory.path))
        let id = run.id
        var partial = Data()
        var lines = 0
        var openedBrowser = false

        let deliver: (String) -> Void = { [weak self] line in
            DispatchQueue.main.async {
                guard let self else { return }
                self.keep(line, for: id)
                lines += 1
                let prefix = self.list.outputPrefix(for: id)
                if lines == Self.maxLines { self.onOutput?(prefix + "… more output not shown") }
                if lines < Self.maxLines { self.onOutput?(prefix + line) }
                if !openedBrowser, let match = Self.localURL.firstMatch(in: line, range: NSRange(line.startIndex..., in: line)), let range = Range(match.range, in: line) {
                    openedBrowser = true
                    self.onLocalURL?(String(line[range]).replacingOccurrences(of: "0.0.0.0", with: "localhost"))
                }
            }
        }

        pipe.fileHandleForReading.readabilityHandler = { handle in
            partial.append(handle.availableData)
            while let newline = partial.firstIndex(of: 0x0A) {
                let line = String(data: partial[partial.startIndex..<newline], encoding: .utf8) ?? ""
                partial.removeSubrange(partial.startIndex...newline)
                deliver(line)
            }
        }

        process.terminationHandler = { [weak self] finished in
            pipe.fileHandleForReading.readabilityHandler = nil
            let ended = Date()
            let status = finished.terminationStatus
            let outcome: ScriptRun.Outcome = finished.terminationReason == .uncaughtSignal ? .stopped : status == 0 ? .passed : .failed(status: status)
            DispatchQueue.main.async {
                guard let self else { return }
                self.running[id] = nil
                if let run = self.list.finish(id, outcome, at: ended) { self.onOutput?(run.endLine(at: ended)) }
                self.waiters.removeValue(forKey: id)?.forEach { $0() }
                self.onChange?()
            }
        }

        onStart?(run)
        onOutput?("▶ \(run.label)   " + shown.joined(separator: " "))
        do {
            try process.run()
            running[id] = process
        } catch {
            list.finish(id, .failed(status: -1), at: Date())
            keep(error.localizedDescription, for: id)
            onOutput?("✗ \(run.label): \(error.localizedDescription)")
        }
        // Runs that fell off the list take their output with them.
        tails = tails.filter { list.run($0.key) != nil }
        onChange?()
        return run
    }

    /// Stops one run; its end is reported when the process exits.
    func stop(_ id: UUID) {
        running[id]?.terminate()
    }

    func stopAll() {
        running.values.forEach { $0.terminate() }
    }

    /// Clears the ended runs from the list.
    func clearEnded() {
        list.clearEnded()
        tails = tails.filter { list.run($0.key) != nil }
        onChange?()
    }
}
