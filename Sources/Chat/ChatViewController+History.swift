import AppKit

/// Earlier conversations: ⌘N puts the conversation aside instead of throwing it away, and any earlier one can be
/// reopened and continued. The rules (what is kept, for how long, how it is named) live in `ConversationArchive`.
///
/// A conversation is in one place at a time: live (the flat files in `ChatViewController+Store.swift`) or archived.
/// Reopening moves it back, so no two conversations ever hold the same Claude session.
extension ChatViewController {
    /// `conversations/archive/<repo>-<hash>/`, named like the live files.
    func archive(for target: ChatTarget) -> ConversationArchive {
        let live = storeURL(target, "x").deletingPathExtension().lastPathComponent
        return ConversationArchive(folder: Self.storeFolder.appendingPathComponent("archive").appendingPathComponent(live))
    }

    /// Earlier conversations of the conversation in front, the most recent first.
    var earlierConversations: [ArchivedConversation] {
        current.map { archive(for: $0.target).list() } ?? []
    }

    /// Ends the conversation in front, puts it aside, and shows a new, empty one for the same target.
    func newSession() {
        guard let old = current else { return }
        retire(old)
        show(old.target)
        onActivity?()
        focusComposer()
    }

    /// Puts the conversation in front aside and continues `item` in its place. Claude's session is resumed when
    /// Claude Code still has it; when it does not, the transcript opens for reading and the next message starts a
    /// new session, and a note says so.
    func reopen(_ item: ArchivedConversation) {
        guard let old = current else { return }
        let target = old.target
        let archive = archive(for: target)
        guard let entries = archive.entries(of: item.id), let data = Transcript.encode(entries) else {
            NSSound.beep()
            return
        }
        retire(old)

        // Move it back to the live files; `show` then restores it the usual way (house-rules note and resume included).
        try? data.write(to: storeURL(target, "transcript.json"), options: .atomic)
        if let prompt = archive.prompt(of: item.id) { try? prompt.write(to: storeURL(target, "prompt"), options: .atomic) }
        let resumable = item.sessionID.map {
            ClaudeSessionFile.exists(sessionID: $0, directory: target.repo.url.path, home: FileManager.default.homeDirectoryForCurrentUser)
        } ?? false
        if resumable, let id = item.sessionID {
            try? id.write(to: storeURL(target, "session"), atomically: true, encoding: .utf8)
        }
        archive.remove(item.id)

        show(target)
        if let conversation = current {
            let note = resumable
                ? "Reopened. Your next message continues the same Claude session."
                : "Reopened for reading: Claude Code no longer has this session (it keeps them for 30 days). "
                    + "Your next message starts a new one; the transcript above stays for reference."
            add(.note(kind: .info, text: note), to: conversation, forceScroll: true)
        }
        onActivity?()
        focusComposer()
    }

    /// Stops the conversation's process, archives what it holds and clears the live files.
    private func retire(_ conversation: Conversation) {
        conversation.session.terminate() // interrupts a running turn first, so Claude Code ends it cleanly
        if !Self.startsFresh {
            save(conversation) // so the stored prompt record is current
            let sessionID = conversation.session.sessionID
                ?? (try? String(contentsOf: storeURL(conversation.target, "session"), encoding: .utf8))?.trimmingCharacters(in: .whitespacesAndNewlines)
            archive(for: conversation.target).archive(
                conversation.transcript.entries, sessionID: sessionID,
                prompt: try? Data(contentsOf: storeURL(conversation.target, "prompt"))
            )
        }
        forget(conversation)
        drop(conversation)
    }

    // MARK: Launch options

    /// `-open history`: three earlier conversations for the repo in front, made up, and the new conversation that
    /// lists them. Replaces whatever was archived for that repo, so run it on a fixture workspace.
    func previewHistory() {
        guard let target = current?.target else { return }
        let archive = archive(for: target)
        archive.list().forEach { archive.remove($0.id) }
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
            archive.archive(entries, sessionID: UUID().uuidString.lowercased(), now: started.addingTimeInterval(1800))
        }
        updateEmptyState()
    }

    /// `-open reopen:<n>`: reopens the n-th earlier conversation (1 is the most recent).
    func previewReopen(_ argument: String) {
        let list = earlierConversations
        let index = (Int(argument) ?? 1) - 1
        guard list.indices.contains(index) else { return }
        reopen(list[index])
    }
}
