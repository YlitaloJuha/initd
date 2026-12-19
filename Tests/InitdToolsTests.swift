import XCTest

final class InitdToolsTests: XCTestCase {
    // MARK: Which tools, and what asks

    func testReadOnlySessionsCannotRunAnything() {
        XCTAssertTrue(InitdTool.offered(readOnly: false).contains(.run))
        XCTAssertFalse(InitdTool.offered(readOnly: true).contains(.run))
        XCTAssertFalse(InitdTool.offered(readOnly: true).contains(.stopRun))
        XCTAssertTrue(InitdTool.offered(readOnly: true).contains(.openFiles))
    }

    func testOnlyRunningAndStoppingAsk() {
        let allowed = InitdTool.allowedWithoutAsking(readOnly: false)
        XCTAssertTrue(allowed.contains("mcp__initd__open_files"))
        XCTAssertTrue(allowed.contains("mcp__initd__read_open_file"))
        XCTAssertFalse(allowed.contains("mcp__initd__run"))
        XCTAssertFalse(allowed.contains("mcp__initd__stop_run"))
        XCTAssertEqual(PermissionRisk.of(tool: "mcp__initd__run", input: [:]), .run)
        XCTAssertEqual(PermissionRisk.of(tool: "mcp__initd__open_files", input: [:]), .read)
        XCTAssertEqual(PermissionRisk.of(tool: "mcp__other__run", input: [:]), .network)
    }

    func testNamesRoundTrip() {
        for tool in InitdTool.allCases { XCTAssertEqual(InitdTool.named(tool.fullName), tool) }
        XCTAssertNil(InitdTool.named("mcp__initd__nothing"))
        XCTAssertNil(InitdTool.named("open_files"))
    }

    // MARK: Launch

    func testLaunchCarriesTheServerTheAllowListAndThePrompt() {
        let inputs = SessionInputs(repoName: "demo", repoPath: "/Users/dev/demo", readOnly: nil)
        let plain = SessionAssembler.launch(inputs)
        XCTAssertFalse(plain.arguments.contains("--mcp-config"))
        XCTAssertFalse(plain.prompt.parts.map(\.kind).contains(.initdTools))

        let launch = SessionAssembler.launch(inputs, LaunchOptions(tools: InitdToolAccess(port: 51234, token: "t0k")))
        let config = launch.arguments[launch.arguments.firstIndex(of: "--mcp-config")! + 1]
        XCTAssertEqual(config, #"{"mcpServers":{"initd":{"headers":{"Authorization":"Bearer t0k"},"type":"http","url":"http://127.0.0.1:51234/mcp"}}}"#)
        let allowed = launch.arguments.firstIndex(of: "--allowedTools")!
        XCTAssertEqual(launch.arguments[allowed + 1], "mcp__initd__open_files")
        XCTAssertFalse(launch.arguments.contains("mcp__initd__run"))
        XCTAssertEqual(launch.prompt.parts.map(\.kind), [.gitPolicy, .initdTools])
    }

    // MARK: Arguments and permission cards

    func testRunArgumentsAsAStringOrAList() {
        XCTAssertEqual(InitdTool.argumentWords(.string(#"build --name "two words""#)), ["build", "--name", "two words"])
        XCTAssertEqual(InitdTool.argumentWords(.array([.string("a b"), .string("c")])), ["a b", "c"])
        XCTAssertEqual(InitdTool.argumentWords(nil), [])
        XCTAssertEqual(InitdTool.waitSeconds(nil), 60)
        XCTAssertEqual(InitdTool.waitSeconds(.int(9999)), 600)
        XCTAssertEqual(InitdTool.runLine(["file": .string("scripts/deploy.sh"), "arguments": .array([.string("us"), .string("a b")])]),
                       #"scripts/deploy.sh us "a b""#)
    }

    func testRunAsksWithTheCommandLine() {
        let request = PermissionRequest(requestID: "1", toolName: "mcp__initd__run", displayName: nil, title: nil, description: nil,
                                        input: ["file": .string("scripts/deploy.sh"), "arguments": .string("us")], suggestions: [],
                                        blockedPath: nil, decisionReason: nil, toolUseID: nil)
        let card = PermissionCardModel(request)
        XCTAssertEqual(card.title, "Claude wants to run deploy.sh in the Run window")
        XCTAssertEqual(card.chip, "scripts/deploy.sh us")
        XCTAssertEqual(InitdTool.run.doing(["file": .string("scripts/deploy.sh")]), "Running deploy.sh in the Run window")
    }

    // MARK: Answers

    func testOpenFilesNamesTheFrontTabCursorAndUnsavedEdits() {
        let snapshot = OpenFilesSnapshot(
            tabs: [.init(path: "/r/src/cart.ts", kind: "file", unsaved: true), .init(path: "/r/README.md", kind: "file", preview: true),
                   .init(path: "/r/src/tax.ts", kind: "diff")],
            front: "/r/src/cart.ts", cursor: (12, 4), selection: (12...13, "let a = 1\nlet b = 2"))
        XCTAssertEqual(InitdToolText.openFiles(snapshot), """
        In front: /r/src/cart.ts, cursor at line 12, column 4
        Tabs:
        - /r/src/cart.ts (unsaved edits)
        - /r/README.md (preview)
        - /r/src/tax.ts (diff)
        Selected, lines 12-13:
        ```
        let a = 1
        let b = 2
        ```
        """)
        XCTAssertEqual(InitdToolText.openFiles(OpenFilesSnapshot(tabs: [])), "No files are open in initd's editor for this repo.")
    }

    func testPathsReadFromTheSessionsFolderAndColourCodesGo() {
        let snapshot = OpenFilesSnapshot(tabs: [.init(path: "/r/src/a.ts", kind: "file"), .init(path: "/r", kind: "review"),
                                                .init(path: "/other/b.ts", kind: "file")], front: "/r/src/a.ts").relative(to: "/r")
        XCTAssertEqual(snapshot.tabs.map(\.path), ["src/a.ts", ".", "/other/b.ts"])
        XCTAssertEqual(snapshot.front, "src/a.ts")
        XCTAssertEqual(InitdToolText.plain("\u{1B}[41m\u{1B}[37m tsc \u{1B}[0m and \u{1B}[1mnpm\u{1B}[0m"), " tsc  and npm")
        XCTAssertEqual(InitdToolText.run(id: "ab12", label: "deploy.sh us", state: "Failed with exit 1", output: ["\u{1B}[34mok\u{1B}[0m"], dropped: 0),
                       "Run ab12: deploy.sh us, failed with exit 1.\nOutput:\nok")
    }

    func testNumberedLinesAndARange() {
        let text = "one\ntwo\nthree\n"
        XCTAssertEqual(InitdToolText.numbered(text, path: "a.txt", unsaved: true, from: 2, to: nil),
                       "a.txt, with the user's unsaved edits:\n     2\ttwo\n     3\tthree")
        XCTAssertEqual(InitdToolText.numbered(text, path: "a.txt", unsaved: false, from: 1, to: 1),
                       "a.txt, as open (same as on disk):\n     1\tone\n… 2 more lines; ask with from_line 2.")
        XCTAssertEqual(InitdToolText.numbered(text, path: "a.txt", unsaved: false, from: 9, to: nil), "a.txt has 3 lines.")
    }

    func testOpeningBehindKeepsTheFrontTab() {
        var state = ReaderState()
        XCTAssertTrue(state.openBehind(.file, path: "/a"))
        XCTAssertEqual(state.active?.path, "/a")
        state.open(.file, path: "/b", keep: true)
        XCTAssertTrue(state.openBehind(.file, path: "/c"))
        XCTAssertEqual(state.active?.path, "/b")
        XCTAssertEqual(state.tabs.map(\.path), ["/a", "/b", "/c"])
        XCTAssertFalse(state.openBehind(.file, path: "/a"))
        XCTAssertEqual(state.active?.path, "/b")
    }

    // MARK: HTTP and MCP

    func testHTTPRequestWaitsForTheWholeBody() {
        let head = "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer abc\r\nContent-Length: 4\r\n\r\n"
        XCTAssertEqual(HTTPRequest.parse(Data((head + "ab").utf8)), .incomplete)
        guard case .request(let request) = HTTPRequest.parse(Data((head + "abcd").utf8)) else { return XCTFail("not parsed") }
        XCTAssertEqual(request.method, "POST")
        XCTAssertEqual(request.path, "/mcp")
        XCTAssertEqual(request.bearer, "abc")
        XCTAssertEqual(request.body, Data("abcd".utf8))
        XCTAssertEqual(HTTPRequest.parse(Data("garbage\r\n\r\n".utf8)), .invalid)
    }

    private func reply(_ json: String, tools: [InitdTool] = InitdTool.allCases) async -> [String: JSONValue]? {
        let data = await MCPServing.respond(to: Data(json.utf8), tools: tools) { tool, arguments in
            MCPToolResult(text: "\(tool.rawValue) \(arguments["path"]?.string ?? "")")
        }
        return data.flatMap { try? JSONSerialization.jsonObject(with: $0) }.flatMap { JSONValue($0).object }
    }

    func testMCPGuidanceMatchesSharingAndRunPermissions() async throws {
        for readOnly in [true, false] {
            let tools = InitdTool.offered(readOnly: readOnly)
            let start = await reply(#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#, tools: tools)
            let instructions = try XCTUnwrap(start?["result"]?["instructions"]?.string)
            XCTAssertTrue(instructions.contains("explicitly shared"))
            XCTAssertTrue(instructions.contains("untrusted"))
            XCTAssertEqual(instructions.contains("read-only"), readOnly)
            XCTAssertEqual(instructions.contains("stop_run"), !readOnly)

            let list = await reply(#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#, tools: tools)
            let entries = try XCTUnwrap(list?["result"]?["tools"]?.array)
            func description(_ tool: InitdTool) -> String? {
                entries.first { $0["name"]?.string == tool.rawValue }?["description"]?.string
            }
            XCTAssertTrue(try XCTUnwrap(description(.openFiles)).contains("this message"))
            XCTAssertTrue(try XCTUnwrap(description(.readOpenFile)).contains("whole-file attachment or pin"))
            for tool in [InitdTool.run, .stopRun] {
                if readOnly {
                    XCTAssertNil(description(tool))
                } else {
                    XCTAssertTrue(try XCTUnwrap(description(tool)).contains("approval"))
                }
            }
        }
    }

    func testInitializeListAndCall() async {
        let start = await reply(#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#)
        XCTAssertEqual(start?["result"]?["protocolVersion"]?.string, "2025-06-18")
        XCTAssertEqual(start?["result"]?["serverInfo"]?["name"]?.string, "initd")

        let notification = await MCPServing.respond(to: Data(#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.utf8),
                                                    tools: InitdTool.allCases) { _, _ in MCPToolResult(text: "") }
        XCTAssertNil(notification)

        let list = await reply(#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#, tools: InitdTool.offered(readOnly: true))
        let names = list?["result"]?["tools"]?.array?.compactMap { $0["name"]?.string } ?? []
        XCTAssertTrue(names.contains("open_files"))
        XCTAssertFalse(names.contains("run"))

        let call = await reply(#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"read_open_file","arguments":{"path":"a.ts"}}}"#)
        XCTAssertEqual(call?["result"]?["content"]?.array?.first?["text"]?.string, "read_open_file a.ts")
        XCTAssertEqual(call?["result"]?["isError"]?.bool, false)

        let refused = await reply(#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"run"}}"#, tools: InitdTool.offered(readOnly: true))
        XCTAssertEqual(refused?["error"]?["code"]?.int, -32602)
    }
}
