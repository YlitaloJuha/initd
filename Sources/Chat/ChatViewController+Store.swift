import AppKit

/// Keeping conversations between launches.
///
/// Each conversation is stored as its transcript entries (JSON) plus the id of its Claude session, so reopening the
/// app renders the same document and the next message continues the same session. Conversations saved as rich text
/// by earlier builds still open: their text becomes one entry, kept as it was, with new turns added below it.
extension ChatViewController {
    private static let storeFolder: URL = {
        let folder = AppSupport.folder.appendingPathComponent("conversations")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }()

    private func storeURL(_ target: ChatTarget, _ suffix: String) -> URL {
        // A short stable name derived from the repo path and branch.
        var hash: UInt64 = 5381
        for byte in target.id.utf8 { hash = hash &* 33 &+ UInt64(byte) }
        return Self.storeFolder.appendingPathComponent("\(target.repo.name)-\(String(hash, radix: 16)).\(suffix)")
    }

    /// `-freshConversation YES` opens every conversation empty and leaves what was saved alone, for screenshots.
    private static var startsFresh: Bool {
        UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)["freshConversation"].map { "\($0)" == "YES" || "\($0)" == "1" } ?? false
    }

    func save(_ conversation: Conversation) {
        guard !Self.startsFresh, !conversation.transcript.entries.isEmpty, let data = conversation.transcript.encoded() else { return }
        try? data.write(to: storeURL(conversation.target, "transcript.json"), options: .atomic)
        // The rich text of an older build now lives inside the transcript.
        try? FileManager.default.removeItem(at: storeURL(conversation.target, "rtf"))
        if let id = conversation.session.sessionID {
            try? id.write(to: storeURL(conversation.target, "session"), atomically: true, encoding: .utf8)
        }
        // What the session started with, so a later restore can say if the house rules changed.
        PromptLedger.save(conversation.launch.prompt, to: storeURL(conversation.target, "prompt"))
    }

    func restore(_ conversation: Conversation) -> Bool {
        guard !Self.startsFresh, let entries = savedEntries(conversation.target), !entries.isEmpty else { return false }
        for entry in entries { conversation.transcript.append(entry) }
        renderAll(conversation)
        if let note = PromptLedger.noteOnRestore(conversation.launch.prompt, storedAt: storeURL(conversation.target, "prompt")) {
            add(.note(kind: .houseRules, text: note), to: conversation)
        }
        if let id = try? String(contentsOf: storeURL(conversation.target, "session"), encoding: .utf8), !id.isEmpty {
            conversation.session.resume(id.trimmingCharacters(in: .whitespacesAndNewlines))
        }
        return true
    }

    /// The saved transcript, or an older build's rich text as a single entry.
    private func savedEntries(_ target: ChatTarget) -> [TranscriptEntry]? {
        if let data = try? Data(contentsOf: storeURL(target, "transcript.json")), let entries = Transcript.decode(data) { return entries }
        guard let rtf = try? Data(contentsOf: storeURL(target, "rtf")), let text = NSAttributedString(rtf: rtf, documentAttributes: nil), text.length > 0 else { return nil }
        return [.legacy(rtf: rtf)]
    }

    func forget(_ conversation: Conversation) {
        guard !Self.startsFresh else { return }
        for suffix in ["transcript.json", "rtf", "session", "prompt"] { try? FileManager.default.removeItem(at: storeURL(conversation.target, suffix)) }
    }

    /// Keeps the transcript but not the Claude session it was resuming.
    func forgetSession(of conversation: Conversation) {
        try? FileManager.default.removeItem(at: storeURL(conversation.target, "session"))
    }
}
