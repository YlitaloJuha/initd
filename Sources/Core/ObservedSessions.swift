import Foundation

/// Claude Code sessions that another app has open in a repo: the Claude desktop app's Code tab, or `claude` in a
/// terminal. initd only watches them. It never resumes, forks or writes to one, because two apps writing to one
/// session would conflict; a click shows its transcript, read-only.
///
/// What is known comes from two places: the running `claude` processes (their working folder and, when they were
/// resumed, the session id on their command line) and the transcripts Claude Code writes to
/// `~/.claude/projects/<folder>/<session id>.jsonl` (`ClaudeSessionFile`).
struct ObservedSession: Identifiable, Equatable {
    /// Where it runs, as far as initd can tell.
    enum Origin: String, CaseIterable {
        case app, terminal, elsewhere

        /// The group's name in the Agent Sessions tool window.
        var title: String {
            switch self {
            case .app: return "In Claude app"
            case .terminal: return "In a terminal"
            case .elsewhere: return "Elsewhere"
            }
        }

        var symbol: String {
            switch self {
            case .app: return "eye"
            case .terminal: return "terminal"
            case .elsewhere: return "eye"
            }
        }

        /// From the transcript's `entrypoint` ("claude-desktop", "cli", "sdk-cli", …), else from the process's
        /// executable: the desktop app runs its own copy of the CLI from its support folder.
        static func of(entrypoint: String?, executable: String?) -> Origin {
            switch entrypoint {
            case "claude-desktop"?: return .app
            case "cli"?: return .terminal
            case let other? where !other.isEmpty: return .elsewhere
            default: break
            }
            guard let executable else { return .elsewhere }
            if executable.contains("/Application Support/Claude/") || executable.hasPrefix("/Applications/Claude.app/") { return .app }
            return .terminal
        }
    }

    /// Claude Code's session id (the transcript's name).
    let id: String
    /// The repo it belongs to (`Repo.id`).
    var repo: String
    /// The folder it runs in: the repo's own, a worktree of it or a folder inside either.
    let folder: String
    /// Its transcript.
    let transcript: String
    let origin: Origin
    let title: String
    /// The branch the transcript last named.
    let branch: String?
    /// The worktree's name when it runs in `.claude/worktrees/<name>`.
    let worktree: String?
    let lastActivity: Date
    let started: Date?
    /// Claude is answering now: the transcript grew moments ago.
    let working: Bool
    /// A process was found running it. False when only a recent change to the transcript says it is open.
    let running: Bool
    /// Prompts sent, of the part of the transcript read.
    let prompts: Int
}

// MARK: Transcript summary

/// What one transcript says about its session, read from its first and last few hundred kilobytes: transcripts
/// grow to tens of megabytes, and only the start (the first message) and the end (the latest title and branch,
/// the last activity) are needed for a row.
struct TranscriptSummary: Equatable {
    var sessionID: String?
    /// A title someone gave it (`custom-title`, `agent-name`), the latest one; else a `summary` line.
    var title: String?
    var firstPrompt: String?
    var cwd: String?
    var branch: String?
    var entrypoint: String?
    var started: Date?
    var lastActivity: Date?
    var prompts = 0
    /// The last message was Claude's reply with nothing still to run: the turn has ended.
    var turnEnded = false

    /// The row's title: its given title, else its first message on one line, else a placeholder.
    var displayTitle: String {
        if let title, !title.isEmpty { return ConversationArchive.title(from: title) }
        if let firstPrompt { return ConversationArchive.title(from: firstPrompt) }
        return "Session without messages"
    }

    /// Reads the head (the file's start) and the tail (its end; nil when the head already holds all of it).
    static func read(head: Data, tail: Data?) -> TranscriptSummary {
        var summary = TranscriptSummary()
        for line in TranscriptLines.lines(head, dropFirst: false) { summary.take(line) }
        if let tail {
            var end = TranscriptSummary()
            for line in TranscriptLines.lines(tail, dropFirst: true) { end.take(line) }
            summary.merge(end)
        }
        return summary
    }

    /// Takes what one line says. Later lines win for the title, branch and last activity; the first prompt stays.
    mutating func take(_ object: [String: JSONValue]) {
        if sessionID == nil { sessionID = object["sessionId"]?.string }
        switch object["type"]?.string {
        case "custom-title":
            if let value = object["customTitle"]?.string, !value.isEmpty { title = value }
        case "agent-name":
            if let value = object["agentName"]?.string, !value.isEmpty, title == nil { title = value }
        case "summary":
            if let value = object["summary"]?.string, !value.isEmpty, title == nil { title = value }
        case "user", "assistant":
            guard object["isSidechain"]?.bool != true else { return }
            if let value = object["cwd"]?.string { cwd = value }
            if let value = object["gitBranch"]?.string, !value.isEmpty, value != "HEAD" { branch = value }
            if let value = object["entrypoint"]?.string, entrypoint == nil { entrypoint = value }
            if let date = TranscriptLines.date(object["timestamp"]) {
                if started == nil { started = date }
                lastActivity = date
            }
            if object["type"]?.string == "user" {
                if let prompt = TranscriptLines.prompt(object) {
                    prompts += 1
                    if firstPrompt == nil { firstPrompt = prompt }
                }
                turnEnded = false
            } else {
                let blocks = object["message"]?["content"]?.array ?? []
                let calls = blocks.contains { $0["type"]?.string == "tool_use" }
                let stop = object["message"]?["stop_reason"]?.string
                turnEnded = !calls && (stop == nil || stop == "end_turn")
            }
        default:
            break
        }
    }

    /// The end of the file read after its start: what the end says about the latest state wins.
    mutating func merge(_ end: TranscriptSummary) {
        if let value = end.title { title = value }
        if let value = end.cwd { cwd = value }
        if let value = end.branch { branch = value }
        if entrypoint == nil { entrypoint = end.entrypoint }
        if sessionID == nil { sessionID = end.sessionID }
        if started == nil { started = end.started }
        if let value = end.lastActivity { lastActivity = value }
        if firstPrompt == nil { firstPrompt = end.firstPrompt }
        prompts += end.prompts
        turnEnded = end.lastActivity != nil ? end.turnEnded : turnEnded
    }
}

/// Lines of a transcript, parsed. Lines that cannot matter (request logs, which can be megabytes each) are skipped
/// before parsing.
enum TranscriptLines {
    /// Types read in full; everything else is skipped unparsed when its type comes first on the line.
    static let wanted: Set<String> = ["user", "assistant", "custom-title", "agent-name", "summary"]

    /// The JSON objects in `data`, one a line. `dropFirst` skips the first line, which a read from the middle of the
    /// file starts partway through. A last line without its newline is still being written, so it is left out.
    static func lines(_ data: Data, dropFirst: Bool) -> [[String: JSONValue]] {
        var out: [[String: JSONValue]] = []
        var start = data.startIndex
        var first = true
        while start < data.endIndex {
            guard let end = data[start...].firstIndex(of: 0x0A) else { break }
            defer { start = data.index(after: end) }
            if first && dropFirst {
                first = false
                continue
            }
            first = false
            if let object = parse(data[start..<end]) { out.append(object) }
        }
        return out
    }

    static func parse(_ line: Data) -> [String: JSONValue]? {
        guard !line.isEmpty else { return nil }
        // `{"type":"api-request-blob",…`: the type comes first on metadata lines, so they are skipped cheaply.
        let prefix = Data("{\"type\":\"".utf8)
        if line.starts(with: prefix) {
            let rest = line.dropFirst(prefix.count).prefix(40)
            if let quote = rest.firstIndex(of: 0x22), let type = String(data: rest[rest.startIndex..<quote], encoding: .utf8),
               !wanted.contains(type) { return nil }
        }
        guard let any = try? JSONSerialization.jsonObject(with: line), let object = JSONValue(any).object else { return nil }
        return object
    }

    static func date(_ value: JSONValue?) -> Date? {
        guard let text = value?.string else { return nil }
        return fractional.date(from: text) ?? plain.date(from: text)
    }

    /// What the person typed, for a `user` line that is a prompt: not a tool's result, not a note the CLI added
    /// (`isMeta`), not a slash command's echo (`<command-name>…`). Nil for anything else.
    static func prompt(_ object: [String: JSONValue]) -> String? {
        guard object["type"]?.string == "user", object["isMeta"]?.bool != true, object["isSidechain"]?.bool != true else { return nil }
        let content = object["message"]?["content"]
        var text: String?
        if let string = content?.string {
            text = string
        } else if let blocks = content?.array {
            guard !blocks.contains(where: { $0["type"]?.string == "tool_result" }) else { return nil }
            let parts = blocks.compactMap { $0["type"]?.string == "text" ? $0["text"]?.string : nil }
            text = parts.isEmpty ? nil : parts.joined(separator: "\n")
        }
        guard let text else { return nil }
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !trimmed.hasPrefix("<"), !trimmed.hasPrefix("Caveat:") else { return nil }
        return trimmed
    }

    private static let fractional: ISO8601DateFormatter = {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter
    }()

    private static let plain = ISO8601DateFormatter()
}

// MARK: Transcript as conversation

/// A transcript as the conversation's entries, so the renderer that draws initd's own conversations draws it too:
/// prompts, Claude's replies and its steps (tool calls, each finished by its result). Thinking, subagents' lines and
/// the CLI's metadata are left out. Lines arrive in pieces as the file grows; `feed` takes each piece.
struct ObservedTranscript {
    private(set) var entries: [TranscriptEntry] = []
    /// Bytes of an unfinished last line, kept until the rest arrives.
    private var pending = Data()
    /// The steps waiting for their result, by tool-use id: the entry holding each.
    private var openSteps: [String: Int] = [:]

    init() {}

    /// Takes the next bytes of the file. `fromMiddle` drops the first (partial) line: a read that starts partway in.
    mutating func feed(_ data: Data, fromMiddle: Bool = false) {
        var bytes = pending + data
        pending = Data()
        if fromMiddle, let newline = bytes.firstIndex(of: 0x0A) { bytes = bytes[bytes.index(after: newline)...] }
        var start = bytes.startIndex
        while start < bytes.endIndex {
            guard let end = bytes[start...].firstIndex(of: 0x0A) else {
                pending = Data(bytes[start...])
                break
            }
            if let object = TranscriptLines.parse(bytes[start..<end]) { take(object) }
            start = bytes.index(after: end)
        }
    }

    private mutating func take(_ object: [String: JSONValue]) {
        guard object["isSidechain"]?.bool != true else { return }
        let date = TranscriptLines.date(object["timestamp"]) ?? Date(timeIntervalSince1970: 0)
        switch object["type"]?.string {
        case "user":
            if let prompt = TranscriptLines.prompt(object) {
                closeSteps(at: date)
                entries.append(.prompt(text: prompt, date: date))
                return
            }
            for block in object["message"]?["content"]?.array ?? [] where block["type"]?.string == "tool_result" {
                guard let id = block["tool_use_id"]?.string else { continue }
                finish(id, failed: block["is_error"]?.bool == true, output: Self.text(of: block["content"]), at: date)
            }
        case "assistant":
            for block in object["message"]?["content"]?.array ?? [] {
                switch block["type"]?.string {
                case "text":
                    guard let text = block["text"]?.string?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { continue }
                    if case .reply(let markdown)? = entries.last {
                        entries[entries.count - 1] = .reply(markdown: markdown + "\n\n" + text)
                    } else {
                        entries.append(.reply(markdown: text))
                    }
                case "tool_use":
                    guard let id = block["id"]?.string, let name = block["name"]?.string else { continue }
                    let input = block["input"]?.object ?? [:]
                    let step = TranscriptStep(id: id, tool: name, detail: StepDetail.short(input), input: StepDetail.input(name, input))
                    if case .steps(var group)? = entries.last {
                        group.steps.append(step)
                        group.state = .running
                        group.ended = nil
                        entries[entries.count - 1] = .steps(group)
                    } else {
                        entries.append(.steps(StepGroup(steps: [step], state: .running, started: date)))
                    }
                    openSteps[id] = entries.count - 1
                default:
                    break
                }
            }
        default:
            break
        }
    }

    private mutating func finish(_ id: String, failed: Bool, output: String?, at date: Date) {
        guard let index = openSteps.removeValue(forKey: id), case .steps(var group) = entries[index],
              let at = group.steps.firstIndex(where: { $0.id == id }) else { return }
        group.steps[at].finished = true
        group.steps[at].failed = failed
        group.steps[at].output = output.map { String($0.prefix(4000)) }
        if group.steps.allSatisfy(\.finished) {
            group.state = group.steps.contains(where: \.failed) ? .failed : .succeeded
            group.ended = date
        }
        entries[index] = .steps(group)
    }

    /// A new prompt: steps of earlier turns that never got a result (the turn was stopped) count as ended.
    private mutating func closeSteps(at date: Date) {
        for index in Set(openSteps.values) {
            guard case .steps(var group) = entries[index] else { continue }
            for at in group.steps.indices where !group.steps[at].finished { group.steps[at].finished = true }
            group.state = group.steps.contains(where: \.failed) ? .failed : .succeeded
            group.ended = group.ended ?? date
            entries[index] = .steps(group)
        }
        openSteps = [:]
    }

    private static func text(of content: JSONValue?) -> String? {
        if let string = content?.string { return string }
        let parts = content?.array?.compactMap { $0["type"]?.string == "text" ? $0["text"]?.string : nil } ?? []
        return parts.isEmpty ? nil : parts.joined(separator: "\n")
    }
}

// MARK: Finding them

/// A running `claude` process, as the system reports it.
struct ClaudeProcess: Equatable {
    let pid: Int32
    let parent: Int32
    /// Its working folder.
    let cwd: String
    let executable: String
    let arguments: [String]
    /// When it started; a process without a session id only owns a transcript written since.
    var started: Date? = nil

    /// The session it continues, from `--resume <id>`, `--resume=<id>`, `-r <id>` or `--session-id <id>`.
    var sessionID: String? {
        for (index, argument) in arguments.enumerated() {
            for flag in ["--resume", "--session-id"] where argument.hasPrefix(flag + "=") {
                return String(argument.dropFirst(flag.count + 1))
            }
            if ["--resume", "-r", "--session-id"].contains(argument), index + 1 < arguments.count, !arguments[index + 1].hasPrefix("-") {
                return arguments[index + 1]
            }
        }
        return nil
    }
}

/// A transcript file on disk: where, how big and when it last changed.
struct TranscriptFile: Equatable {
    let path: String
    let size: Int
    let modified: Date
    var id: String { ((path as NSString).lastPathComponent as NSString).deletingPathExtension }
}

enum ObservedSessions {
    /// A transcript that changed this recently counts as open even with no process found for it.
    static let recentWindow: TimeInterval = 3 * 60
    /// A transcript that changed this recently is a session at work.
    static let workingWindow: TimeInterval = 20
    /// How often the tool window looks again. Process lists and file dates are cheap; transcripts are read only
    /// when they changed.
    static let refreshInterval: TimeInterval = 5

    /// The folders a repo's sessions are under, by name in `~/.claude/projects`: the repo's own and those of its
    /// worktrees in `.claude/worktrees/`. Another repo whose path merely starts the same way is not one of them.
    static func projectFolders(for repo: String, among names: [String]) -> [String] {
        let own = ClaudeSessionFile.projectFolderName(for: repo)
        let worktrees = ClaudeSessionFile.projectFolderName(for: repo + "/.claude/worktrees/")
        return names.filter { $0 == own || $0.hasPrefix(worktrees) }
    }

    /// True when `folder` is the repo, a worktree of it, or a folder inside either.
    static func belongs(_ folder: String, to repo: String) -> Bool {
        let repo = repo.hasSuffix("/") ? String(repo.dropLast()) : repo
        return folder == repo || folder.hasPrefix(repo + "/")
    }

    /// "cart-fix" for `<repo>/.claude/worktrees/cart-fix/…`; nil for the repo's own folder.
    static func worktree(of folder: String, in repo: String) -> String? {
        let marker = repo + "/.claude/worktrees/"
        guard folder.hasPrefix(marker) else { return nil }
        return folder.dropFirst(marker.count).split(separator: "/").first.map(String.init)
    }

    /// Which transcripts are open, and the process running each. A process resumed with an id claims that
    /// transcript; one without claims the newest unclaimed transcript of its folder (it started a new session).
    /// Transcripts that changed within `recentWindow` are open too, without a process. `ignored` are session ids
    /// initd runs itself.
    static func open(processes: [ClaudeProcess], transcripts: [String: [TranscriptFile]], ignored: Set<String>,
                     now: Date = Date()) -> [(file: TranscriptFile, process: ClaudeProcess?)] {
        var claimed: [String: (TranscriptFile, ClaudeProcess?)] = [:]
        let byFolder = transcripts
        // Resumed ones first, so a process without an id never takes a transcript that has its own process.
        let ordered = processes.sorted { ($0.sessionID != nil ? 0 : 1, $0.pid) < ($1.sessionID != nil ? 0 : 1, $1.pid) }
        for process in ordered {
            let folder = ClaudeSessionFile.projectFolderName(for: process.cwd)
            let files = (byFolder[folder] ?? []).sorted { $0.modified > $1.modified }
            let file: TranscriptFile?
            if let id = process.sessionID {
                file = files.first { $0.id == id }
            } else {
                let since = process.started.map { $0.addingTimeInterval(-5) } ?? .distantPast
                file = files.first { claimed[$0.id] == nil && !ignored.contains($0.id) && $0.modified >= since }
            }
            guard let file, !ignored.contains(file.id), claimed[file.id] == nil else { continue }
            claimed[file.id] = (file, process)
        }
        for file in byFolder.values.joined() where claimed[file.id] == nil && !ignored.contains(file.id) {
            if now.timeIntervalSince(file.modified) < recentWindow { claimed[file.id] = (file, nil) }
        }
        return claimed.values.map { (file: $0.0, process: $0.1) }.sorted { $0.file.modified > $1.file.modified }
    }

    /// One row from what was found.
    static func session(file: TranscriptFile, process: ClaudeProcess?, summary: TranscriptSummary, repo: String,
                        now: Date = Date()) -> ObservedSession {
        let folder = process?.cwd ?? summary.cwd ?? repo
        let last = max(summary.lastActivity ?? file.modified, file.modified)
        let fresh = now.timeIntervalSince(file.modified) < workingWindow
        return ObservedSession(
            id: summary.sessionID ?? file.id, repo: repo, folder: folder, transcript: file.path,
            origin: .of(entrypoint: summary.entrypoint, executable: process?.executable),
            title: summary.displayTitle, branch: summary.branch, worktree: worktree(of: folder, in: repo),
            lastActivity: last, started: summary.started, working: fresh && !summary.turnEnded, running: process != nil,
            prompts: summary.prompts
        )
    }

    /// The groups under a project, in a steady order: the Claude app, then terminals, then the rest; newest first
    /// within each.
    static func groups(_ sessions: [ObservedSession]) -> [(origin: ObservedSession.Origin, sessions: [ObservedSession])] {
        ObservedSession.Origin.allCases.compactMap { origin in
            let these = sessions.filter { $0.origin == origin }.sorted { ($0.lastActivity, $0.id) > ($1.lastActivity, $1.id) }
            return these.isEmpty ? nil : (origin, these)
        }
    }

    /// "main", "worktree cart-fix (fix/cart)": where it works, for the row and its popover.
    static func place(_ session: ObservedSession) -> String? {
        if let worktree = session.worktree {
            return session.branch.map { $0 == worktree || $0.hasSuffix("/" + worktree) ? $0 : "\($0) in worktree \(worktree)" }
                ?? "worktree \(worktree)"
        }
        return session.branch
    }

    /// The row's name for VoiceOver and `scripts/press.swift`: "Observed session: Fix the cart, Working, main, 2m ago".
    static func label(_ session: ObservedSession, now: Date = Date()) -> String {
        var parts = ["Observed session: " + session.title]
        if session.working { parts.append("Working") }
        if let place = place(session) { parts.append(place) }
        parts.append(SessionTree.age(session.lastActivity, now: now))
        return parts.joined(separator: ", ")
    }
}

extension TipText {
    /// An observed session's popover: where it runs and works, what it is doing, and that initd only watches it.
    static func observedSession(_ session: ObservedSession, now: Date = Date()) -> TipDetail {
        var lines: [String] = []
        switch session.origin {
        case .app: lines.append("Open in the Claude app")
        case .terminal: lines.append("Open in a terminal")
        case .elsewhere: lines.append("Open in another app")
        }
        if session.working { lines.append("Claude is working") }
        if let worktree = session.worktree {
            lines.append("In worktree \(worktree)" + (session.branch.map { ", on \($0)" } ?? ""))
        } else if let branch = session.branch {
            lines.append("On \(branch)")
        }
        if session.prompts > 0 { lines.append(count(session.prompts, "message") + " sent") }
        let last = SessionTree.age(session.lastActivity, now: now)
        let started = session.started.map { SessionTree.age($0, now: now) }
        lines.append((last == "now" ? "Active now" : "Last active \(last)") + (started.map { $0 == last ? "" : ", started \($0)" } ?? ""))
        if !session.running { lines.append("No process found; its transcript changed recently") }
        return TipDetail(session.title, lines: lines, note: "Watched only: initd never writes to it. Click to read its transcript")
    }

    /// The group of observed sessions under a project.
    static func observedGroup(_ origin: ObservedSession.Origin, count: Int) -> TipDetail {
        let where_: String
        switch origin {
        case .app: where_ = "Open in the Claude app's Code tab"
        case .terminal: where_ = "Open in claude in a terminal"
        case .elsewhere: where_ = "Open in another app"
        }
        return TipDetail("\(Self.count(count, "session")) \(origin.title.prefix(1).lowercased() + origin.title.dropFirst())",
                         lines: [where_, "initd only watches them, so the two apps never write to one session"],
                         note: "Click to fold or unfold")
    }
}
