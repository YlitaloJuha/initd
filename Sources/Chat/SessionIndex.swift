import Foundation

/// Every session the app knows: the ones on disk (`SessionStore`) and the drafts shown but not yet sent to, which
/// live only in memory. The sidebar reads it; the chat keeps it current.
final class SessionIndex: ObservableObject {
    @Published private(set) var records: [SessionRecord] = []
    /// The session in front of the chat, for the sidebar's selection.
    @Published var currentID: String?

    let store: SessionStore
    /// `-freshConversation YES`: nothing is read or written, for screenshots.
    let isFresh: Bool

    init(store: SessionStore = SessionStore(folder: AppSupport.folder.appendingPathComponent("sessions")), fresh: Bool) {
        self.store = store
        self.isFresh = fresh
        if !fresh {
            store.prune()
            records = store.list()
        }
    }

    func record(_ id: String) -> SessionRecord? {
        records.first { $0.id == id }
    }

    /// Takes in a changed record, and writes it unless it is a draft. `transcript` (and the picture files it refers
    /// to) go with it when given.
    func update(_ record: SessionRecord, transcript: Data? = nil, pictures: [String: Data] = [:]) {
        if let index = records.firstIndex(where: { $0.id == record.id }) {
            if records[index] == record, transcript == nil { return } // nothing new to write
            records[index] = record
        } else {
            records.append(record)
        }
        guard !isFresh, !record.isEmpty else { return }
        store.save(record, transcript: transcript, pictures: pictures)
    }

    /// Forgets a draft that was never sent to (it has nothing on disk).
    func dropDraft(_ id: String) {
        guard let record = record(id), record.isEmpty else { return }
        records.removeAll { $0.id == id }
    }

    /// Deletes a session, on disk too.
    func remove(_ id: String) {
        records.removeAll { $0.id == id }
        if !isFresh { store.remove(id) }
    }

    /// Reads the store again (after the old conversations were brought over).
    func reload() {
        guard !isFresh else { return }
        let saved = store.list()
        let ids = Set(saved.map(\.id))
        records = saved + records.filter { $0.isEmpty && !ids.contains($0.id) }
    }
}
