import CryptoKit
import Foundation

/// Who decided a tool request, and by which route. The `code` is what the log stores; `phrase` is what the reader
/// shows. Routes the app cannot see (the CLI applying a rule the user granted earlier) never reach the app, so they
/// are not here; the CLI's own refusals arrive afterwards as `cliRule`.
enum AuditDecider: Equatable {
    /// The user, on the card in the window.
    case user
    /// The user allowed this one and asked the CLI to allow similar requests from now on.
    case allowSimilar(rules: [String])
    /// The user, from a notification's button.
    case notification
    /// `GitPolicy` ran it without asking; `rule` names what it recognised.
    case gitPolicy(rule: String)
    /// Refused because the conversation is read-only.
    case readOnly
    /// Refused because it would move a session's own worktree off its branch.
    case ownBranch
    /// Refused by the home repo's rules for this repo (`RepoPolicy`); `rule` is the one it broke.
    case repoRule(rule: String)
    /// Refused because the question's input could not be read, so nobody saw it.
    case unreadableQuestion
    /// Refused because the user stopped the turn while it was waiting.
    case stopped
    /// The CLI refused it by one of its own rules (the app is told afterwards).
    case cliRule(reason: String)

    var code: String {
        switch self {
        case .user: return "user"
        case .allowSimilar(let rules): return "alwaysAllow:" + rules.joined(separator: ", ")
        case .notification: return "notification"
        case .gitPolicy(let rule): return "gitPolicy:" + rule
        case .readOnly: return "readOnlyAutoDeny"
        case .ownBranch: return "ownBranchAutoDeny"
        case .repoRule(let rule): return "repoRule:" + rule
        case .unreadableQuestion: return "unreadableQuestion"
        case .stopped: return "stopDeniedPending"
        case .cliRule(let reason): return "cliRule:" + reason
        }
    }

    /// Plain words for a stored code, including codes from older or newer builds.
    static func phrase(_ code: String) -> String {
        let (head, rest) = code.split(separator: ":", maxSplits: 1).map(String.init).splitFirst
        switch head {
        case "user": return "You, on the card"
        case "alwaysAllow": return "You, allowing similar requests" + (rest.isEmpty ? "" : " (\(rest))")
        case "notification": return "You, from a notification"
        case "gitPolicy": return "Git rules, without asking" + (rest.isEmpty ? "" : " (\(rest))")
        case "readOnlyAutoDeny": return "Read-only rule"
        case "ownBranchAutoDeny": return "Own-branch rule"
        case "repoRule": return "The repo's rules" + (rest.isEmpty ? "" : " (\(rest))")
        case "unreadableQuestion": return "Unreadable question"
        case "stopDeniedPending": return "You stopped the turn"
        case "cliRule": return "Claude Code's own rule" + (rest.isEmpty ? "" : " (\(rest))")
        default: return code
        }
    }
}

private extension Array where Element == String {
    var splitFirst: (String, String) { (first ?? "", count > 1 ? self[1] : "") }
}

/// One line of a conversation's audit log. Encoded with sorted keys so a record always gives the same line.
struct AuditRecord: Codable, Equatable {
    var seq: Int
    var ts: Date
    var kind: String
    var sessionID: String?
    /// The CLI's request id; nil for a refusal the CLI made itself, which has only a tool use id.
    var requestID: String?
    var toolUseID: String?
    var tool: String
    var inputSHA256: String
    var inputPreview: String
    /// "allow" or "deny".
    var decision: String
    var decider: String
    /// The user's reason for a deny, or what was answered.
    var note: String?

    static let previewLimit = 200
    static let noteLimit = 500

    /// A permission decision, ready for the writer to give it a `seq`.
    static func permission(tool: String, input: [String: JSONValue], requestID: String?, toolUseID: String?, allowed: Bool,
                           decider: AuditDecider, note: String? = nil, sessionID: String?, at date: Date = Date()) -> AuditRecord {
        let note = note.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.flatMap { $0.isEmpty ? nil : String($0.prefix(noteLimit)) }
        return AuditRecord(seq: 0, ts: date, kind: "permission", sessionID: sessionID, requestID: requestID, toolUseID: toolUseID,
                           tool: tool, inputSHA256: sha256(canonical(input)), inputPreview: preview(tool: tool, input: input),
                           decision: allowed ? "allow" : "deny", decider: decider.code, note: note)
    }

    /// The input as JSON with sorted keys, so the same input always hashes the same.
    static func canonical(_ input: [String: JSONValue]) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: input.any, options: [.sortedKeys, .withoutEscapingSlashes]) else { return "{}" }
        return String(decoding: data, as: UTF8.self)
    }

    static func sha256(_ text: String) -> String {
        SHA256.hash(data: Data(text.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    /// What the request was about, on one line and short: the command, the file, or the input itself.
    static func preview(tool: String, input: [String: JSONValue]) -> String {
        let main = ["command", "file_path", "notebook_path", "path", "url", "pattern"].lazy.compactMap { input[$0]?.string }.first
        let text = (main ?? canonical(input)).components(separatedBy: .newlines).map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }.joined(separator: " ⏎ ")
        return text.count > previewLimit ? String(text.prefix(previewLimit - 1)) + "…" : text
    }

    /// The git and gh commands in a command `GitPolicy` allowed, for the decider: "routine: git status, git log".
    static func gitRule(_ command: String) -> String {
        guard let regex = try? NSRegularExpression(pattern: #"(?:^|[\s;&|(])(git|gh)\s+([a-z][\w-]*)(?:\s+([a-z][\w-]*))?"#) else { return "routine" }
        var seen: [String] = []
        let range = NSRange(command.startIndex..., in: command)
        for match in regex.matches(in: command, range: range) {
            let parts = (1...3).compactMap { Range(match.range(at: $0), in: command).map { String(command[$0]) } }
            // gh names its noun and verb ("gh pr view"); git needs only the subcommand.
            let words = parts.first == "gh" ? parts : Array(parts.prefix(2))
            let name = words.joined(separator: " ")
            if !seen.contains(name) { seen.append(name) }
        }
        return seen.isEmpty ? "routine" : "routine: " + seen.joined(separator: ", ")
    }

    // MARK: Lines

    private static let formatter: ISO8601DateFormatter = {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter
    }()

    private static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        encoder.dateEncodingStrategy = .custom { date, encoder in
            var container = encoder.singleValueContainer()
            try container.encode(formatter.string(from: date))
        }
        return encoder
    }()

    private static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .custom { decoder in
            let text = try decoder.singleValueContainer().decode(String.self)
            guard let date = formatter.date(from: text) else {
                throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "Not an ISO-8601 date: \(text)"))
            }
            return date
        }
        return decoder
    }()

    /// The record as one line of JSON, without the newline.
    var line: String {
        guard let data = try? Self.encoder.encode(self) else { return "{}" }
        return String(decoding: data, as: UTF8.self)
    }

    /// Every record in a log; lines that do not read (a torn last line, a newer format) are skipped.
    static func decode(_ data: Data) -> [AuditRecord] {
        data.split(separator: UInt8(ascii: "\n")).compactMap { try? decoder.decode(AuditRecord.self, from: Data($0)) }
    }
}

/// Appends audit records to one JSONL file per conversation. Writing happens on a serial queue, so `seq` increases
/// by one per record within a file even when decisions arrive from several places at once.
final class AuditLogWriter {
    let folder: URL
    /// A file that grows past this is cut to its newest three quarters (by whole lines). `seq` keeps counting.
    let maxBytes: Int
    /// Files untouched for longer than this are removed by `prune`.
    static let keepDays = 180

    private let queue = DispatchQueue(label: "initd.audit-log")
    private var lastSeq: [String: Int] = [:]

    init(folder: URL, maxBytes: Int = 2_000_000) {
        self.folder = folder
        self.maxBytes = maxBytes
    }

    func url(stem: String) -> URL { folder.appendingPathComponent(stem + ".jsonl") }

    /// Adds a record to the conversation's log, numbering it after the file's last record.
    func append(_ record: AuditRecord, stem: String) {
        queue.async { self.write(record, stem: stem) }
    }

    /// Waits for every append so far. For tests and for reading the log straight after a decision.
    func flush() { queue.sync {} }

    /// The records in a conversation's log, after the appends so far.
    func records(stem: String) -> [AuditRecord] {
        queue.sync { (try? Data(contentsOf: url(stem: stem))).map(AuditRecord.decode) ?? [] }
    }

    private func write(_ record: AuditRecord, stem: String) {
        let url = url(stem: stem)
        let manager = FileManager.default
        try? manager.createDirectory(at: folder, withIntermediateDirectories: true)
        let seq = (lastSeq[stem] ?? Self.lastSeq(in: url)) + 1
        lastSeq[stem] = seq
        var numbered = record
        numbered.seq = seq
        let line = Data((numbered.line + "\n").utf8)
        if let handle = try? FileHandle(forWritingTo: url) {
            defer { try? handle.close() }
            _ = try? handle.seekToEnd()
            try? handle.write(contentsOf: line)
        } else {
            try? line.write(to: url, options: .atomic)
        }
        trimIfNeeded(url)
    }

    /// The `seq` of the last readable line, or 0.
    private static func lastSeq(in url: URL) -> Int {
        guard let data = try? Data(contentsOf: url) else { return 0 }
        return AuditRecord.decode(data).last?.seq ?? 0
    }

    private func trimIfNeeded(_ url: URL) {
        guard let size = (try? FileManager.default.attributesOfItem(atPath: url.path))?[.size] as? Int, size > maxBytes,
              let data = try? Data(contentsOf: url) else { return }
        try? Self.trimmed(data, to: maxBytes * 3 / 4).write(to: url, options: .atomic)
    }

    /// The newest whole lines that fit in `limit` bytes.
    static func trimmed(_ data: Data, to limit: Int) -> Data {
        var kept: [Data] = []
        var total = 0
        for line in data.split(separator: UInt8(ascii: "\n")).reversed() {
            guard total + line.count + 1 <= limit else { break }
            kept.append(Data(line))
            total += line.count + 1
        }
        return kept.reversed().reduce(into: Data()) { $0.append($1); $0.append(UInt8(ascii: "\n")) }
    }

    /// Removes logs untouched for more than `keepDays`. Run once at start-up.
    func prune(now: Date = Date()) {
        queue.async {
            let manager = FileManager.default
            let files = (try? manager.contentsOfDirectory(at: self.folder, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
            let cutoff = now.addingTimeInterval(-Double(Self.keepDays) * 86_400)
            for file in files where ["jsonl", "md"].contains(file.pathExtension) {
                let modified = (try? file.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate ?? now
                if modified < cutoff { try? manager.removeItem(at: file) }
            }
        }
    }
}

/// The log as a page for the reader: newest first, one row per decision.
enum AuditPage {
    /// `root` is the repo's folder: paths inside it are shown relative to it.
    static func markdown(title: String, records: [AuditRecord], root: String? = nil, timeZone: TimeZone = .current) -> String {
        var lines = ["# Decisions in \(title)", ""]
        guard !records.isEmpty else {
            lines.append("Nothing has been allowed or declined in this conversation yet.")
            return lines.joined(separator: "\n") + "\n"
        }
        let allowed = records.filter { $0.decision == "allow" }.count
        lines.append("\(allowed) allowed, \(records.count - allowed) declined. Newest first. The full record is in the `.jsonl` file beside this page.")
        func formatter(_ format: String) -> DateFormatter {
            let formatter = DateFormatter()
            formatter.locale = Locale(identifier: "en_GB")
            formatter.timeZone = timeZone
            formatter.dateFormat = format
            return formatter
        }
        let day = formatter("EEEE d MMMM yyyy"), time = formatter("HH:mm:ss")
        let prefix = root.map { $0.hasSuffix("/") ? $0 : $0 + "/" }
        var shownDay = ""
        for record in records.reversed() {
            // One table per day keeps the time column narrow.
            if day.string(from: record.ts) != shownDay {
                shownDay = day.string(from: record.ts)
                lines += ["", "## \(shownDay)", "", "| Time | Tool | Request | Decision | By |", "| --- | --- | --- | --- | --- |"]
            }
            let decision = record.decision == "allow" ? "Allowed" : "Declined"
            var preview = record.inputPreview
            if let prefix, preview.hasPrefix(prefix) { preview.removeFirst(prefix.count) }
            let request = preview.isEmpty || preview == "{}" ? "—" : "`" + preview.replacingOccurrences(of: "`", with: "'") + "`"
            let by = AuditDecider.phrase(record.decider) + (record.note.map { " · " + $0 } ?? "")
            lines.append("| \(time.string(from: record.ts)) | \(cell(record.tool)) | \(cell(request)) | \(decision) | \(cell(by)) |")
        }
        return lines.joined(separator: "\n") + "\n"
    }

    private static func cell(_ text: String) -> String {
        text.replacingOccurrences(of: "|", with: "\\|").replacingOccurrences(of: "\n", with: " ")
    }
}

/// The short, stable file name a conversation's files share: the repo's name and a hash of the conversation's id
/// (repo path and branch).
enum ConversationStem {
    static func name(repoName: String, id: String) -> String {
        var hash: UInt64 = 5381
        for byte in id.utf8 { hash = hash &* 33 &+ UInt64(byte) }
        return "\(repoName)-\(String(hash, radix: 16))"
    }
}
