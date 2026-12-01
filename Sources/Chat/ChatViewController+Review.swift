import AppKit

/// Turn review and undo, on the conversation's side: a git snapshot before each message, a `TurnRecord` when the
/// turn ends (shown as the "Review this turn" block when the turn changed something), and Undo turn through the
/// CLI's file checkpoints (`rewind_files`). The review document itself lives in the reader.
extension ChatViewController {
    /// How long a message may wait for the snapshot before it goes anyway (the turn's review then has no git diff).
    private static let snapshotWait: UInt64 = 3_000_000_000

    // MARK: Recording a turn

    /// Takes the snapshot (off the main thread), then calls `send` on the main thread.
    func beforeTurn(in conversation: Conversation, records: Bool, send: @escaping @MainActor (TurnSnapshot?) -> Void) {
        guard records else {
            send(nil)
            return
        }
        let root = conversation.target.workingCopy
        Task { @MainActor in
            let snapshot = await Self.withinWait { TurnGit.snapshot(root) }
            send(snapshot)
        }
    }

    func startRecording(_ id: String, snapshot: TurnSnapshot?, in conversation: Conversation) {
        conversation.recording = (id, Date(), snapshot)
        conversation.turnCalls = []
        conversation.turnOutcomes = [:]
        conversation.turnBlocked = 0
    }

    /// At the end of a turn: the second snapshot and the record, then the review block when there is something to
    /// review. Git runs off the main thread.
    func recordTurn(in conversation: Conversation, durationMs: Int?) {
        guard let recording = conversation.recording else { return }
        conversation.recording = nil
        let root = conversation.target.workingCopy
        var inputs = TurnBuilder.Inputs(id: recording.id, started: recording.started, ended: Date(), durationMs: durationMs, root: root.path)
        inputs.start = recording.snapshot
        inputs.calls = conversation.turnCalls
        inputs.outcomes = conversation.turnOutcomes
        inputs.blocked = conversation.turnBlocked
        let haveStart = recording.snapshot != nil
        let previous = conversation.record.changes
        let title = conversation.record.displayTitle
        Task { @MainActor [weak self, weak conversation] in
            let (built, changes) = await Task.detached(priority: .userInitiated) { () -> (TurnRecord, SessionChanges?) in
                var inputs = inputs
                if haveStart { inputs.end = TurnGit.snapshot(root) }
                let built = TurnGit.record(inputs, root: root)
                LocalHistoryRecorder.shared.recordTurn(built, root: root, title: title) // each file before and after the turn
                return (built, Self.sessionChanges(after: built, previous: previous, root: root))
            }.value
            guard let self, let conversation else { return }
            // What the whole session changed, for Agent Sessions: kept on its record, saved with it.
            if let changes, changes != conversation.record.changes {
                conversation.record.changes = changes
                self.sessions.update(conversation.record)
            }
            // A new message went out meanwhile (unlikely: this takes milliseconds): the block would land in its turn.
            guard !conversation.isRunning, conversation.prompts.last?.uuid == built.id else { return }
            self.links.turnRecorded?(built, conversation.target.repo.id)
            self.checkCommitMessages(built.commits, in: conversation)
            guard built.isWorthShowing else { return }
            self.add(.review(built), to: conversation)
            self.save(conversation)
        }
    }

    /// One of Claude's edit tools reported back: local history keeps the file as it is now, and the first time in the
    /// turn also as the turn's starting snapshot had it. The turn's end keeps every file it changed again
    /// (`recordTurn`), so a command's changes are kept too; this gives each edit its own step to go back to.
    func keepClaudeEdit(_ outcome: ToolOutcome, in conversation: Conversation) {
        guard !outcome.isError, let recording = conversation.recording,
              let call = conversation.turnCalls.last(where: { $0.id == outcome.toolUseID }), TurnBuilder.editTools.contains(call.name),
              let path = call.input["file_path"]?.string ?? call.input["notebook_path"]?.string, !path.isEmpty else { return }
        let root = conversation.target.workingCopy
        LocalHistoryRecorder.shared.recordClaudeEdit(path.hasPrefix("/") ? path : root.appendingPathComponent(path).path, root: root,
                                                     title: conversation.record.displayTitle, startTree: recording.snapshot?.tree,
                                                     started: recording.started)
    }

    /// The session's changes after a turn: git compares the tree before its first change with the one after this
    /// turn, for the files its turns touched. Nil when there is nothing new to say. Runs off the main thread.
    nonisolated static func sessionChanges(after turn: TurnRecord, previous: SessionChanges?, root: URL) -> SessionChanges? {
        guard let next = SessionChanges.next(after: turn, previous: previous) else { return nil }
        let range = [next.from, next.to, "--"] + next.paths
        let numstat = TurnGit.git(["diff", "--numstat", "--no-renames"] + range, in: root)
        let nameStatus = TurnGit.git(["diff", "--name-status", "--no-renames"] + range, in: root)
        guard numstat.ok, nameStatus.ok else { return nil }
        return SessionChanges.make(from: next.from, to: next.to, paths: next.paths, numstat: numstat.output, nameStatus: nameStatus.output)
    }

    /// The commit-summaries rule, checked: when the turn's newest commit is still the branch's last, isn't pushed and
    /// its message breaks the rule, Claude is asked once to reword it. Older commits are left as they are.
    func checkCommitMessages(_ commits: [String], in conversation: Conversation) {
        guard !conversation.target.isReadOnly,
              let newest = commits.first?.split(separator: "\t").first.map(String.init),
              !conversation.rewordAsked.contains(newest) else { return }
        let folder = conversation.target.workingCopy
        Task { @MainActor [weak self, weak conversation] in
            async let message = Shell.run("git", ["log", "-1", "--format=%B", newest], in: folder)
            async let head = Shell.run("git", ["rev-parse", "HEAD"], in: folder)
            async let remote = Shell.run("git", ["branch", "-r", "--contains", newest], in: folder)
            let (text, top, pushed) = await (message, head, remote)
            guard let self, let conversation, text.ok, top.output.hasPrefix(newest),
                  pushed.output.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
            let problems = CommitMessageCheck.problems(text.output)
            guard !problems.isEmpty else { return }
            conversation.rewordAsked.insert(newest)
            self.add(.note(kind: .info, text: "The last commit's message doesn't follow the commit-summaries rule (\(problems.joined(separator: "; "))). Claude is asked to reword it."),
                     to: conversation, forceScroll: conversation === self.current)
            let ask = CommitMessageCheck.reword(newest, problems: problems)
            if conversation.isRunning { self.enqueue(ask, remote: false, in: conversation) } else { self.send(ask, in: conversation) }
        }
    }

    /// The result of `work` if it finishes within the snapshot wait; nil otherwise (it carries on, unused).
    private static func withinWait(_ work: @escaping @Sendable () -> TurnSnapshot?) async -> TurnSnapshot? {
        await withTaskGroup(of: TurnSnapshot??.self) { group in
            group.addTask { await Task.detached(priority: .userInitiated) { work() }.value }
            group.addTask {
                try? await Task.sleep(nanoseconds: snapshotWait)
                return .some(nil)
            }
            let first = await group.next() ?? nil
            group.cancelAll()
            return first ?? nil
        }
    }

    // MARK: Reviewing

    /// Opens the review document in the reader.
    func openReview(_ record: TurnRecord?, scope: ReviewScope) {
        links.openReview?(record, scope)
    }

    /// The latest turn's record in the conversation in front, for Session ▸ Review Last Turn and launch actions.
    var latestRecord: TurnRecord? { current?.transcript.latestReview?.record }

    // MARK: Undo

    func undoAvailability(_ record: TurnRecord, at index: Int, in conversation: Conversation) -> TurnUndo.Availability {
        TurnUndo.availability(record, isLatest: conversation.transcript.latestReview?.index == index,
                              running: conversation.isRunning, sessionOpen: conversation.session.isLaunched)
    }

    /// True when Session ▸ Undo Last Turn can run now.
    var canUndoLastTurn: Bool {
        guard let conversation = current, let latest = conversation.transcript.latestReview else { return false }
        return undoAvailability(latest.record, at: latest.index, in: conversation) == .available
    }

    /// Session ▸ Undo Last Turn.
    func undoLastTurn(confirm: Bool = true) {
        guard let latest = current?.transcript.latestReview else { return }
        undoTurn(at: latest.index, confirm: confirm)
    }

    /// Asks the CLI what a rewind would restore, shows it, and rewinds when the user agrees. `confirm: false` skips
    /// the question (for a launch action that checks the whole path).
    func undoTurn(at index: Int, confirm: Bool = true) {
        guard let conversation = current, case .review(let record) = conversation.transcript.entry(index) else { return }
        let availability = undoAvailability(record, at: index, in: conversation)
        guard availability == .available else {
            inform("Can't undo this turn", TurnUndo.help(availability))
            return
        }
        let dryRun: [String: JSONValue] = ["subtype": .string("rewind_files"), "user_message_id": .string(record.id), "dry_run": .bool(true)]
        let asked = conversation.session.sendControlIfRunning(dryRun) { [weak self, weak conversation] reply in
            guard let self, let conversation else { return }
            let preview = RewindPreview.parse(ok: reply.ok, payload: reply.payload, error: reply.error)
            guard preview.canRewind else {
                self.inform("Can't undo this turn", preview.error ?? "Claude Code has no checkpoint for this turn.")
                return
            }
            let plan = TurnUndo.plan(record, preview: preview, root: conversation.target.workingCopy.path)
            guard confirm else {
                self.rewind(record, plan: plan, refill: true, in: conversation)
                return
            }
            self.confirmUndo(plan) { refill in self.rewind(record, plan: plan, refill: refill, in: conversation) }
        }
        if !asked { inform("Can't undo this turn", TurnUndo.help(.sessionEnded)) }
    }

    /// The confirmation, as a sheet on the window: what will be restored and what will not.
    func confirmUndo(_ plan: TurnUndo.Plan, then perform: @escaping (_ refill: Bool) -> Void) {
        let text = TurnUndo.confirmation(plan)
        let alert = NSAlert()
        alert.messageText = text.title
        alert.informativeText = text.body
        alert.addButton(withTitle: "Undo Turn")
        alert.addButton(withTitle: "Cancel")
        alert.showsSuppressionButton = true
        alert.suppressionButton?.title = "Put my message back in the composer"
        alert.suppressionButton?.state = .on
        let respond: (NSApplication.ModalResponse) -> Void = { response in
            guard response == .alertFirstButtonReturn else { return }
            perform(alert.suppressionButton?.state == .on)
        }
        if let window = view.window { alert.beginSheetModal(for: window, completionHandler: respond) } else { respond(alert.runModal()) }
    }

    /// The real rewind, then the note, the record marked undone, and the message back in the composer.
    private func rewind(_ record: TurnRecord, plan: TurnUndo.Plan, refill: Bool, in conversation: Conversation) {
        let request: [String: JSONValue] = ["subtype": .string("rewind_files"), "user_message_id": .string(record.id)]
        let asked = conversation.session.sendControlIfRunning(request) { [weak self, weak conversation] reply in
            guard let self, let conversation else { return }
            guard reply.ok, reply.payload?["canRewind"]?.bool != false else {
                self.inform("Couldn't undo this turn", reply.error ?? reply.payload?["error"]?.string ?? "Claude Code refused the rewind. Nothing was changed.")
                return
            }
            if let found = conversation.transcript.review(id: record.id) {
                var undone = found.record
                undone.undone = TurnUndoNote(date: Date(), restored: plan.restore, notRestored: plan.notCovered)
                conversation.transcript.replace(found.index, with: .review(undone))
                self.redraw(found.index, in: conversation)
            }
            self.add(.note(kind: .info, text: TurnUndo.note(plan)), to: conversation, forceScroll: conversation === self.current)
            conversation.undoContext = TurnUndo.contextLine(plan)
            if refill, conversation === self.current, self.composer.text.isEmpty, let prompt = self.prompt(before: record.id, in: conversation) {
                self.composer.text = prompt
            }
            let root = conversation.target.workingCopy
            let restored = plan.restore.map { $0.hasPrefix("/") ? URL(fileURLWithPath: $0) : root.appendingPathComponent($0) }
            for file in restored { // local history keeps each file as the undo left it
                LocalHistoryRecorder.shared.recordDisk(file.path, LocalAction(kind: .revert, detail: "Undid Claude's turn"), before: nil, root: root.path)
            }
            NotificationCenter.default.post(name: .claudeChangedFiles, object: restored)
            self.links.statusChanged?()
            self.save(conversation)
        }
        if !asked { inform("Couldn't undo this turn", TurnUndo.help(.sessionEnded)) }
    }

    /// The text the user typed for the turn with this record: the prompt entry before its review block.
    private func prompt(before id: String, in conversation: Conversation) -> String? {
        guard let review = conversation.transcript.review(id: id) else { return nil }
        for index in stride(from: review.index - 1, through: 0, by: -1) {
            if case .prompt(let text, _) = conversation.transcript.entries[index] { return text }
        }
        return nil
    }

    private func inform(_ title: String, _ text: String) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = text
        alert.addButton(withTitle: "OK")
        if let window = view.window { alert.beginSheetModal(for: window) } else { alert.runModal() }
    }

    // MARK: Review comments

    /// Comments from the review, sent to Claude as one message (or left in the composer while a turn runs).
    func sendReviewComments(_ text: String) {
        guard let conversation = current else { return }
        if conversation.isRunning || conversation.pendingAnswer != nil {
            composer.text = text
            focusComposer()
        } else {
            send(text)
        }
    }
}
