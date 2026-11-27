import Foundation

/// Brings conversations saved before sessions existed into the session store, once.
///
/// Before, each repo had one live conversation, stored as flat files named by `ConversationStem` of
/// "<repo path>@" (`conversations/<stem>.transcript.json`, `.session`, `.prompt`, `.meta`, or an older `.rtf`), and
/// the ones ⌘N put aside lived in `conversations/archive/<stem>/<id>/`. Each becomes a session: the live one in use,
/// the put-aside ones archived. Read-only branch conversations can't be traced back to their branch from the hashed
/// name, so they stay where they are.
///
/// Files are copied, never moved or deleted: an installed copy of the app that predates sessions still finds its own.
enum SessionMigration {
    struct Repo: Equatable {
        let name: String
        let path: String
    }

    static let marker = ".migrated-v1"
    /// The name of a conversation with no message of its own (rich text from an early build).
    static let untitled = "Earlier conversation"

    /// The repos whose old files have been brought over already, one path per line in the marker file. Per repo,
    /// so a repo first seen later (another repos folder) is still brought over then.
    static func migrated(_ store: SessionStore) -> Set<String> {
        let text = (try? String(contentsOf: store.folder.appendingPathComponent(marker), encoding: .utf8)) ?? ""
        return Set(text.split(whereSeparator: \.isNewline).map(String.init))
    }

    /// Copies every conversation of `repos` found in `conversations` into `store`, and each live one's audit log in
    /// `logs` to its new name. Returns the old conversation id ("<repo path>@") of each live conversation with the
    /// session it became, so pins can follow. A repo is done once; done repos are skipped.
    @discardableResult
    static func run(conversations: URL, logs: URL?, into store: SessionStore, repos: [Repo]) -> [String: String] {
        let done = migrated(store)
        let todo = repos.filter { !done.contains($0.path) }
        guard !todo.isEmpty else { return [:] }
        var moved: [String: String] = [:]
        for repo in todo {
            let oldID = repo.path + "@"
            let stem = ConversationStem.name(repoName: repo.name, id: oldID)
            if let record = live(stem: stem, repo: repo, in: conversations, into: store) {
                moved[oldID] = record.id
                if let logs { copyLog(logs, from: stem, to: ConversationStem.name(repoName: repo.name, id: record.id)) }
            }
            archived(stem: stem, repo: repo, in: conversations, into: store)
        }
        try? FileManager.default.createDirectory(at: store.folder, withIntermediateDirectories: true)
        let all = (done.union(todo.map(\.path))).sorted().joined(separator: "\n") + "\n"
        try? all.write(to: store.folder.appendingPathComponent(marker), atomically: true, encoding: .utf8)
        return moved
    }

    private static func live(stem: String, repo: Repo, in folder: URL, into store: SessionStore) -> SessionRecord? {
        let base = folder.appendingPathComponent(stem)
        func url(_ suffix: String) -> URL { URL(fileURLWithPath: base.path + "." + suffix) }
        let transcript: Data
        if let data = try? Data(contentsOf: url("transcript.json")), Transcript.decode(data) != nil {
            transcript = data
        } else if let rtf = try? Data(contentsOf: url("rtf")), !rtf.isEmpty, let data = Transcript.encode([.legacy(rtf: rtf)]) {
            transcript = data
        } else {
            return nil
        }
        let entries = Transcript.decode(transcript) ?? []
        guard !entries.isEmpty else { return nil }
        let summary = ConversationArchive.summary(of: entries)
        let modified = (try? FileManager.default.attributesOfItem(atPath: url("transcript.json").path)[.modificationDate] as? Date)
            ?? (try? FileManager.default.attributesOfItem(atPath: url("rtf").path)[.modificationDate] as? Date) ?? Date()
        let meta = (try? Data(contentsOf: url("meta"))).flatMap { try? JSONDecoder().decode(ConversationMeta.self, from: $0) }
        let session = (try? String(contentsOf: url("session"), encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines)
        let record = SessionRecord(
            repo: repo.path, title: summary.turns > 0 ? summary.title : untitled, created: summary.started ?? modified, lastUsed: modified,
            model: meta?.model, effort: meta?.effort, cliSessionID: session.flatMap { $0.isEmpty ? nil : $0 },
            turns: max(summary.turns, 1)
        )
        if let prompt = try? Data(contentsOf: url("prompt")) {
            try? FileManager.default.createDirectory(at: store.folder.appendingPathComponent(record.id), withIntermediateDirectories: true)
            try? prompt.write(to: store.promptURL(record.id), options: .atomic)
        }
        return store.save(record, transcript: transcript) ? record : nil
    }

    private static func archived(stem: String, repo: Repo, in folder: URL, into store: SessionStore) {
        let archive = ConversationArchive(folder: folder.appendingPathComponent("archive").appendingPathComponent(stem))
        for item in archive.list() {
            guard let entries = archive.entries(of: item.id), let transcript = Transcript.encode(entries) else { continue }
            let record = SessionRecord(
                repo: repo.path, title: item.turns > 0 ? item.title : untitled, created: item.started, lastUsed: item.archived,
                cliSessionID: item.sessionID, archived: true, turns: max(item.turns, 1)
            )
            if let prompt = archive.prompt(of: item.id) {
                try? FileManager.default.createDirectory(at: store.folder.appendingPathComponent(record.id), withIntermediateDirectories: true)
                try? prompt.write(to: store.promptURL(record.id), options: .atomic)
            }
            store.save(record, transcript: transcript)
        }
    }

    private static func copyLog(_ logs: URL, from old: String, to new: String) {
        let source = logs.appendingPathComponent(old + ".jsonl")
        let target = logs.appendingPathComponent(new + ".jsonl")
        guard FileManager.default.fileExists(atPath: source.path), !FileManager.default.fileExists(atPath: target.path) else { return }
        try? FileManager.default.copyItem(at: source, to: target)
    }
}
