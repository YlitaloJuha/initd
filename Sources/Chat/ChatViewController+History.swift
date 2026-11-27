import AppKit

/// New sessions and earlier ones: ⌘N starts a new session in the repo in front and leaves the others in the list;
/// a session can be put aside (archived) and reopened later. What is kept, and for how long, is `SessionStore`'s.
extension ChatViewController {
    /// Put-aside sessions of the repo in front, the most recently used first.
    var earlierConversations: [SessionRecord] {
        current.map { SessionOrder.archived(sessions.records, repo: $0.target.repo.id) } ?? []
    }

    /// ⌘N: a new, empty session in the repo in front. The one in front stays where it is in the list.
    func newSession() {
        guard let old = current else { return }
        guard !old.record.isEmpty || old.target.isReadOnly else {
            focusComposer() // already an empty session
            return
        }
        let repo = old.target.repo
        show(session: draft(in: repo), repo: repo, home: old.target.home)
        onActivity?()
        focusComposer()
    }

    /// Puts the session in front aside: its process ends and it moves under Earlier. The repo's next session takes
    /// its place.
    func archiveCurrent() {
        guard let conversation = current else { return }
        let repo = conversation.target.repo
        let home = conversation.target.home
        conversation.session.terminate() // interrupts a running turn first, so Claude Code ends it cleanly
        save(conversation)
        if conversation.record.isEmpty {
            sessions.dropDraft(conversation.record.id)
        } else {
            conversation.record.archived = true
        }
        drop(conversation)
        showRepo(repo, home: home)
        onActivity?()
    }

    /// Brings a put-aside session back. Claude's session is resumed when Claude Code still has it; when it does not,
    /// the transcript opens for reading and the next message starts a new session, and a note says so.
    func reopen(_ item: SessionRecord) {
        guard let front = current, front.target.repo.id == item.repo else { return }
        var record = item
        record.archived = false
        record.lastUsed = Date()
        let resumable = record.cliSessionID.map {
            ClaudeSessionFile.exists(sessionID: $0, directory: record.workingCopy, home: FileManager.default.homeDirectoryForCurrentUser)
        } ?? false
        if !resumable { record.cliSessionID = nil }
        sessions.update(record)
        show(session: record, repo: front.target.repo, home: front.target.home)
        if let conversation = current, conversation.record.id == record.id {
            let note = resumable
                ? "Reopened. Your next message continues the same Claude session."
                : "Reopened for reading: Claude Code no longer has this session (it keeps them for 30 days). "
                    + "Your next message starts a new one; the transcript above stays for reference."
            add(.note(kind: .info, text: note), to: conversation, forceScroll: true)
        }
        onActivity?()
        focusComposer()
    }

    // MARK: Launch options

    /// `-open history`: three put-aside sessions for the repo in front, made up, listed by the empty session. Writes
    /// them to the session store, so run it on a fixture workspace.
    func previewHistory() {
        guard let repo = current?.target.repo else { return }
        for old in SessionOrder.archived(sessions.records, repo: repo.id) { sessions.remove(old.id) }
        let now = Date()
        let samples: [(hoursAgo: Double, prompts: [String])] = [
            (24 * 12, ["Why does the cart total round down on some currencies?", "Fix it with a test for yen"]),
            (24 * 3, ["Summarise what changed on this branch"]),
            (2, ["Review the uncommitted changes", "Tighten the error message in checkout", "Run the tests", "Commit it"]),
        ]
        for sample in samples {
            let started = now.addingTimeInterval(-sample.hoursAgo * 3600)
            let entries: [TranscriptEntry] = sample.prompts.enumerated().flatMap { index, text -> [TranscriptEntry] in
                [.prompt(text: text, date: started.addingTimeInterval(Double(index) * 120)),
                 .reply(markdown: "Done: a sample reply for **\(text.lowercased())**.")]
            }
            var record = SessionRecord(repo: repo.id, created: started, cliSessionID: UUID().uuidString.lowercased(), archived: true)
            for (index, text) in sample.prompts.enumerated() { record.noteSent(text, at: started.addingTimeInterval(Double(index) * 120)) }
            record.lastUsed = started.addingTimeInterval(1800)
            sessions.update(record, transcript: Transcript.encode(entries))
        }
        updateEmptyState()
    }

    /// `-open reopen:<n>`: reopens the n-th earlier session (1 is the most recent).
    func previewReopen(_ argument: String) {
        let list = earlierConversations
        let index = (Int(argument) ?? 1) - 1
        guard list.indices.contains(index) else { return }
        reopen(list[index])
    }
}
