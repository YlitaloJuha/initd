import AppKit

/// initd's own tools, answered for the session that asks (`InitdToolServer`): its repo's open files, scripts, runs
/// and checks. What each tool is and what asks first are `Core/InitdTools.swift`; files and git are read off the main
/// thread.
extension MainWindowController {
    func wireInitdTools() {
        InitdToolServer.shared.handler = { [weak self] tool, arguments, sessionID in
            guard let self else { return .error("initd is closing.") }
            return await self.answer(tool, arguments, session: sessionID)
        }
        InitdToolServer.shared.start()
    }

    @MainActor
    private func answer(_ tool: InitdTool, _ arguments: [String: JSONValue], session id: String) async -> MCPToolResult {
        guard let conversation = chat.conversations[id] else { return .error("This session is not open in initd.") }
        let repo = conversation.target.repo
        let folder = conversation.target.workingCopy
        /// A path Claude gave: absolute, or from the session's folder.
        func resolve(_ key: String) -> String? {
            guard let path = arguments[key]?.string?.trimmingCharacters(in: .whitespaces), !path.isEmpty else { return nil }
            let expanded = (path as NSString).expandingTildeInPath
            return ReaderPaths.normal(expanded.hasPrefix("/") ? expanded : folder.appendingPathComponent(expanded).path)
        }

        switch tool {
        case .openFiles:
            guard let snapshot = conversation.sentExtras.editorSnapshot else {
                return .error("No editor snapshot was shared. Use the conversation or ask which file the user means.")
            }
            return MCPToolResult(text: snapshot)

        case .readOpenFile:
            guard let path = resolve("path") else { return .error("Give path.") }
            let from = arguments["from_line"]?.int, to = arguments["to_line"]?.int
            if let open = reader.openText(path) {
                let pins = chat.links.pins?(conversation.target.id).map(\.contextItem) ?? []
                if open.unsaved && !conversation.sentExtras.sharesBuffer(path, pins: pins) {
                    return .error("Unsaved text was not shared. Ask the user to attach the file or a selection.")
                }
                return MCPToolResult(text: InitdToolText.numbered(open.text, path: path, unsaved: open.unsaved, from: from, to: to))
            }
            let text = await Task.detached(priority: .userInitiated) { () -> String? in
                guard let size = try? URL(fileURLWithPath: path).resourceValues(forKeys: [.fileSizeKey]).fileSize, size < 4 << 20 else { return nil }
                return try? String(contentsOfFile: path, encoding: .utf8)
            }.value
            guard let text else { return .error("\(path) cannot be read as text.") }
            return MCPToolResult(text: InitdToolText.numbered(text, path: path, unsaved: false, from: from, to: to))

        case .openFile:
            guard let path = resolve("path") else { return .error("Give path.") }
            var folderFlag: ObjCBool = false
            guard FileManager.default.fileExists(atPath: path, isDirectory: &folderFlag), !folderFlag.boolValue else {
                return .error("\(path) is not a file.")
            }
            let show = arguments["show"]?.bool ?? false
            let line = arguments["line"]?.int
            reader.openForClaude(path, in: repo, line: line, show: show)
            if show { main.reveal(.reader) }
            return MCPToolResult(text: show ? "Opened \(path) in front" + (line.map { " at line \($0)" } ?? "") + "."
                : "Opened \(path) in a tab behind the one the user is reading; it is marked as new.")

        case .scripts:
            if let file = resolve("file") {
                return await scriptParameters(file)
            }
            return await scriptList(in: folder, repo: repo)

        case .run:
            guard let file = resolve("file") else { return .error("Give file.") }
            guard let runnable = await Task.detached(operation: { Runnable(file: URL(fileURLWithPath: file)) }).value else {
                return .error("\(file) is not something initd runs (Python, shell, package.json or a Makefile).")
            }
            let words = InitdTool.argumentWords(arguments["arguments"])
            let run = runs.run(title: runnable.file.lastPathComponent, command: runnable.baseCommand(repo: folder) + words, in: runnable.directory)
            await runs.waitForEnd(run.id, seconds: InitdTool.waitSeconds(arguments["wait_seconds"]))
            return runReport(run.id)

        case .runOutput:
            let wanted = arguments["run"]?.string
            guard let run = wanted.map({ id in runs.list.runs.first { $0.id.uuidString.lowercased().hasPrefix(id.lowercased()) } })
                    ?? runs.list.runs.max(by: { $0.started < $1.started }) else {
                return .error(wanted == nil ? "Nothing has run yet." : "No run \(wanted ?? "") in the list; it may have been cleared.")
            }
            return runReport(run.id, lines: arguments["lines"]?.int)

        case .stopRun:
            guard let wanted = arguments["run"]?.string,
                  let run = runs.list.running.first(where: { $0.id.uuidString.lowercased().hasPrefix(wanted.lowercased()) }) else {
                return .error("No such run is running.")
            }
            runs.stop(run.id)
            await runs.waitForEnd(run.id, seconds: 5)
            return runReport(run.id, lines: 20)

        case .problems:
            guard let report = HealthStore.shared.report(for: repo.id) else {
                HealthStore.shared.check(repo)
                return MCPToolResult(text: "The repo checks have not run yet; they are running now. Ask again in a moment.")
            }
            let found = report.results.filter { $0.state == .fails || $0.state == .couldNotTell }
            guard !found.isEmpty else { return MCPToolResult(text: "Every repo check passes.") }
            let lines = found.map { result -> String in
                var line = "- \(result.check.title)" + (result.state == .couldNotTell ? " (could not tell)" : "") + ": \(result.line)"
                if !result.evidence.isEmpty { line += "\n  Where: " + result.evidence.joined(separator: ", ") }
                if let fix = result.fix { line += "\n  Suggested fix: " + fix }
                return line
            }
            return MCPToolResult(text: lines.joined(separator: "\n"))
        }
    }

    /// A run's id (short), state and last lines.
    @MainActor
    private func runReport(_ id: UUID, lines: Int? = nil) -> MCPToolResult {
        guard let run = runs.list.run(id) else { return .error("That run is no longer in the list.") }
        let tail = runs.tails[id] ?? ([], 0)
        let keep = min(max(lines ?? 200, 1), 400)
        let shown = Array(tail.lines.suffix(keep))
        let text = InitdToolText.run(id: String(id.uuidString.lowercased().prefix(8)), label: [run.label, run.detail].filter { !$0.isEmpty }.joined(separator: " "),
                                     state: run.state, output: shown, dropped: tail.dropped + tail.lines.count - shown.count)
        return MCPToolResult(text: text, isError: { if case .failed = run.outcome { return true }; return false }())
    }

    /// The scripts git knows in the session's folder, the user's recent run configurations and the runs in the list.
    @MainActor
    private func scriptList(in folder: URL, repo: Repo) async -> MCPToolResult {
        let scripts = await Task.detached(priority: .userInitiated) { () -> [String] in
            (FileList.gitPaths(root: folder) ?? []).filter { Runnable.mightRun(($0 as NSString).lastPathComponent) }.sorted()
        }.value
        var lines: [String] = []
        let limit = 80
        lines.append(scripts.isEmpty ? "No scripts found." : "Scripts (give one as file to read its parameters, or to run):")
        lines += scripts.prefix(limit).map { "- \($0)" }
        if scripts.count > limit { lines.append("… and \(scripts.count - limit) more") }
        if runs.repoPath == repo.url.path, !runs.configurations.items.isEmpty {
            lines.append("Recently run by the user:")
            lines += runs.configurations.items.map { "- \($0.title): " + $0.command.joined(separator: " ") }
        }
        if !runs.list.isEmpty {
            lines.append("Runs in the Run window:")
            lines += runs.list.runs.map { "- \(String($0.id.uuidString.lowercased().prefix(8))): \($0.label) \($0.detail), \($0.state.lowercased())" }
        }
        return MCPToolResult(text: lines.joined(separator: "\n"))
    }

    /// One script's parameters and subcommands, read without running it.
    @MainActor
    private func scriptParameters(_ file: String) async -> MCPToolResult {
        guard let runnable = await Task.detached(operation: { Runnable(file: URL(fileURLWithPath: file)) }).value else {
            return .error("\(file) is not something initd runs.")
        }
        let found = await Task.detached(priority: .userInitiated) { await runnable.inspect() }.value
        func describe(_ argument: ScriptArgument) -> String {
            var line = "  \(argument.name)"
            var notes: [String] = []
            if argument.kind != "str" { notes.append(argument.kind) }
            if argument.required { notes.append("required") }
            if argument.multi { notes.append("several values") }
            if !argument.choices.isEmpty { notes.append("one of " + argument.choices.joined(separator: ", ")) }
            if let value = argument.defaultValue, !value.isEmpty { notes.append("default \(value)") }
            if !notes.isEmpty { line += " (\(notes.joined(separator: "; ")))" }
            if !argument.help.isEmpty { line += ": \(argument.help)" }
            return line
        }
        var lines = [file + (found.summary.isEmpty ? "" : ": \(found.summary)")]
        if !found.arguments.isEmpty { lines.append("Arguments:"); lines += found.arguments.map(describe) }
        for command in found.commands {
            lines.append("Command \(command.name)" + (command.help.isEmpty ? "" : ": \(command.help)"))
            lines += command.arguments.map(describe)
        }
        if found.arguments.isEmpty && found.commands.isEmpty { lines.append("No parameters found.") }
        return MCPToolResult(text: lines.joined(separator: "\n"))
    }
}
