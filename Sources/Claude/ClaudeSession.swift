import Foundation

/// A long-lived `claude` process for one conversation, spoken to in newline-delimited JSON on
/// stdin/stdout. Staying alive between turns avoids a process launch per message, and lets the
/// CLI ask the app for permission instead of refusing. There is no terminal emulation anywhere.
///
/// Every line the CLI prints goes through `StreamParser` and reaches `onEvent` on the main thread. The session keeps
/// only what it needs itself: the session id to resume, whether a turn is open, and replies it is waiting for.
final class ClaudeSession {
    enum Event {
        case stream(StreamEvent)
        /// Claude Code no longer had the stored session (it keeps them for 30 days). A fresh session has started and
        /// the same message was sent to it.
        case resumeFailed
        /// The process ended; non-nil when it failed.
        case exited(String?)
    }

    var onEvent: (@MainActor (Event) -> Void)?
    /// The session the next launch resumes. Only ever set on the main thread, from `system/init`, so it follows the
    /// CLI when `/clear` starts a new session.
    private(set) var sessionID: String?
    /// True from sending a message until its result arrives.
    private(set) var turnOpen = false

    private let directory: URL
    /// Builds the launch for the permission mode the process should start in. The owner decides the rest (model,
    /// effort, hooks), so the session holds no launch flags of its own.
    private let launch: (_ permissionMode: String) -> SessionLaunch
    private var process: Process?
    private var input: FileHandle?
    /// The id this process was started to resume. The CLI exits before `init` when it no longer has that session.
    private var resumedFrom: String?
    private var sawInit = false
    /// Messages written to this process before its first `init`, to send again if resuming fails.
    private var unconfirmed: [[String: Any]] = []
    private var replies: [String: (ControlReply) -> Void] = [:]

    init(directory: URL, launch: @escaping (_ permissionMode: String) -> SessionLaunch) {
        self.directory = directory
        self.launch = launch
    }

    /// True while a `claude` process is running for this conversation.
    var isLaunched: Bool { process?.isRunning == true }

    /// Sends a control request built in `Sources/Core`, only when the process runs (a control request never starts
    /// one). Returns false when there was no process to ask.
    @discardableResult
    func sendControlIfRunning(_ request: [String: JSONValue], reply: ((ControlReply) -> Void)? = nil) -> Bool {
        guard isLaunched else { return false }
        sendControl(JSONValue.object(request).any as? [String: Any] ?? [:], reply: reply)
        return true
    }

    deinit { process?.terminate() }

    /// Continue an earlier conversation: the next launch of the process resumes this session.
    func resume(_ id: String, fork: Bool = false) {
        guard process == nil else { return }
        sessionID = id
        forking = fork
    }

    /// The next launch resumes a copy of `sessionID` under a new id; cleared once the CLI says which.
    private var forking = false

    /// Looks in the usual install locations; a GUI app does not inherit the shell's PATH.
    /// Debug builds take `-claudeExecutable <path>` first, so a fake CLI can stand in for tests and screenshots.
    static func locate() -> URL? {
        #if DEBUG
        if let path = UserDefaults.standard.string(forKey: "claudeExecutable"), !path.isEmpty {
            return FileManager.default.isExecutableFile(atPath: path) ? URL(fileURLWithPath: path) : nil
        }
        #endif
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let candidates = ["\(home)/.local/bin/claude", "\(home)/.claude/local/claude", "/opt/homebrew/bin/claude", "/usr/local/bin/claude"]
        return candidates.first { FileManager.default.isExecutableFile(atPath: $0) }.map { URL(fileURLWithPath: $0) }
    }

    static var environment: [String: String] {
        var environment = ProcessInfo.processInfo.environment
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        environment["GIT_TERMINAL_PROMPT"] = "0" // never hang waiting for a password
        environment["PATH"] = ["\(home)/.local/bin", "/opt/homebrew/bin", "/usr/local/bin", environment["PATH"] ?? "/usr/bin:/bin"].joined(separator: ":")
        #if DEBUG
        // For scripts/fake-claude.sh: which recorded stream to play, and where to log what the app wrote.
        if let stream = UserDefaults.standard.string(forKey: "fakeStream") { environment["INITD_FAKE_STREAM"] = stream }
        if let log = UserDefaults.standard.string(forKey: "fakeLog") { environment["INITD_FAKE_LOG"] = log }
        #endif
        return environment
    }

    /// Writing to a process that has just exited must fail quietly, not end the app with SIGPIPE.
    static func ignoreBrokenPipes() { _ = brokenPipesIgnored }
    private static let brokenPipesIgnored: Void = { signal(SIGPIPE, SIG_IGN) }()

    // MARK: Talking to the process

    /// Sends a message. Returns the uuid it is stored under: Claude Code echoes it back and later accepts it to rewind
    /// to this point. Nil when the process could not start.
    @discardableResult
    func send(_ prompt: String, uuid: String = UUID().uuidString.lowercased()) -> String? {
        guard launchIfNeeded() else { return nil }
        let message: [String: Any] = ["type": "user", "uuid": uuid, "message": ["role": "user", "content": prompt]]
        if !sawInit { unconfirmed.append(message) }
        turnOpen = true
        write(message)
        return uuid
    }

    /// Lets the tool run, with its input as asked or as changed by the user, and any of the CLI's suggested rules the
    /// user chose (sent back as `updatedPermissions`, so the CLI stops asking for similar calls).
    func allow(_ request: PermissionRequest, updatedInput: [String: JSONValue]? = nil, rules: [JSONValue] = []) {
        respond(request, .allow(updatedInput: updatedInput ?? request.input, updatedPermissions: rules))
    }

    /// Refuses the tool. The message reaches Claude as the tool's result, so it should say why and what to do instead.
    func deny(_ request: PermissionRequest, message: String) {
        respond(request, .deny(message: message))
    }

    /// Answers a permission request with a reply built in `Sources/Core` (questions, plans, rules).
    func respond(_ request: PermissionRequest, _ reply: PermissionReply) {
        guard let line = reply.line(requestID: request.requestID).object else { return }
        write(line.any)
    }

    /// The mode the CLI is in, or will start in; nil until something sets one, so the first launch passes no
    /// `--permission-mode` and Claude Code starts in the user's own default (`defaultMode` in its settings, such as
    /// auto). `plan` makes Claude plan and ask (ExitPlanMode) before changing anything.
    private(set) var permissionMode: String?
    /// The last mode that was not plan, set or reported: what leaving plan mode goes back to.
    private var usualMode: String?

    /// Changes the permission mode: at once with `set_permission_mode` when the process runs (verified with
    /// CLI 2.1.330; it reports "manual" back as "default"), otherwise from the next launch.
    /// Sent even when the mode seems unchanged: what the app last heard may be a line behind, and a repeat is harmless.
    func setPermissionMode(_ mode: String) {
        permissionMode = mode
        if mode != "plan" { usualMode = mode }
        if let process, process.isRunning { sendControl(["subtype": "set_permission_mode", "mode": mode]) }
    }

    /// Leaves plan mode for the mode the session was in before it, else the user's Claude Code default, else manual.
    func restoreUsualMode() {
        let home = FileManager.default.homeDirectoryForCurrentUser
        setPermissionMode(usualMode ?? PermissionDefaults.mode(folder: directory, home: home) ?? PermissionDefaults.manual)
    }

    /// Follows a mode change the CLI reports (`system/init`, `system/status`), so the next change starts from the
    /// truth. The CLI calls the manual mode "default".
    func observePermissionMode(_ mode: String) {
        let mode = PermissionDefaults.normal(mode)
        permissionMode = mode
        if mode != "plan" { usualMode = mode }
    }

    /// Sends a control request (`interrupt`, `set_model`, `get_context_usage`, …). `reply` runs on the main thread when
    /// the CLI answers. Returns the request id.
    @discardableResult
    func sendControl(_ request: [String: Any], reply: ((ControlReply) -> Void)? = nil) -> String {
        let id = "initd-" + UUID().uuidString.lowercased()
        if let reply { replies[id] = reply }
        write(["type": "control_request", "request_id": id, "request": request])
        return id
    }

    /// Stops the current turn but keeps the session, so the next message continues the conversation.
    func interrupt() {
        guard turnOpen else { return }
        sendControl(["subtype": "interrupt"])
    }

    /// Ends the process for good. A running turn is interrupted first and the input closed, so Claude Code can finish
    /// the turn and save the session itself; only a process still there a second later is killed.
    func terminate() {
        guard let process else { return }
        if turnOpen { sendControl(["subtype": "interrupt"]) }
        try? input?.close()
        input = nil
        self.process = nil
        turnOpen = false
        DispatchQueue.global().asyncAfter(deadline: .now() + 1) {
            if process.isRunning { process.terminate() }
        }
    }

    /// For quitting: ends every session the same way, waiting at most a second in all before killing what is left.
    static func terminateAll(_ sessions: [ClaudeSession]) {
        let processes = sessions.compactMap(\.process)
        sessions.forEach { $0.terminate() }
        let deadline = Date().addingTimeInterval(1)
        while processes.contains(where: \.isRunning), Date() < deadline { usleep(20_000) }
        for process in processes where process.isRunning { process.terminate() }
    }

    private func write(_ object: [String: Any]) {
        guard let input, var data = try? JSONSerialization.data(withJSONObject: object, options: .withoutEscapingSlashes) else { return }
        Self.trace(String(data: data, encoding: .utf8) ?? "", sent: true)
        data.append(0x0A)
        try? input.write(contentsOf: data)
    }

    // MARK: Launch

    private func launchIfNeeded() -> Bool {
        if let process, process.isRunning { return true }
        Self.ignoreBrokenPipes()
        guard let executable = ChatProvider.claude.executable else {
            emit(.exited("Could not find the claude CLI. Install Claude Code, then try again."))
            return false
        }

        // Everything about the launch (settings, permission mode, model, effort) comes from `SessionAssembler`,
        // asked afresh each time so a relaunch follows what the user chose since.
        // `-claudeArguments "--debug"` passes extra flags to every session, for testing.
        let extra = (UserDefaults.standard.string(forKey: "claudeArguments") ?? "").split(separator: " ").map(String.init)
        let arguments = SessionAssembler.processArguments(resume: sessionID, fork: forking, launch: launch(permissionMode ?? ""), extra: extra)

        let process = Process()
        let stdin = Pipe(), stdout = Pipe(), stderr = Pipe()
        process.executableURL = executable
        process.arguments = arguments
        process.currentDirectoryURL = directory
        var environment = ChatProvider.subscriptionEnvironment(Self.environment)
        // File checkpoints: the CLI keeps each edited file's state before every user message, so Undo turn can
        // put it back with `rewind_files` (verified with CLI 2.1.330). Only Claude's edit tools are covered.
        environment["CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING"] = "true"
        process.environment = environment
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
        resumedFrom = sessionID
        sawInit = false
        unconfirmed = []

        Task.detached(priority: .userInitiated) { [weak self] in
            var parser = StreamParser()
            var line = Data()
            do {
                // Split on newline bytes only: a reply may contain U+2028, which a text line reader would split on.
                for try await byte in stdout.fileHandleForReading.bytes {
                    guard byte == 0x0A else {
                        line.append(byte)
                        continue
                    }
                    let text = String(decoding: line, as: UTF8.self)
                    line.removeAll(keepingCapacity: true)
                    Self.trace(text, sent: false)
                    let events = parser.parse(text)
                    if !events.isEmpty { await self?.deliver(events) }
                }
            } catch {}
            process.waitUntilExit()
            stderr.fileHandleForReading.readabilityHandler = nil
            await self?.ended(process, errors: errors.text)
        }
        return true
    }

    @MainActor private func deliver(_ events: [StreamEvent]) {
        for event in events {
            switch event {
            case .initialized(let info):
                sawInit = true
                unconfirmed = []
                if !info.sessionID.isEmpty { sessionID = info.sessionID }
                forking = false // the copy has its own id now; a relaunch resumes that
            case .turnDone:
                turnOpen = false
            case .commandLifecycle(_, "started"):
                // A message written mid-turn that the CLI runs as its own turn after the result: open again, so
                // Stop still interrupts it.
                turnOpen = true
            case .controlResponse(let reply):
                replies.removeValue(forKey: reply.requestID)?(reply)
            case .controlRequest(let id, let subtype):
                // Nothing in initd handles this request; answering at once means the CLI never waits for it.
                write(["type": "control_response", "response": ["subtype": "error", "request_id": id, "error": "initd does not handle \(subtype)"]])
            default:
                break
            }
            onEvent?(.stream(event))
        }
    }

    @MainActor private func ended(_ ended: Process, errors: String) {
        guard ended === process else { return } // terminated on purpose, or already replaced
        process = nil
        input = nil
        turnOpen = false
        if resumedFrom != nil, !sawInit, !unconfirmed.isEmpty {
            // Exited before saying init while resuming: the stored session is gone. Start a fresh one, once, with the
            // same messages. The fresh process resumes nothing, so this cannot repeat.
            let messages = unconfirmed
            sessionID = nil
            resumedFrom = nil
            onEvent?(.resumeFailed)
            guard launchIfNeeded() else { return }
            unconfirmed = messages
            turnOpen = true
            messages.forEach(write)
            return
        }
        onEvent?(.exited(ended.terminationStatus != 0 ? errors : nil))
    }

    private func emit(_ event: Event) {
        let handler = onEvent
        Task { @MainActor in handler?(event) }
    }

    // MARK: Tracing

    /// `INITD_TRACE=1` prints the protocol to stderr, cut short. In Debug builds `-traceFile <path>` appends every line
    /// in full: what the CLI printed as is, and what the app wrote as {"sent": …}, the form the recorded fixtures use.
    private static let tracing = ProcessInfo.processInfo.environment["INITD_TRACE"] != nil
    private static let traceQueue = DispatchQueue(label: "initd.claude.trace")
    #if DEBUG
    private static let traceFile: FileHandle? = {
        guard let path = UserDefaults.standard.string(forKey: "traceFile"), !path.isEmpty else { return nil }
        if !FileManager.default.fileExists(atPath: path) { FileManager.default.createFile(atPath: path, contents: nil) }
        let handle = FileHandle(forWritingAtPath: path)
        _ = try? handle?.seekToEnd()
        return handle
    }()
    #endif

    private static func trace(_ line: String, sent: Bool) {
        if tracing { FileHandle.standardError.write(Data(((sent ? "→ " : "← ") + line.prefix(400) + "\n").utf8)) }
        #if DEBUG
        guard let file = traceFile else { return }
        let entry = (sent ? #"{"sent":"# + line + "}" : line) + "\n"
        traceQueue.async { try? file.write(contentsOf: Data(entry.utf8)) }
        #endif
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
