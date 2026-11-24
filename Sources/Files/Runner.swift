import Foundation

/// Runs scripts as plain child processes and hands their output back line by line.
/// No terminal: output becomes text in the conversation, and a localhost address opens the browser.
final class RunManager {
    var onOutput: ((String) -> Void)?
    var onLocalURL: ((String) -> Void)?
    var onChange: (() -> Void)?

    private var running: [UUID: Process] = [:]
    var runningCount: Int { running.count }

    private static let maxLines = 400
    private static let localURL = try! NSRegularExpression(pattern: #"https?://(localhost|127\.0\.0\.1|0\.0\.0\.0)(:\d+)?[^\s'")\]]*"#)

    func run(title: String, command: [String], in directory: URL) {
        let id = UUID()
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

        let started = Date()
        var partial = Data()
        var lines = 0
        var openedBrowser = false

        let deliver: (String) -> Void = { [weak self] line in
            DispatchQueue.main.async {
                guard let self else { return }
                lines += 1
                if lines == Self.maxLines { self.onOutput?("  … more output not shown") }
                if lines < Self.maxLines { self.onOutput?("  " + line) }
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
            let seconds = Date().timeIntervalSince(started)
            let status = finished.terminationStatus
            let stopped = finished.terminationReason == .uncaughtSignal
            DispatchQueue.main.async {
                guard let self else { return }
                self.running[id] = nil
                let time = seconds < 60 ? String(format: "%.1fs", seconds) : "\(Int(seconds / 60))m"
                self.onOutput?(stopped ? "■ \(title) stopped · \(time)" : status == 0 ? "✓ \(title) done · \(time)" : "✗ \(title) exited with \(status) · \(time)")
                self.onChange?()
            }
        }

        // Show paths relative to where the command runs; the full path is noise.
        let shown = command.map { $0.hasPrefix(directory.path + "/") ? String($0.dropFirst(directory.path.count + 1)) : ($0.hasPrefix("/") ? ($0 as NSString).lastPathComponent : $0) }
        onOutput?("▶ \(title)   " + shown.joined(separator: " "))
        do {
            try process.run()
            running[id] = process
            onChange?()
        } catch {
            onOutput?("✗ \(title): \(error.localizedDescription)")
        }
    }

    func stopAll() {
        running.values.forEach { $0.terminate() }
    }
}
