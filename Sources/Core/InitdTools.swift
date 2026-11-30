import Foundation

/// initd's own tools for the agents it starts: what the user has open in the editor (unsaved edits included), the
/// repo's scripts and their runs in the Run tool window, and the repo checks. The app serves them over MCP on
/// localhost with one token per session (`InitdToolServer`); which tools exist, what each may do without asking and
/// how its answer reads are decided here, so they can be tested.
enum InitdTool: String, CaseIterable {
    case openFiles = "open_files"
    case readOpenFile = "read_open_file"
    case openFile = "open_file"
    case scripts
    case run
    case runOutput = "run_output"
    case stopRun = "stop_run"
    case problems

    /// The MCP server's name as Claude Code sees it: tools read `mcp__initd__open_files`.
    static let server = "initd"
    var fullName: String { "mcp__\(Self.server)__\(rawValue)" }

    static func named(_ fullName: String) -> InitdTool? {
        let prefix = "mcp__\(server)__"
        guard fullName.hasPrefix(prefix) else { return nil }
        return InitdTool(rawValue: String(fullName.dropFirst(prefix.count)))
    }

    /// Running and stopping a script go through the permission bar, like Bash. The rest only read or open a tab
    /// behind the one in front, so they are allowed without asking (`--allowedTools`).
    var asks: Bool { self == .run || self == .stopRun }

    /// The tools a session is given. A read-only session cannot run anything.
    static func offered(readOnly: Bool) -> [InitdTool] {
        allCases.filter { !readOnly || !$0.asks }
    }

    /// The tools allowed without asking, as `--allowedTools` names.
    static func allowedWithoutAsking(readOnly: Bool) -> [String] {
        offered(readOnly: readOnly).filter { !$0.asks }.map(\.fullName)
    }

    var summary: String {
        switch self {
        case .openFiles:
            return "The files the user has open in initd's editor: every tab, the one in front, the cursor and the selected "
                + "text, and which tabs have unsaved edits. Use it when the user says \"this file\", \"here\" or \"what I have open\"."
        case .readOpenFile:
            return "A file's text as it is open in initd's editor, unsaved edits included (Read gives what is on disk). "
                + "Lines are numbered; give from_line and to_line for part of a long file."
        case .openFile:
            return "Opens a file in initd's editor, behind the tab the user is reading, marked so they see it is new. "
                + "Set show to true only when the user asked to see it: then it comes to the front, at the line."
        case .scripts:
            return "The repo's runnable scripts (Python, shell, package.json scripts, Makefile targets) and the user's recent "
                + "run configurations. Give file to read one script's parameters and subcommands without running it."
        case .run:
            return "Runs a script in initd's Run tool window, where the user watches it, and returns its output. arguments "
                + "follow the script (for package.json the script's name, for a Makefile the target). Waits up to "
                + "wait_seconds (default 60) for it to end; a server keeps running and run_output reads it later. The user is asked first."
        case .runOutput:
            return "Output of a run started in initd (by the user or by you): its state and its last lines. Without run, the newest run."
        case .stopRun:
            return "Stops a run in initd's Run tool window. The user is asked first."
        case .problems:
            return "initd's repo checks for this repo (the Problems tool window): what fails or warns, where, and the suggested fix."
        }
    }

    var inputSchema: JSONValue {
        func object(_ properties: [String: JSONValue], required: [String] = []) -> JSONValue {
            var schema: [String: JSONValue] = ["type": .string("object"), "properties": .object(properties)]
            if !required.isEmpty { schema["required"] = .array(required.map(JSONValue.string)) }
            return .object(schema)
        }
        func field(_ type: String, _ about: String) -> JSONValue {
            .object(["type": .string(type), "description": .string(about)])
        }
        let path = field("string", "The file: absolute, or relative to the session's folder.")
        switch self {
        case .openFiles, .problems:
            return object([:])
        case .readOpenFile:
            return object(["path": path, "from_line": field("integer", "First line, 1-based."), "to_line": field("integer", "Last line.")],
                          required: ["path"])
        case .openFile:
            return object(["path": path, "line": field("integer", "The line to show."),
                           "show": field("boolean", "Bring it to the front. Only when the user asked to see it.")], required: ["path"])
        case .scripts:
            return object(["file": field("string", "A script whose parameters to read, as listed.")])
        case .run:
            return object(["file": field("string", "The script, as `scripts` lists it."),
                           "arguments": .object(["description": .string("What follows the script, as one string or a list of words."),
                                                 "anyOf": .array([.object(["type": .string("string")]),
                                                                  .object(["type": .string("array"), "items": .object(["type": .string("string")])])])]),
                           "wait_seconds": field("integer", "How long to wait for it to end, 0 to 600.")], required: ["file"])
        case .runOutput:
            return object(["run": field("string", "The run's id, from run or scripts."),
                           "lines": field("integer", "How many of its last lines, at most 400.")])
        case .stopRun:
            return object(["run": field("string", "The run's id.")], required: ["run"])
        }
    }

    /// What the conversation's step line says while it runs: "Looking at your open files".
    func doing(_ input: [String: JSONValue]) -> String {
        let name = (input["path"]?.string ?? input["file"]?.string).map { ($0 as NSString).lastPathComponent }
        switch self {
        case .openFiles: return "Looking at your open files"
        case .readOpenFile: return name.map { "Reading \($0) as open in initd" } ?? "Reading an open file"
        case .openFile: return name.map { "Opening \($0) in the editor" } ?? "Opening a file in the editor"
        case .scripts: return name.map { "Reading \($0)'s parameters" } ?? "Listing the scripts"
        case .run: return name.map { "Running \($0) in the Run window" } ?? "Running a script"
        case .runOutput: return "Reading a run's output"
        case .stopRun: return "Stopping a run"
        case .problems: return "Reading the repo checks"
        }
    }

    /// The words of `run`'s arguments: a list as given, a string split the way a shell would, without expanding anything.
    static func argumentWords(_ value: JSONValue?) -> [String] {
        if let list = value?.array { return list.compactMap(\.string) }
        if let text = value?.string { return ArgumentWords.split(text) }
        return []
    }

    /// `run`'s wait, kept between 0 and 10 minutes.
    static func waitSeconds(_ value: JSONValue?) -> Int {
        min(600, max(0, value?.int ?? 60))
    }

    /// The command line `run` would show the user, for the permission card: "scripts/deploy.sh us --dry-run".
    static func runLine(_ input: [String: JSONValue]) -> String {
        let words = [input["file"]?.string ?? "a script"] + argumentWords(input["arguments"])
        return words.map { $0.contains(" ") ? "\"\($0)\"" : $0 }.joined(separator: " ")
    }
}

// MARK: - The answers

/// What `open_files` reports. Built by the app from the editor's state.
struct OpenFilesSnapshot: Equatable {
    struct Tab: Equatable {
        var path: String
        /// "file", "diff", "review", …: what the tab shows.
        var kind: String
        var preview = false
        var unsaved = false
        var changedOnDisk = false
    }

    var tabs: [Tab]
    var front: String?
    /// 1-based; nil when the editor for this repo is not the one in front, or the tab is not text.
    var cursor: (line: Int, column: Int)?
    var selection: (lines: ClosedRange<Int>, text: String)?
    /// The editor is showing another repo's files; the tabs listed are this repo's, as left.
    var editorElsewhere = false

    /// Paths inside `folder` (the session's own) read from it, as Claude's other tools take them; others stay whole.
    func relative(to folder: String) -> OpenFilesSnapshot {
        func short(_ path: String) -> String {
            path == folder ? "." : path.hasPrefix(folder + "/") ? String(path.dropFirst(folder.count + 1)) : path
        }
        var copy = self
        copy.tabs = tabs.map { var tab = $0; tab.path = short(tab.path); return tab }
        copy.front = front.map(short)
        return copy
    }

    static func == (a: OpenFilesSnapshot, b: OpenFilesSnapshot) -> Bool {
        a.tabs == b.tabs && a.front == b.front && a.cursor?.line == b.cursor?.line && a.cursor?.column == b.cursor?.column
            && a.selection?.lines == b.selection?.lines && a.selection?.text == b.selection?.text && a.editorElsewhere == b.editorElsewhere
    }
}

enum InitdToolText {
    /// The most of a selection `open_files` quotes.
    static let selectionLimit = 4000
    /// The most lines `read_open_file` returns at once.
    static let readLimit = 2000

    static func openFiles(_ snapshot: OpenFilesSnapshot) -> String {
        guard !snapshot.tabs.isEmpty else { return "No files are open in initd's editor for this repo." }
        var lines: [String] = []
        if let front = snapshot.front {
            var line = "In front: \(front)"
            if let cursor = snapshot.cursor { line += ", cursor at line \(cursor.line), column \(cursor.column)" }
            lines.append(line)
        }
        if snapshot.editorElsewhere { lines.append("(The editor is showing another repo now; these are this repo's tabs as the user left them.)") }
        lines.append("Tabs:")
        for tab in snapshot.tabs {
            var notes: [String] = []
            if tab.kind != "file" { notes.append(tab.kind) }
            if tab.preview { notes.append("preview") }
            if tab.unsaved { notes.append("unsaved edits: read_open_file has them") }
            if tab.changedOnDisk { notes.append("changed or opened since the user last looked at it") }
            lines.append("- \(tab.path)" + (notes.isEmpty ? "" : " (\(notes.joined(separator: "; ")))"))
        }
        if let selection = snapshot.selection {
            let range = selection.lines.count == 1 ? "line \(selection.lines.lowerBound)" : "lines \(selection.lines.lowerBound)-\(selection.lines.upperBound)"
            var text = selection.text
            if text.count > selectionLimit { text = String(text.prefix(selectionLimit)) + "\n… (selection cut)" }
            lines.append("Selected, \(range):")
            lines.append("```\n\(text)\n```")
        }
        return lines.joined(separator: "\n")
    }

    /// A file's lines numbered as `cat -n` does, from `from` to `to` (1-based, inclusive), at most `readLimit`.
    static func numbered(_ text: String, path: String, unsaved: Bool, from: Int?, to: Int?) -> String {
        var all = text.components(separatedBy: "\n")
        if all.last == "" { all.removeLast() }
        let first = max(1, from ?? 1)
        guard first <= max(all.count, 1) else { return "\(path) has \(all.count) lines." }
        let last = min(all.count, to ?? all.count, first + readLimit - 1)
        let header = unsaved ? "\(path), with the user's unsaved edits:" : "\(path), as open (same as on disk):"
        var out = [header]
        if first <= last {
            for index in first...last { out.append(String(format: "%6d\t", index) + all[index - 1]) }
        }
        if last < all.count { out.append("… \(all.count - last) more lines; ask with from_line \(last + 1).") }
        return out.joined(separator: "\n")
    }

    /// One run as `run` and `run_output` report it: its id, state and last lines, without terminal colour codes.
    static func run(id: String, label: String, state: String, output: [String], dropped: Int) -> String {
        var lines = ["Run \(id): \(label), \(state.lowercased())."]
        if output.isEmpty {
            lines.append("No output yet.")
        } else {
            lines.append(dropped > 0 ? "Last \(output.count) lines (\(dropped) earlier not shown):" : "Output:")
            lines += output.map(plain)
        }
        return lines.joined(separator: "\n")
    }

    /// A line without its terminal escape sequences (colours, bold): "\u{1B}[1mnpm\u{1B}[0m" → "npm".
    static func plain(_ line: String) -> String {
        guard line.contains("\u{1B}") else { return line }
        return line.replacingOccurrences(of: "\u{1B}\\[[0-9;?]*[ -/]*[@-~]", with: "", options: .regularExpression)
    }
}
