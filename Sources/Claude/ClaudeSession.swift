import Foundation

/// A long-lived `claude` process for one conversation, spoken to in newline-delimited JSON on
/// stdin/stdout. Staying alive between turns avoids a process launch per message, and lets the
/// CLI ask the app for permission instead of refusing. There is no terminal emulation anywhere.
final class ClaudeSession {
    struct Permission {
        let id: String
        let tool: String
        let detail: String
        let input: [String: Any]
    }

    enum Event {
        case textStart
        case text(String)
        case blockEnd
        case tool(String) // one-line description of a step
        case permission(Permission)
        case permissionWithdrawn(String) // answered elsewhere (a hook, another client); drop our prompt
        case turnDone(isError: Bool, message: String?)
        case exited(String?) // the process ended; non-nil when it failed
    }

    var onEvent: (@MainActor (Event) -> Void)?
    private(set) var sessionID: String?

    private let directory: URL
    private let extraArguments: [String]
    private var process: Process?
    private var input: FileHandle?
    private var terminating = false

    init(directory: URL, extraArguments: [String] = []) {
        self.directory = directory
        self.extraArguments = extraArguments
    }

    deinit { process?.terminate() }

    /// Continue an earlier conversation: the next launch of the process resumes this session.
    func resume(_ id: String) {
        if process == nil { sessionID = id }
    }

    /// Looks in the usual install locations; a GUI app does not inherit the shell's PATH.
    static func locate() -> URL? {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let candidates = ["\(home)/.local/bin/claude", "\(home)/.claude/local/claude", "/opt/homebrew/bin/claude", "/usr/local/bin/claude"]
        return candidates.first { FileManager.default.isExecutableFile(atPath: $0) }.map { URL(fileURLWithPath: $0) }
    }

    static var environment: [String: String] {
        var environment = ProcessInfo.processInfo.environment
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        environment["GIT_TERMINAL_PROMPT"] = "0" // never hang waiting for a password
        environment["PATH"] = ["\(home)/.local/bin", "/opt/homebrew/bin", "/usr/local/bin", environment["PATH"] ?? "/usr/bin:/bin"].joined(separator: ":")
        return environment
    }

    // MARK: Talking to the process

    func send(_ prompt: String) {
        guard launchIfNeeded() else { return }
        write(["type": "user", "message": ["role": "user", "content": prompt]])
    }

    func respond(to permission: Permission, allow: Bool) {
        let decision: [String: Any] = allow
            ? ["behavior": "allow", "updatedInput": permission.input]
            : ["behavior": "deny", "message": "The user declined this."]
        write(["type": "control_response", "response": ["subtype": "success", "request_id": permission.id, "response": decision]])
    }

    /// Stops the current turn but keeps the session, so the next message continues the conversation.
    func interrupt() {
        write(["type": "control_request", "request_id": UUID().uuidString, "request": ["subtype": "interrupt"]])
    }

    func terminate() {
        terminating = true
        process?.terminate()
        process = nil
        input = nil
    }

    private func write(_ object: [String: Any]) {
        guard let input, var data = try? JSONSerialization.data(withJSONObject: object) else { return }
        data.append(0x0A)
        Self.trace("→ ", String(data: data, encoding: .utf8) ?? "")
        try? input.write(contentsOf: data)
    }

    // MARK: Launch

    private func launchIfNeeded() -> Bool {
        if let process, process.isRunning { return true }
        guard let executable = Self.locate() else {
            emit(.exited("Could not find the claude CLI. Install Claude Code, then try again."))
            return false
        }

        var arguments = [
            "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
            "--include-partial-messages", "--permission-prompt-tool", "stdio", "--permission-mode", "manual",
        ]
        if let sessionID { arguments += ["--resume", sessionID] }
        arguments += extraArguments
        // A PermissionRequest hook from another tool can approve a request before initd's prompt is answered.
        // With this setting on, hooks are off for initd's sessions only; nothing in the user's own settings changes.
        if UserDefaults.standard.bool(forKey: Settings.ownPrompts) { arguments += ["--settings", #"{"disableAllHooks": true}"#] }
        let model = UserDefaults.standard.string(forKey: Settings.model) ?? ""
        if !model.isEmpty { arguments += ["--model", model] }
        // `-claudeArguments "--effort low"` passes extra flags to every session.
        arguments += (UserDefaults.standard.string(forKey: "claudeArguments") ?? "").split(separator: " ").map(String.init)

        let process = Process()
        let stdin = Pipe(), stdout = Pipe(), stderr = Pipe()
        process.executableURL = executable
        process.arguments = arguments
        process.currentDirectoryURL = directory
        process.environment = Self.environment
        process.standardInput = stdin
        process.standardOutput = stdout
        process.standardError = stderr

        // Drain stderr as it arrives so a chatty process can never block on a full pipe.
        let errors = ErrorBuffer()
        stderr.fileHandleForReading.readabilityHandler = { handle in errors.append(handle.availableData) }

        do {
            try process.run()
        } catch {
            emit(.exited(error.localizedDescription))
            return false
        }
        self.process = process
        self.input = stdin.fileHandleForWriting
        terminating = false

        Task.detached(priority: .userInitiated) { [weak self] in
            do {
                for try await line in stdout.fileHandleForReading.bytes.lines {
                    guard let self else { break }
                    for event in self.parse(line) { await self.onEvent?(event) }
                }
            } catch {}
            process.waitUntilExit()
            stderr.fileHandleForReading.readabilityHandler = nil
            guard let self else { return }
            let failed = process.terminationStatus != 0 && !self.terminating
            await self.onEvent?(.exited(failed ? errors.text : nil))
        }
        return true
    }

    private func emit(_ event: Event) {
        let handler = onEvent
        Task { @MainActor in handler?(event) }
    }

    // MARK: Parsing

    /// Set INITD_TRACE=1 to print the raw protocol to stderr.
    private static let tracing = ProcessInfo.processInfo.environment["INITD_TRACE"] != nil
    private static func trace(_ prefix: String, _ line: String) {
        guard tracing else { return }
        FileHandle.standardError.write(Data((prefix + line.prefix(400) + "\n").utf8))
    }

    private func parse(_ line: String) -> [Event] {
        Self.trace("← ", line)
        guard let data = line.data(using: .utf8),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let type = object["type"] as? String
        else { return [] }

        // Events from sub-agents carry a parent id; only the top-level conversation is shown.
        let isTopLevel = object["parent_tool_use_id"] == nil || object["parent_tool_use_id"] is NSNull

        switch type {
        case "system":
            if object["subtype"] as? String == "init", let id = object["session_id"] as? String { sessionID = id }
            return []

        case "stream_event":
            guard isTopLevel, let event = object["event"] as? [String: Any], let kind = event["type"] as? String else { return [] }
            switch kind {
            case "content_block_start":
                let block = event["content_block"] as? [String: Any]
                return block?["type"] as? String == "text" ? [.textStart] : []
            case "content_block_delta":
                let delta = event["delta"] as? [String: Any]
                if delta?["type"] as? String == "text_delta", let text = delta?["text"] as? String { return [.text(text)] }
                return []
            case "content_block_stop":
                return [.blockEnd]
            default:
                return []
            }

        case "assistant":
            // Text already arrived as deltas; this message is only used for the steps it lists.
            guard isTopLevel, let message = object["message"] as? [String: Any], let content = message["content"] as? [[String: Any]] else { return [] }
            return content.compactMap { block in
                guard block["type"] as? String == "tool_use", let name = block["name"] as? String else { return nil }
                return .tool(Self.describe(name, block["input"] as? [String: Any] ?? [:]))
            }

        case "control_request":
            guard let id = object["request_id"] as? String,
                  let request = object["request"] as? [String: Any],
                  request["subtype"] as? String == "can_use_tool"
            else { return [] }
            let tool = request["display_name"] as? String ?? request["tool_name"] as? String ?? "a tool"
            let input = request["input"] as? [String: Any] ?? [:]
            let detail = (input["command"] as? String) ?? (request["description"] as? String) ?? ""
            return [.permission(Permission(id: id, tool: tool, detail: detail.replacingOccurrences(of: "\n", with: " "), input: input))]

        case "control_cancel_request":
            return (object["request_id"] as? String).map { [.permissionWithdrawn($0)] } ?? []

        case "result":
            let isError = object["is_error"] as? Bool ?? false
            return [.turnDone(isError: isError, message: isError ? object["result"] as? String : nil)]

        default:
            return []
        }
    }

    private static func describe(_ tool: String, _ input: [String: Any]) -> String {
        let detail = ["file_path", "command", "pattern", "path", "url", "description", "query"]
            .lazy.compactMap { input[$0] as? String }.first
        guard var detail else { return tool }
        if detail.hasPrefix("/") { detail = (detail as NSString).lastPathComponent }
        detail = detail.replacingOccurrences(of: "\n", with: " ")
        return "\(tool) · \(detail.prefix(80))"
    }
}

private final class ErrorBuffer: @unchecked Sendable {
    private let lock = NSLock()
    private var data = Data()

    func append(_ chunk: Data) {
        lock.lock()
        data.append(chunk)
        lock.unlock()
    }

    var text: String {
        lock.lock()
        defer { lock.unlock() }
        let string = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return string.isEmpty ? "claude exited with an error." : string
    }
}

/// Runs a command to completion and returns its output. Used for git, gh and one-shot model calls.
enum Shell {
    struct Result {
        let status: Int32
        let output: String
        let error: String
        var ok: Bool { status == 0 }
    }

    static func run(_ tool: String, _ arguments: [String], in directory: URL? = nil, input: String? = nil, timeout: TimeInterval? = nil) async -> Result {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let process = Process()
                let stdout = Pipe(), stderr = Pipe(), stdin = Pipe()
                process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
                process.arguments = [tool] + arguments
                process.currentDirectoryURL = directory
                process.environment = ClaudeSession.environment
                process.standardOutput = stdout
                process.standardError = stderr
                process.standardInput = input == nil ? FileHandle.nullDevice : stdin
                do { try process.run() } catch {
                    continuation.resume(returning: Result(status: -1, output: "", error: error.localizedDescription))
                    return
                }
                if let timeout {
                    DispatchQueue.global().asyncAfter(deadline: .now() + timeout) { if process.isRunning { process.terminate() } }
                }
                if let input {
                    try? stdin.fileHandleForWriting.write(contentsOf: Data(input.utf8))
                    try? stdin.fileHandleForWriting.close()
                }
                var errorData = Data()
                let group = DispatchGroup()
                group.enter()
                DispatchQueue.global().async {
                    errorData = stderr.fileHandleForReading.readDataToEndOfFile()
                    group.leave()
                }
                let outputData = stdout.fileHandleForReading.readDataToEndOfFile()
                group.wait()
                process.waitUntilExit()
                continuation.resume(returning: Result(
                    status: process.terminationStatus,
                    output: String(data: outputData, encoding: .utf8) ?? "",
                    error: String(data: errorData, encoding: .utf8) ?? ""
                ))
            }
        }
    }
}
