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
        show(session: draft(in: repo), repo: repo)
        onActivity?()
        focusComposer()
    }

    /// Puts the session in front aside: its process ends and it moves under Earlier. `next` takes its place (the tab
    /// beside it); without one, the repo's latest session, else a new one.
    func archiveCurrent(showing next: SessionRecord? = nil) {
        guard let conversation = current else { return }
        let repo = conversation.target.repo
        conversation.session.terminate() // interrupts a running turn first, so Claude Code ends it cleanly
        save(conversation)
        if conversation.record.isEmpty {
            sessions.dropDraft(conversation.record.id)
        } else {
            conversation.record.archived = true
        }
        drop(conversation)
        if let next = next.flatMap({ sessions.record($0.id) }), next.repo == repo.id, !next.archived, next.id != conversation.record.id {
            show(session: next, repo: repo)
        } else {
            showRepo(repo)
        }
        onActivity?()
    }

    /// Puts aside a session that is not in front: its process ends, if it had one.
    func archive(_ record: SessionRecord) {
        guard !record.isEmpty else {
            sessions.dropDraft(record.id)
            return
        }
        if let conversation = conversations[record.id] {
            guard conversation !== current else { return archiveCurrent() }
            conversation.session.terminate()
            save(conversation)
            conversation.record.archived = true
            drop(conversation)
        } else {
            var record = sessions.record(record.id) ?? record // as it is now, not as the caller last saw it
            record.archived = true
            sessions.update(record)
        }
        onActivity?()
    }

    /// The session's worktree was removed (Finish): it is an ordinary session in the repo's folder from now on, and
    /// keeps its branch's name for the record.
    func worktreeRemoved(_ id: String) {
        guard var record = conversations[id]?.record ?? sessions.record(id) else { return }
        record.workingCopy = record.repo
        if let conversation = conversations[id] { conversation.record = record } else { sessions.update(record) }
    }

    /// Renames a session; an empty name gives it back its first message as title.
    func rename(_ id: String, to name: String) {
        let trimmed = name.split(whereSeparator: \.isNewline).first.map { $0.trimmingCharacters(in: .whitespaces) } ?? ""
        guard var record = conversations[id]?.record ?? sessions.record(id), !record.isEmpty else { return }
        if trimmed.isEmpty {
            let entries = conversations[id]?.transcript.entries ?? sessions.store.transcript(id).flatMap(Transcript.decode) ?? []
            record.title = ConversationArchive.summary(of: entries).title
        } else {
            record.title = trimmed
        }
        if let conversation = conversations[id] { conversation.record = record } else { sessions.update(record) }
        onActivity?()
    }

    /// Brings a put-aside session back. Claude's session is resumed when Claude Code still has it; when it does not,
    /// the transcript opens for reading and the next message starts a new session, and a note says so.
    func reopen(_ item: SessionRecord) {
        guard let front = current, front.target.repo.id == item.repo else { return }
        var record = item
        record.archived = false
        record.lastUsed = Date()
        let resumable = record.provider == .codex ? record.cliSessionID != nil : record.cliSessionID.map {
            ClaudeSessionFile.exists(sessionID: $0, directory: record.workingCopy, home: FileManager.default.homeDirectoryForCurrentUser)
        } ?? false
        if !resumable { record.cliSessionID = nil }
        sessions.update(record)
        show(session: record, repo: front.target.repo)
        if let conversation = current, conversation.record.id == record.id {
            let note = resumable
                ? "Reopened. Your next message resumes the \(record.provider.name) thread."
                : "Reopened for reading. No resumable thread was found. "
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

    /// `-open sessions`: a made-up list for the repo in front, as tabs: four sessions (one split off from another, one
    /// on a branch of its own, one read-only), and two put aside. Written to the session store, so run it on a
    /// fixture workspace. The branch session's worktree is not made: it is never put in front.
    func previewSessions() {
        guard let repo = current?.target.repo else { return }
        // Each launch writes the samples afresh, so the ones from earlier launches go first; otherwise every run on
        // the same workspace adds another copy of each.
        let titles: Set<String> = ["Fix the cart rounding for yen", "Add a regression test for yen totals",
                                   "Summarise what changed on this branch", "Move the tax rules into their own module",
                                   "Why is the login test flaky?", "Tighten the checkout error message", "Upgrade the date library"]
        for old in sessions.records where old.repo == repo.id && titles.contains(old.title) { sessions.remove(old.id) }
        let now = Date()
        // `cost` is what the record says; `footer` what its one turn's footer says. A record with no cost but a footer
        // is one saved before costs were kept: its cost is worked out from the footer, as at launch.
        func make(_ title: String, hoursAgo: Double, parent: String? = nil, readOnly: String? = nil, branch: String? = nil,
                  archived: Bool = false, cost: Double? = nil, footer: Double? = nil) -> SessionRecord {
            let used = now.addingTimeInterval(-hoursAgo * 3600)
            var record = SessionRecord(repo: repo.id, parentID: parent, created: used, readOnlyRef: readOnly, author: readOnly == nil ? nil : "aiko",
                                       archived: archived, costUSD: cost)
            if let branch {
                record.workingCopy = SessionWorktree.path(repo: repo.id, branch: branch)
                record.branch = branch
                record.base = repo.branch
            }
            record.noteSent(title, at: used)
            var entries: [TranscriptEntry] = [.prompt(text: title, date: used), .reply(markdown: "A sample reply for **\(title.lowercased())**.")]
            if let footer { entries.append(.turnEnd(TurnFooter(ended: used, durationMs: 21_000, costUSD: footer))) }
            sessions.update(record, transcript: Transcript.encode(entries))
            return record
        }
        var cart = make("Fix the cart rounding for yen", hoursAgo: 2, cost: 0.42)
        // Agent Sessions shows what a session changed: the cart session gets the repo's real uncommitted changes
        // (HEAD's tree against a snapshot), so its files open real diffs; the others get made-up counts.
        let headTree = TurnGit.git(["rev-parse", "HEAD^{tree}"], in: repo.url).output.trimmingCharacters(in: .whitespacesAndNewlines)
        if let snapshot = TurnGit.snapshot(repo.url), let tree = snapshot.tree, !headTree.isEmpty {
            var turn = TurnRecord(id: "preview", started: now, ended: now)
            turn.startTree = headTree
            turn.endTree = tree
            turn.files = TurnGit.git(["diff", "--name-only", "--no-renames", headTree, tree], in: repo.url).output
                .split(separator: "\n").map { TurnFile(path: String($0), byTool: true) }
            cart.changes = Self.sessionChanges(after: turn, previous: nil, root: repo.url)
            sessions.update(cart)
        }
        var test = make("Add a regression test for yen totals", hoursAgo: 1.5, parent: cart.id, cost: 0.07)
        test.changes = SessionChanges(from: "preview", to: "preview", touched: ["test/cart.test.ts"],
                                      files: [TurnFile(path: "test/cart.test.ts", change: .added, added: 24, removed: 0, byTool: true)])
        sessions.update(test)
        _ = make("Summarise what changed on this branch", hoursAgo: 26, footer: 0.03)
        var tax = make("Move the tax rules into their own module", hoursAgo: 3, branch: "tax-rules", cost: 0.18)
        tax.changes = SessionChanges(from: "preview", to: "preview", touched: ["src/tax.ts", "src/cart.ts"], files: [
            TurnFile(path: "src/tax.ts", change: .added, added: 61, removed: 0, byTool: true),
            TurnFile(path: "src/cart.ts", added: 4, removed: 38, byTool: true),
        ])
        sessions.update(tax)
        _ = make("Why is the login test flaky?", hoursAgo: 0.2, readOnly: "aiko/login-retry", cost: 0.004)
        _ = make("Tighten the checkout error message", hoursAgo: 24 * 5, archived: true, cost: 1.2)
        _ = make("Upgrade the date library", hoursAgo: 24 * 9, archived: true)
        sessions.backfillCosts()
        show(session: cart, repo: repo)
    }

    /// `-open reopen:<n>`: reopens the n-th earlier session (1 is the most recent).
    func previewReopen(_ argument: String) {
        let list = earlierConversations
        let index = (Int(argument) ?? 1) - 1
        guard list.indices.contains(index) else { return }
        reopen(list[index])
    }
}
