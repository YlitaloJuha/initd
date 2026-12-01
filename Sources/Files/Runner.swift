import Foundation
import Combine

/// Runs scripts as plain child processes and hands their output back line by line.
/// No terminal: output becomes text in the conversation, and a localhost address opens the browser.
/// `list` names every run and times it (the status bar and the Scripts section in the Files tab show it).
final class RunManager: ObservableObject {
    /// A line of a run's output, for its tab in the Run window, with the places in files it names (`OutputScanner`).
    var onOutput: ((UUID, String, [FileLocation]) -> Void)?
    /// Errors and warnings a run printed, as they come: the Problems tool window and the marks in the editor.
    var onDiagnostics: ((UUID, [Diagnostic]) -> Void)?
    /// A run began from a configuration: what that configuration printed last time is not true any more.
    var onConfigurationStart: ((ScriptRun, RunConfiguration) -> Void)?
    /// A run printed a localhost address: its server, for a browser tab of its own.
    var onLocalURL: ((String, UUID) -> Void)?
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
        let configuration = RunConfiguration(title: title, command: command, directory: directory.path)
        configurations.record(configuration)
        let id = run.id
        var partial = Data()
        var lines = 0
        var openedBrowser = false
        // Places in files and problems, read on the pipe's own thread: a path is tried in the run's folder, then
        // the repo's, and each answer from the disk is kept for the run.
        var known: [String: Bool] = [:]
        let bases = [directory.path, repoPath, Self.gitRoot(of: directory)].compactMap { $0 }
        let resolver = PathResolver(bases: bases.enumerated().filter { !bases.prefix($0.offset).contains($0.element) }.map(\.element)) { path in
            if let answer = known[path] { return answer }
            if known.count > 5000 { known.removeAll() }
            let answer = OutputLinks.isFile(path)
            known[path] = answer
            return answer
        }
        var scanner = OutputScanner(resolve: resolver.resolve)

        let deliver: (String) -> Void = { [weak self] raw in
            // Terminal colour codes would show as "[34m": there is no terminal here, so they go.
            let line = InitdToolText.plain(raw)
            let scanned = scanner.scan(line)
            DispatchQueue.main.async {
                guard let self else { return }
                self.keep(line, for: id)
                lines += 1
                if lines == Self.maxLines { self.onOutput?(id, "… more output not shown", []) }
                if lines < Self.maxLines { self.onOutput?(id, line, scanned.links) }
                if !scanned.diagnostics.isEmpty { self.onDiagnostics?(id, scanned.diagnostics) }
                if !openedBrowser, let match = Self.localURL.firstMatch(in: line, range: NSRange(line.startIndex..., in: line)), let range = Range(match.range, in: line) {
                    openedBrowser = true
                    self.onLocalURL?(String(line[range]).replacingOccurrences(of: "0.0.0.0", with: "localhost"), id)
                }
            }
        }

        // The end is told after the output's last line: the process can exit before its last lines are read. Both
        // are noted on the main thread; whichever comes second ends the run.
        var outputEnded = false
        var waitingEnd: (() -> Void)?
        pipe.fileHandleForReading.readabilityHandler = { handle in
            let data = handle.availableData
            guard !data.isEmpty else {
                handle.readabilityHandler = nil
                if !partial.isEmpty { deliver(String(decoding: partial, as: UTF8.self)) }
                partial.removeAll()
                DispatchQueue.main.async {
                    outputEnded = true
                    waitingEnd?()
                    waitingEnd = nil
                }
                return
            }
            partial.append(data)
            while let newline = partial.firstIndex(of: 0x0A) {
                let line = String(data: partial[partial.startIndex..<newline], encoding: .utf8) ?? ""
                partial.removeSubrange(partial.startIndex...newline)
                deliver(line)
            }
        }

        process.terminationHandler = { [weak self] finished in
            let ended = Date()
            let status = finished.terminationStatus
            let outcome: ScriptRun.Outcome = finished.terminationReason == .uncaughtSignal ? .stopped : status == 0 ? .passed : .failed(status: status)
            DispatchQueue.main.async {
                let end = { [weak self] in
                    guard let self else { return }
                    self.running[id] = nil
                    if let run = self.list.finish(id, outcome, at: ended) { self.onOutput?(id, run.endLine(at: ended), []) }
                    self.waiters.removeValue(forKey: id)?.forEach { $0() }
                    self.onChange?()
                }
                if outputEnded { return end() }
                waitingEnd = end
                // A child that keeps the output open (a server started in the background) does not hold the end back.
                DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
                    guard let end = waitingEnd else { return }
                    waitingEnd = nil
                    pipe.fileHandleForReading.readabilityHandler = nil
                    end()
                }
            }
        }

        onConfigurationStart?(run, configuration)
        onStart?(run)
        onOutput?(id, "▶ " + shown.joined(separator: " "), [])
        do {
            try process.run()
            running[id] = process
        } catch {
            list.finish(id, .failed(status: -1), at: Date())
            keep(error.localizedDescription, for: id)
            onOutput?(id, "✗ \(run.label): \(error.localizedDescription)", [])
        }
        // Runs that fell off the list take their output with them.
        tails = tails.filter { list.run($0.key) != nil }
        onChange?()
        return run
    }

    /// Stops one run and every process it started (a server's children too, so its port is let go); its end is
    /// reported when the process exits. What ignores the polite signal is killed a few seconds later.
    /// `beforeQuitting`: the children are found and signalled before this returns, since the app goes next.
    func stop(_ id: UUID, beforeQuitting: Bool = false) {
        guard let process = running[id], process.isRunning else { return }
        let root = process.processIdentifier
        func tree() -> [Int32] {
            let ps = Subprocess.run(["ps", "-A", "-o", "pid=,ppid="], in: URL(fileURLWithPath: "/"))
            return ProcessTree.descendants(of: root, parents: ProcessTree.parents(String(decoding: ps.output, as: UTF8.self)))
        }
        if beforeQuitting {
            for pid in tree() { kill(pid, SIGTERM) }
            kill(root, SIGTERM)
            return
        }
        DispatchQueue.global(qos: .userInitiated).async {
            let children = tree()
            for pid in children { kill(pid, SIGTERM) }
            kill(root, SIGTERM)
            DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + 3) {
                // Only processes still under the run (or orphaned by it) and still alive; a reused pid is left alone.
                let left = Set(tree()).union(children.filter { kill($0, 0) == 0 && Self.parent(of: $0) == 1 })
                for pid in left { kill(pid, SIGKILL) }
                DispatchQueue.main.async { if process.isRunning { kill(root, SIGKILL) } }
            }
        }
    }

    /// The folder holding `.git` at or above `directory`: paths a run prints are often from the project's root.
    private static func gitRoot(of directory: URL) -> String? {
        var folder = directory.standardizedFileURL
        while folder.path != "/" {
            if FileManager.default.fileExists(atPath: folder.appendingPathComponent(".git").path) { return folder.path }
            folder.deleteLastPathComponent()
        }
        return nil
    }

    /// A process's parent, from `ps`; nil when it has gone.
    private static func parent(of pid: Int32) -> Int32? {
        let ps = Subprocess.run(["ps", "-o", "ppid=", "-p", String(pid)], in: URL(fileURLWithPath: "/"))
        return Int32(String(decoding: ps.output, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines))
    }

    func stopAll(beforeQuitting: Bool = false) {
        for id in running.keys { stop(id, beforeQuitting: beforeQuitting) }
    }

    /// True while the run is going.
    func isRunning(_ id: UUID) -> Bool { running[id]?.isRunning == true }

    /// Clears the ended runs from the list.
    func clearEnded() {
        list.clearEnded()
        tails = tails.filter { list.run($0.key) != nil }
        onChange?()
    }
}
