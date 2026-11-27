import AppKit

/// Keeping sessions between launches.
///
/// Each session is stored as its record, its transcript entries (JSON) and the prompt record it ran with, in its own
/// folder (`SessionStore`), so reopening the app renders the same document and the next message continues the same
/// Claude session. Conversations saved by builds before sessions are brought over once (`SessionMigration`).
extension ChatViewController {
    /// Where builds before sessions kept conversations; read only to bring them over.
    static let legacyConversationsFolder = AppSupport.folder.appendingPathComponent("conversations")

    /// `-freshConversation YES` opens every conversation empty and leaves what was saved alone, for screenshots.
    static var startsFresh: Bool {
        UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)["freshConversation"].map { "\($0)" == "YES" || "\($0)" == "1" } ?? false
    }

    func save(_ conversation: Conversation) {
        guard !Self.startsFresh, !conversation.transcript.entries.isEmpty, let saved = conversation.transcript.saved() else { return }
        var record = conversation.record
        // Until a split-off session's own id arrives, its process holds the parent's: that one is not this session's.
        if let id = conversation.session.sessionID, id != record.forkFrom {
            record.cliSessionID = id
            record.forkFrom = nil
        }
        // A session with only notes in it (a push, a preview) has nothing of its own to keep.
        guard !record.isEmpty else { return }
        sessions.update(record, transcript: saved.json, pictures: saved.pictures)
        conversation.record = record
    }

    func restore(_ conversation: Conversation) -> Bool {
        let id = conversation.record.id
        guard !Self.startsFresh, let data = sessions.store.transcript(id), let entries = Transcript.decode(data), !entries.isEmpty else { return false }
        for entry in entries { conversation.transcript.append(entry) }
        // A request saved while it waited has no process to answer it any more.
        conversation.transcript.closeOpenAsks()
        // Saved before costs were kept: what its turns' footers say it cost.
        if conversation.record.costUSD == nil { conversation.record.costUSD = SessionCost.fromFooters(entries) }
        renderAll(conversation)
        if let session = conversation.record.cliSessionID, !session.isEmpty {
            conversation.session.resume(session)
        }
        return true
    }

    /// Sessions saved before costs were kept get theirs from their footers, once per launch, after any migration.
    /// A conversation already open takes the same figure into its own record, which is the one later turns add to.
    private func backfillCostsOnce() {
        guard !costsBackfilled else { return }
        costsBackfilled = true
        sessions.backfillCosts { [weak self] costs in
            for (id, cost) in costs {
                guard let conversation = self?.conversations[id], conversation.record.costUSD == nil else { continue }
                conversation.record.costUSD = cost
            }
        }
    }

    /// Keeps the transcript but not the Claude session it was resuming.
    func forgetSession(of conversation: Conversation) {
        conversation.record.cliSessionID = nil
    }

    /// Brings conversations saved before sessions into the store, for repos not brought over yet; pins follow.
    /// Returns true when something came over.
    @discardableResult
    func migrateSessions(repos: [Repo], pins: PinStore) -> Bool {
        guard !Self.startsFresh, !repos.isEmpty else { return false }
        defer { backfillCostsOnce() }
        let moved = SessionMigration.run(
            conversations: Self.legacyConversationsFolder, logs: AppSupport.folder.appendingPathComponent("logs"),
            into: sessions.store, repos: repos.map { SessionMigration.Repo(name: $0.name, path: $0.id) }
        )
        guard !moved.isEmpty else { return false }
        for (old, new) in moved { pins.copy(from: old, to: new) }
        sessions.reload()
        return true
    }
}
