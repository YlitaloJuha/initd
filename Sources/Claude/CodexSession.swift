import Foundation

/// Shared conversation surface. Claude controls such as checkpoint rewind are opt-in.
protocol ChatSession: AnyObject {
    var onEvent: (@MainActor (ClaudeSession.Event) -> Void)? { get set }
    var sessionID: String? { get }
    var isLaunched: Bool { get }
    func resume(_ id: String, fork: Bool)
    @discardableResult func send(_ prompt: String, uuid: String) -> String?
    func interrupt()
    func terminate()
    func respond(_ request: PermissionRequest, _ reply: PermissionReply)
    func setPermissionMode(_ mode: String)
    func restoreUsualMode()
    func observePermissionMode(_ mode: String)
    @discardableResult func sendControlIfRunning(_ request: [String: JSONValue], reply: ((ControlReply) -> Void)?) -> Bool
}

extension ChatSession {
    @discardableResult func send(_ prompt: String) -> String? { send(prompt, uuid: UUID().uuidString.lowercased()) }
    func resume(_ id: String) { resume(id, fork: false) }
    func allow(_ request: PermissionRequest, rules: [JSONValue] = []) {
        respond(request, .allow(updatedInput: request.input, updatedPermissions: rules))
    }
    func deny(_ request: PermissionRequest, message: String) { respond(request, .deny(message: message)) }
}

extension ClaudeSession: ChatSession {}

/// One local app-server per active Codex turn. The durable thread ID survives closing
/// the process. Resuming reapplies this turn's working folder, sandbox and MCP grant.
final class CodexSession: ChatSession {
    var onEvent: (@MainActor (ClaudeSession.Event) -> Void)?
    private(set) var sessionID: String?
    private var fork = false
    private var onlyModels = false
    private var queriedCatalogue = false
    private let folder: URL
    private let inputs: SessionInputs
    private let options: () -> LaunchOptions
    private var process: Process?
    private var input: FileHandle?
    private let writer = DispatchQueue(label: "initd.codex.write")
    private var stream = CodexStream()
    private var turnID: String?
    private var prompt = ""
    private var clientID: String?
    private var model: String?
    private var tokens: JSONValue?
    private var current = LaunchOptions()
    private var planning = false
    private var restricted = false
    private var pending: [String: JSONValue] = [:]
    private var timeout: DispatchWorkItem?
    private var stopping = false
    var isLaunched: Bool { process != nil }

    init(folder: URL, inputs: SessionInputs, options: @escaping () -> LaunchOptions) {
        self.folder = folder
        self.inputs = inputs
        self.options = options
    }

    func resume(_ id: String, fork: Bool) { sessionID = id; self.fork = fork }
    func setPermissionMode(_ mode: String) { planning = mode == "plan" }
    func restoreUsualMode() { planning = false }
    func observePermissionMode(_ mode: String) {}
    func sendControlIfRunning(_ request: [String: JSONValue], reply: ((ControlReply) -> Void)?) -> Bool { false }

    /// A discovery process cannot start a thread or submit a turn.
    func loadModels() {
        onlyModels = true
        _ = start("", uuid: "")
    }

    func send(_ prompt: String, uuid: String) -> String? {
        guard !onlyModels else { return nil }
        return start(prompt, uuid: uuid)
    }

    private func start(_ prompt: String, uuid: String) -> String? {
        guard process == nil else { return nil }
        clientID = uuid
        model = nil
        tokens = nil
        guard let executable = ChatProvider.codex.executable else {
            fail("Codex CLI is missing. Open Providers to install it.")
            return nil
        }
        let child = Process(), stdin = Pipe(), stdout = Pipe()
        self.prompt = prompt
        current = options()
        restricted = inputs.readOnly != nil || planning
        stream = CodexStream()
        stopping = false
        child.executableURL = executable
        child.currentDirectoryURL = folder
        child.arguments = ["app-server", "--listen", "stdio://"]
        var environment = ChatProvider.subscriptionEnvironment(ClaudeSession.environment)
        environment["INITD_CHAT_MCP"] = current.tools?.token
        child.environment = environment
        child.standardInput = stdin
        child.standardOutput = stdout
        child.standardError = FileHandle.nullDevice
        ClaudeSession.ignoreBrokenPipes()
        do { try child.run() } catch {
            fail("Could not start Codex. " + error.localizedDescription)
            return nil
        }
        process = child
        input = stdin.fileHandleForWriting
        let reader = stdout.fileHandleForReading
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            var buffer = Data()
            while true {
                let more = reader.availableData
                if more.isEmpty { break }
                buffer.append(more)
                while let newline = buffer.firstIndex(of: 10) {
                    let line = buffer[..<newline]
                    defer { buffer.removeSubrange(...newline) }
                    guard let obj = try? JSONSerialization.jsonObject(with: line) else { continue }
                    let message = JSONValue(obj)
                    DispatchQueue.main.async { [weak self] in
                        guard let self, self.process === child else { return }
                        self.receive(message)
                    }
                }
            }
            DispatchQueue.main.async { [weak self] in
                guard let self, self.process === child else { return }
                self.fail("Codex closed before finishing. Check your CLI and subscription in Providers.")
            }
        }
        setTimeout(child, seconds: 45)
        write(CodexProtocol.initialize)
        return uuid
    }

    private func write(_ value: JSONValue) {
        guard let input else { return }
        let bytes = Data((value.json + "\n").utf8)
        writer.async { try? input.write(contentsOf: bytes) }
    }

    private func setTimeout(_ child: Process, seconds: Int) {
        timeout?.cancel()
        let timer = DispatchWorkItem { [weak self, weak child] in
            guard let self, let child, self.process === child else { return }
            self.fail("Codex did not respond. Check Providers and try again.")
        }
        timeout = timer
        DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(seconds), execute: timer)
    }

    @MainActor private func receive(_ value: JSONValue) {
        if let method = value["method"]?.string {
            let params = value["params"] ?? .null
            if let id = value["id"] {
                if let ask = CodexProtocol.approval(method, id: id, params: params) {
                    guard !restricted, !stopping, pending.isEmpty, params["threadId"]?.string == sessionID else {
                        write(CodexProtocol.decision(id, allow: false))
                        return
                    }
                    pending[ask.requestID] = id
                    onEvent?(.stream(.permissionRequest(ask)))
                } else {
                    write(.object(["id": id, "error": .object(["code": .int(-32601), "message": .string("Unsupported request")])]))
                }
                return
            }
            if method == "account/rateLimits/updated", let rates = params["rateLimits"], let usage = CodexProtocol.limits(rates) {
                onEvent?(.stream(.rateLimit(usage)))
                return
            }
            guard let sessionID, params["threadId"]?.string == sessionID else { return }
            if let turnID, let incoming = params["turnId"]?.string, incoming != turnID { return }
            switch method {
            case "thread/tokenUsage/updated": tokens = params["tokenUsage"]
            case "turn/started": started(params["turn"]?["id"]?.string)
            case "turn/completed":
                guard let turn = params["turn"], turnID == nil || turn["id"]?.string == turnID else { return }
                finish(CodexProtocol.end(turn))
            case "serverRequest/resolved":
                if let key = params["requestId"]?.json, pending.removeValue(forKey: key) != nil {
                    onEvent?(.stream(.permissionWithdrawn(requestID: key)))
                }
            default:
                for event in stream.events(method, params) { onEvent?(.stream(event)) }
            }
            return
        }
        guard let id = value["id"]?.int else { return }
        if let error = value["error"]?["message"]?.string {
            if onlyModels { terminate(); return }
            if id != 6 { fail("Codex · " + String(error.prefix(600))) }
            return
        }
        guard let result = value["result"] else { return }
        switch id {
        case 1:
            write(.object(["method": .string("initialized")]))
            write(CodexProtocol.request(2, "account/read", ["refreshToken": .bool(false)]))
        case 2:
            guard result["account"]?["type"]?.string == "chatgpt" else {
                fail("Sign in with ChatGPT in Providers to use Codex.")
                return
            }
            if onlyModels || (!queriedCatalogue && CodexModels.available.isEmpty) {
                write(CodexProtocol.request(6, "model/list", ["limit": .int(100)]))
                queriedCatalogue = true
            }
            guard !onlyModels else { return }
            var instructions = SessionAssembler.prompt(inputs, tools: current.tools != nil).text
            if planning { instructions += "\nPlan only. Leave files unchanged. Ask the user to turn off Plan first before implementing." }
            write(CodexProtocol.thread(folder: folder.path, resume: sessionID, fork: fork, options: current,
                                       instructions: instructions, readOnly: restricted))
        case 3:
            guard !onlyModels else { terminate(); return }
            guard let thread = result["thread"]?["id"]?.string, !thread.isEmpty else {
                fail("Codex returned no thread ID.")
                return
            }
            sessionID = thread
            model = result["model"]?.string
            fork = false
            onEvent?(.stream(.initialized(SessionInfo(sessionID: thread, model: result["model"]?.string, cwd: folder.path))))
            write(CodexProtocol.turn(prompt, thread: thread, options: current))
            prompt = ""
        case 4: started(result["turn"]?["id"]?.string)
        case 6:
            let models = CodexProtocol.models(result)
            if !models.isEmpty { CodexModels.available = models }
            if onlyModels { terminate() }
        default: break
        }
    }

    private func started(_ id: String?) {
        guard let id, !stopping else { return }
        turnID = id
        timeout?.cancel()
    }

    func respond(_ request: PermissionRequest, _ reply: PermissionReply) {
        guard let id = pending.removeValue(forKey: request.requestID) else { return }
        if case .allow = reply { write(CodexProtocol.decision(id, allow: !restricted && !stopping)) }
        else { write(CodexProtocol.decision(id, allow: false)) }
    }

    func interrupt() {
        guard let process else { return }
        stopping = true
        guard let turnID, let sessionID else { fail("Stopped."); return }
        write(CodexProtocol.request(5, "turn/interrupt", ["threadId": .string(sessionID), "turnId": .string(turnID)]))
        setTimeout(process, seconds: 5)
    }

    private func fail(_ message: String) {
        let result = TurnResult(subtype: "failed", isError: true, text: message, terminalReason: stopping ? "aborted" : nil)
        finish(result)
    }

    private func finish(_ incoming: TurnResult) {
        var result = incoming
        result.clientTurnID = clientID
        result.sessionID = sessionID
        if !result.isError { result.text = stream.lastAnswer }
        if let model { result.modelUsage[model] = TurnResult.ModelUsage(contextWindow: tokens?["modelContextWindow"]?.int) }
        result.contextTokens = tokens?["last"]?["totalTokens"]?.int
        let completed = result
        let callback = onEvent
        terminate()
        DispatchQueue.main.async { callback?(.stream(.turnDone(completed))) }
    }

    func terminate() {
        timeout?.cancel()
        timeout = nil
        pending.removeAll()
        turnID = nil
        prompt = ""
        current = LaunchOptions()
        guard let child = process else { return }
        process = nil
        if let input { writer.async { try? input.close() } }
        input = nil
        DispatchQueue.global().asyncAfter(deadline: .now() + 1) {
            if child.isRunning { child.terminate() }
        }
    }
}

/// Prefer the signed-in CLI's catalogue to hard-coded model IDs.
enum CodexModels {
    static var available: [ModelCatalog.Choice] = (UserDefaults.standard.stringArray(forKey: "codexModelIDs") ?? [])
        .map { .init(id: $0, name: $0) } {
        didSet { UserDefaults.standard.set(available.map(\.id), forKey: "codexModelIDs") }
    }
    private static var discovery: CodexSession?
    static func refresh() {
        discovery?.terminate()
        let folder = FileManager.default.temporaryDirectory
        let query = CodexSession(folder: folder, inputs: SessionInputs(repoName: "", repoPath: folder.path),
                                 options: { LaunchOptions() })
        discovery = query
        query.loadModels()
    }
    static let efforts = ["low", "medium", "high", "xhigh"]
}
