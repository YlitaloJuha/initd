import Foundation
import Network

/// Serves initd's own tools (`InitdTool`) to the sessions it starts: MCP over HTTP on 127.0.0.1, on a port the
/// system picks, with a token for each session that names it. Nothing outside this Mac can reach it, and a session
/// can only ask about itself. Connections are read on a background queue; calls are answered on the main thread by
/// `handler`, which owns the editor and the runs.
final class InitdToolServer {
    static let shared = InitdToolServer()

    /// Answers one tool call for a session (its `SessionRecord.id`). Set by the window.
    var handler: ((InitdTool, [String: JSONValue], String) async -> MCPToolResult)?

    private var listener: NWListener?
    private let queue = DispatchQueue(label: "initd.tools", qos: .userInitiated)
    private let lock = NSLock()
    private var port: UInt16?
    /// Token → the session it names, and whether that session is read-only.
    private var sessions: [String: (id: String, readOnly: Bool)] = [:]
    private var tokens: [String: String] = [:]

    /// Starts listening, once. Sessions launched before the port is known start without the tools.
    func start() {
        guard listener == nil else { return }
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = .hostPort(host: .ipv4(.loopback), port: .any)
        parameters.acceptLocalOnly = true
        guard let listener = try? NWListener(using: parameters) else {
            NSLog("initd: the tool server could not start")
            return
        }
        listener.stateUpdateHandler = { [weak self, weak listener] state in
            switch state {
            case .ready:
                guard let self, let port = listener?.port?.rawValue else { return }
                self.lock.withLock { self.port = port }
            case .failed(let error):
                NSLog("initd: the tool server stopped: %@", "\(error)")
            default:
                break
            }
        }
        listener.newConnectionHandler = { [weak self] connection in self?.serve(connection) }
        listener.start(queue: queue)
        self.listener = listener
    }

    /// Where a session reaches the tools: the same token for the same session for as long as the app runs.
    func access(session id: String, readOnly: Bool) -> InitdToolAccess? {
        lock.withLock {
            guard let port else { return nil }
            let token = tokens[id] ?? UUID().uuidString + UUID().uuidString
            tokens[id] = token
            sessions[token] = (id, readOnly)
            return InitdToolAccess(port: port, token: token)
        }
    }

    // MARK: Connections

    private func serve(_ connection: NWConnection) {
        connection.start(queue: queue)
        receive(connection, buffer: Data())
    }

    private func receive(_ connection: NWConnection, buffer: Data) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 64 << 10) { [weak self] data, _, complete, error in
            guard let self else { return connection.cancel() }
            var buffer = buffer
            if let data { buffer.append(data) }
            switch HTTPRequest.parse(buffer) {
            case .incomplete:
                if complete || error != nil { connection.cancel() } else { self.receive(connection, buffer: buffer) }
            case .invalid:
                self.reply(connection, HTTPReply.make(400))
            case .request(let request):
                self.answer(request, on: connection)
            }
        }
    }

    private func answer(_ request: HTTPRequest, on connection: NWConnection) {
        guard request.path.split(separator: "?").first == "/mcp" else { return reply(connection, HTTPReply.make(404)) }
        guard let token = request.bearer, let session = lock.withLock({ sessions[token] }) else {
            return reply(connection, HTTPReply.make(401))
        }
        // Every reply is plain JSON, so there is no event stream to open (GET) or session to end (DELETE).
        guard request.method == "POST" else { return reply(connection, HTTPReply.make(405)) }
        let tools = InitdTool.offered(readOnly: session.readOnly)
        let body = request.body
        Task { @MainActor [weak self] in
            let data = await MCPServing.respond(to: body, tools: tools) { tool, arguments in
                guard let handler = self?.handler else { return .error("initd is not ready yet.") }
                return await handler(tool, arguments, session.id)
            }
            self?.reply(connection, data.map { HTTPReply.make(200, body: $0) } ?? HTTPReply.make(202))
        }
    }

    private func reply(_ connection: NWConnection, _ data: Data) {
        connection.send(content: data, completion: .contentProcessed { _ in connection.cancel() })
    }
}
