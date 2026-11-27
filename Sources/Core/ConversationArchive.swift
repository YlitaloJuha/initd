import Foundation

/// One conversation put aside by New Conversation (⌘N), as the list of earlier conversations shows it.
struct ArchivedConversation: Codable, Equatable, Identifiable {
    /// The folder name; sorts by when it was archived.
    var id: String
    /// The first message, on one line and cut short.
    var title: String
    /// When the first message was sent (or when it was archived, if it had none).
    var started: Date
    var archived: Date
    /// How many messages the user sent.
    var turns: Int
    /// The Claude Code session it was running in, to resume when it is reopened.
    var sessionID: String?
}

extension ArchivedConversation {
    /// "today · 3 messages", "yesterday · 1 message", "3 Nov · 12 messages", "3 Nov 2025 · 2 messages": when it was
    /// last used (which is what the list is ordered by), then how long it is.
    func detail(now: Date = Date(), calendar: Calendar = .current) -> String {
        let count = turns == 1 ? "1 message" : "\(turns) messages"
        return Self.day(archived, now: now, calendar: calendar) + " · " + count
    }

    static func day(_ date: Date, now: Date, calendar: Calendar) -> String {
        if calendar.isDate(date, inSameDayAs: now) { return "today" }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: yesterday) { return "yesterday" }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_GB")
        formatter.calendar = calendar
        formatter.timeZone = calendar.timeZone
        formatter.dateFormat = calendar.component(.year, from: date) == calendar.component(.year, from: now) ? "d MMM" : "d MMM yyyy"
        return formatter.string(from: date)
    }
}

/// Conversations put aside for one target (a repo, or a read-only branch of it), one folder each:
///
///     <folder>/<id>/meta.json        ArchivedConversation
///     <folder>/<id>/transcript.json  the transcript entries, as `Transcript.encoded()` wrote them
///     <folder>/<id>/prompt           the prompt record it last ran with (for the house-rules note), if any
///
/// The live conversation is not stored here; it moves in when ⌘N archives it and moves out when it is reopened, so
/// one Claude session is never held by two conversations at once.
struct ConversationArchive {
    let folder: URL

    /// At most this many are kept per target; the oldest go first.
    static let limit = 30
    /// Older than this, an archived conversation is deleted. Claude Code itself keeps sessions for 30 days, so by
    /// then it could only be read, not continued.
    static let maxAge: TimeInterval = 90 * 24 * 3600
    /// Longest title, in characters, before it is cut with an ellipsis.
    static let titleLength = 60

    // MARK: Reading

    /// Every archived conversation, the most recently archived first. Folders without a readable meta file are skipped.
    func list() -> [ArchivedConversation] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return names.compactMap { name in
            (try? Data(contentsOf: folder.appendingPathComponent(name).appendingPathComponent("meta.json")))
                .flatMap { try? Self.decoder.decode(ArchivedConversation.self, from: $0) }
        }
        .sorted { ($0.archived, $0.id) > ($1.archived, $1.id) }
    }

    func entries(of id: String) -> [TranscriptEntry]? {
        (try? Data(contentsOf: file(id, "transcript.json"))).flatMap(Transcript.decode)
    }

    func prompt(of id: String) -> Data? {
        try? Data(contentsOf: file(id, "prompt"))
    }

    // MARK: Writing

    /// Puts a conversation aside. Returns nil (and writes nothing) when there is nothing in it to keep.
    @discardableResult
    func archive(_ entries: [TranscriptEntry], sessionID: String?, prompt: Data? = nil, now: Date = Date()) -> ArchivedConversation? {
        guard !entries.isEmpty, let transcript = Transcript.encode(entries) else { return nil }
        let summary = Self.summary(of: entries)
        let item = ArchivedConversation(
            id: Self.makeID(now), title: summary.title, started: summary.started ?? now, archived: now,
            turns: summary.turns, sessionID: sessionID.flatMap { $0.isEmpty ? nil : $0 }
        )
        let directory = folder.appendingPathComponent(item.id)
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try transcript.write(to: file(item.id, "transcript.json"), options: .atomic)
            if let prompt { try prompt.write(to: file(item.id, "prompt"), options: .atomic) }
            // The meta file goes last: a folder without one is not listed, so a half-written archive never shows.
            try Self.encoder.encode(item).write(to: file(item.id, "meta.json"), options: .atomic)
        } catch {
            try? FileManager.default.removeItem(at: directory)
            return nil
        }
        prune(now: now)
        return item
    }

    func remove(_ id: String) {
        guard !id.isEmpty, !id.contains("/") else { return }
        try? FileManager.default.removeItem(at: folder.appendingPathComponent(id))
    }

    /// Deletes what is past the limits. Returns the ids it deleted.
    @discardableResult
    func prune(now: Date = Date()) -> [String] {
        let doomed = Self.toPrune(list(), now: now)
        doomed.forEach(remove)
        return doomed
    }

    // MARK: Rules

    /// Which archived conversations to delete: anything older than `maxAge`, then the oldest beyond `limit`.
    static func toPrune(_ items: [ArchivedConversation], now: Date, limit: Int = limit, maxAge: TimeInterval = maxAge) -> [String] {
        let newestFirst = items.sorted { ($0.archived, $0.id) > ($1.archived, $1.id) }
        return newestFirst.enumerated().compactMap { index, item in
            index >= limit || now.timeIntervalSince(item.archived) > maxAge ? item.id : nil
        }
    }

    /// The title (the first message), when it started and how many messages it has.
    static func summary(of entries: [TranscriptEntry]) -> (title: String, started: Date?, turns: Int) {
        var first: (text: String, date: Date)?
        var turns = 0
        for entry in entries {
            guard case .prompt(let text, let date) = entry else { continue }
            turns += 1
            if first == nil { first = (text, date) }
        }
        return (first.map { title(from: $0.text) } ?? "Conversation without messages", first?.date, turns)
    }

    /// The first non-empty line, with runs of white space made single, cut at `titleLength` with an ellipsis.
    static func title(from text: String) -> String {
        let line = text.split(whereSeparator: \.isNewline)
            .map { $0.split(whereSeparator: \.isWhitespace).joined(separator: " ") }
            .first { !$0.isEmpty } ?? ""
        guard !line.isEmpty else { return "Conversation without messages" }
        guard line.count > titleLength else { return line }
        return String(line.prefix(titleLength - 1)).trimmingCharacters(in: .whitespaces) + "…"
    }

    /// "20261126-143005-1a2b3c": sorts by time; the random tail keeps two archives in one second apart.
    static func makeID(_ date: Date) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(identifier: "UTC")
        formatter.dateFormat = "yyyyMMdd-HHmmss"
        return formatter.string(from: date) + "-" + UUID().uuidString.prefix(6).lowercased()
    }

    // MARK: Files

    private func file(_ id: String, _ name: String) -> URL {
        folder.appendingPathComponent(id).appendingPathComponent(name)
    }

    private static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.sortedKeys, .prettyPrinted]
        return encoder
    }()

    private static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }()
}

/// Where Claude Code keeps a session's log, so the app can tell before resuming whether it still can.
///
/// Claude Code writes each session to `~/.claude/projects/<folder>/<session id>.jsonl`, where `<folder>` is the
/// working directory with every character other than a letter or digit replaced by `-`. It deletes them after
/// 30 days by default (`cleanupPeriodDays`).
enum ClaudeSessionFile {
    static func projectFolderName(for directory: String) -> String {
        String(directory.map { $0.isASCII && ($0.isLetter || $0.isNumber) ? $0 : "-" })
    }

    static func url(sessionID: String, directory: String, home: URL) -> URL {
        home.appendingPathComponent(".claude/projects")
            .appendingPathComponent(projectFolderName(for: directory))
            .appendingPathComponent(sessionID + ".jsonl")
    }

    /// False when the session id is not a plain id or its log is gone.
    static func exists(sessionID: String, directory: String, home: URL) -> Bool {
        let plain = !sessionID.isEmpty && sessionID.allSatisfy { $0.isLetter || $0.isNumber || $0 == "-" }
        return plain && FileManager.default.fileExists(atPath: url(sessionID: sessionID, directory: directory, home: home).path)
    }
}
