import AppKit

/// The conversation: previews and test entry points.
extension MainWindowController {
    // Session menu items for the composer's own controls; the composer shows the menus above its chips.
    @objc func chooseModelFromMenu(_ sender: Any?) { chat.composer.showModelMenu(sender) }
    @objc func chooseEffortFromMenu(_ sender: Any?) { chat.composer.showEffortMenu(sender) }
    @objc func togglePlanFirst(_ sender: Any?) { chat.composer.togglePlanFirst(sender) }

    // MARK: Turn review and undo

    /// Session ▸ Review Last Turn: the review of the latest turn, or the uncommitted changes when there is none.
    @objc func reviewLastTurn(_ sender: Any?) {
        let record = chat.latestRecord
        openReview(record, scope: record?.startTree != nil ? .turn : .uncommitted)
    }

    /// Session ▸ Undo Last Turn (⌥⌘Z).
    @objc func undoLastTurn(_ sender: Any?) { chat.undoLastTurn() }

    /// Session ▸ Show Decisions: who allowed or declined what in this conversation, as a page in the reader.
    @objc func showDecisions(_ sender: Any?) {
        guard let page = chat.auditPage() else { return }
        openInReader(.file, path: page.path, keep: true)
    }

    func openReview(_ record: TurnRecord?, scope: ReviewScope) {
        guard let repo = chat.current?.target.repo ?? store.activeRepo else { return }
        if store.selectedID != repo.id { store.selectedID = repo.id }
        main.reveal(.reader)
        reader.openReview(record, scope: scope, in: repo)
    }

    /// Links between the conversation and the reader for turn review. Called once, from `wireClaudeStatus`.
    func wireReview() {
        chat.links.openReview = { [weak self] record, scope in self?.openReview(record, scope: scope) }
        chat.links.turnRecorded = { [weak self] record, repoID in self?.reader.noteTurn(record, repoID: repoID) }
        reader.askForTurn = { [weak self] record in self?.chat.current?.transcript.ask(forReview: record.id) }
        reader.onSendComments = { [weak self] text in
            self?.main.reveal(.conversation)
            self?.chat.sendReviewComments(text)
        }
    }

    func chatLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "permission": chat.previewPermission(argument) // "permission", or "permission:risky|fetch|edit|long"
        case "steps": chat.previewSteps()
        case "auditdemo": chat.previewAudit(); showDecisions(nil) // a few decisions of each kind, then Session ▸ Show Decisions
        case "decisions": showDecisions(nil)
        case "compose": chat.previewComposer(argument)
        case "send": chat.send(argument) // a second message after -initialPrompt, e.g. with a fake CLI: -open "send:/compact"; queued while a turn runs
        case "steer": chat.previewSteer() // steers the first queued message, as its Steer button
        case "newSession": chat.newSession() // as Session ▸ New Conversation, also while a turn runs: archives this one
        case "history": chat.previewHistory() // three made-up earlier conversations, listed by the empty conversation
        case "sessions": // a made-up list as tabs: a split-off session, one on its own branch, a read-only one, two put aside
            chat.previewSessions()
            // And one in another repo, so Agent Sessions has a second project.
            if let other = store.repos.first(where: { $0.id != store.activeRepo?.id }) {
                let used = Date().addingTimeInterval(-30 * 3600)
                // The one from an earlier launch goes first, as the samples above do.
                for old in chat.sessions.records where old.repo == other.id && old.title == "Check the conveyor interlock timings" {
                    chat.sessions.remove(old.id)
                }
                var record = SessionRecord(repo: other.id, created: used, costUSD: 0.31)
                record.noteSent("Check the conveyor interlock timings", at: used)
                chat.sessions.update(record)
            }
        case "sessionsheet": presentNewSession() // the new-session sheet, as ⌘N
        case "splitoff": splitOffSession(nil) // the sheet, split off from the session in front
        case "startsession": // "startsession:<branch>|<message>": starts one as the sheet would; no branch when <branch> is empty
            let bits = argument.split(separator: "|", maxSplits: 1, omittingEmptySubsequences: false).map(String.init)
            guard let repo = store.activeRepo else { break }
            let branch = bits.first.flatMap { $0.isEmpty ? nil : $0 }
            Task { @MainActor in
                let base = repo.branch ?? "HEAD"
                if let problem = await self.startSession(NewSessionModel.Request(
                    repo: repo, parent: nil, message: bits.count > 1 ? bits[1] : "", model: nil, effort: nil, branch: branch.map { ($0, base) })) {
                    NSLog("startsession: %@", problem)
                }
            }
        case "earlier": // "earlier:<file>": the menu at the end of the session tabs (open and put aside) as text; "earlier" opens it
            syncSessionTabs() // the tabs follow the sessions a moment later; an action chained after `sessions` reads them now
            if argument.isEmpty {
                // After the other actions: an open menu holds the main thread until it closes.
                DispatchQueue.main.async { [weak self] in self?.sessionTabs.onMore?(self?.sessionTabs.more ?? NSView()) }
            } else {
                Self.writeMenuReport(sessionsMenu(), to: argument)
            }
        case "tabreport": // "tabreport:<file>[|<seconds>]": the session tabs as text (">" the active one, "tab" or "menu" for where it shows, mark, kind, title, tooltip), after a wait if given
            let parts = argument.split(separator: "|").map(String.init)
            DispatchQueue.main.asyncAfter(deadline: .now() + (parts.count > 1 ? Double(parts[1]) ?? 0 : 0)) { [weak self] in
                self?.writeTabReport(to: parts.first ?? argument)
            }
        case "tabmenu": // "tabmenu:<n>|<file>": the n-th session tab's right-click menu as text (1 is the first tab)
            let bits = argument.split(separator: "|", maxSplits: 1).map(String.init)
            syncSessionTabs()
            guard bits.count == 2, let n = Int(bits[0]), sessionTabs.tabs.indices.contains(n - 1),
                  let menu = sessionTabs.onMenu?(sessionTabs.tabs[n - 1].id) else { break }
            Self.writeMenuReport(menu, to: bits[1])
        case "closetab" where !argument.isEmpty: // "closetab:<n>": the n-th session tab's ✕ (1 is the first tab), as clicked;
            // plain "closetab" is the editor's (its tab in front)
            syncSessionTabs()
            guard let n = Int(argument), sessionTabs.tabs.indices.contains(n - 1) else { break }
            sessionTabs.onClose?(sessionTabs.tabs[n - 1].id)
        case "selecttab": // "selecttab:<n>": clicks the n-th session tab (1 is the first tab)
            syncSessionTabs()
            guard let n = Int(argument), sessionTabs.tabs.indices.contains(n - 1) else { break }
            sessionTabs.onSelect?(sessionTabs.tabs[n - 1].id)
        case "repomenu": writeRepoMenuReport(to: argument) // "repomenu:<file>": the repo menu's items as text (a menu can't be pictured)
        case "reopen": chat.previewReopen(argument) // "reopen:2": the second most recent earlier conversation
        case "readonly": // "readonly:<ref>|<question>"
            guard !argument.isEmpty, let repo = store.selected else { break }
            let bits = argument.split(separator: "|", maxSplits: 1).map(String.init)
            chat.showReadOnly(repo, ref: bits[0], author: nil)
            if bits.count > 1 { chat.send(bits[1]) }
        case "pins":
            pin(Pin(kind: .quote, title: "From CLAUDE.md", value: "Tests never sleep and never read the wall clock."))
            if let repo = store.activeRepo { pin(Pin(kind: .file, title: "README.md", value: repo.url.appendingPathComponent("README.md").path)) }
            pin(Pin(kind: .page, title: "CI run 88213", value: "http://localhost:8000/runs/88213"))
        case "question": chat.previewQuestion() // AskUserQuestion: two questions, one with several answers
        case "plan": chat.previewPlan() // ExitPlanMode: the plan as a row in the conversation, with its buttons
        case "planfirst": chat.composer.planFirst = true; chat.current?.planFirst = true; chat.refresh()
        // Composer controls and Claude's status (MainWindowController+Status.swift).
        case "composer": // "composer:model" or "composer:effort" opens that menu
            if argument == "effort" { chat.composer.showEffortMenu(nil) } else { chat.composer.showModelMenu(nil) }
        case "model": chat.chooseModel(argument.isEmpty ? nil : argument) // "model:claude-sonnet-5-5", as chosen in the menu
        case "effort": chat.chooseEffort(argument.isEmpty ? nil : argument) // "effort:high"
        case "slash": // "slash:/co": typed into the composer, so the command list opens
            chat.composer.text = argument.isEmpty ? "/" : argument
            chat.focusComposer()
        case "usage": // "usage:<context %>,<five-hour %>[,<seven-day %>]", e.g. "usage:38,20" quiet or "usage:86,91" accented
            let numbers = argument.split(separator: ",").compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }
            chat.previewUsage(context: Int(numbers.first ?? 38), fiveHour: numbers.count > 1 ? numbers[1] / 100 : nil, sevenDay: numbers.count > 2 ? numbers[2] / 100 : nil)
        case "attach": // "attach:src/cart.ts:12-14": as Ask Claude from the reader with those lines selected
            attachFromReader("About `\(argument)`: ")
        // The conversation as a document. Start with `-freshConversation YES` so nothing saved is restored.
        case "emptystate": chat.newSession() // the empty conversation: repo, branch, what Claude starts with, suggestions
        case "transcript": chat.previewTranscript(argument) // "transcript:<fixture.jsonl>|<prompt>": a recorded stream, no CLI
        case "expandsteps": chat.previewExpandSteps(argument) // "expandsteps" opens the last steps line; "expandsteps:2" also its second step
        case "scrolltop": chat.previewScrollToTop()
        case "scrollto": chat.previewScroll(to: Double(argument) ?? 0.5) // "scrollto:0.5": halfway down the conversation
        case "longtranscript": chat.previewLongTranscript(argument) // "longtranscript:<fixture.jsonl>|<turns>": a recorded stream, many times
        case "measurescroll": chat.measureScrolling(to: argument) // "measurescroll:<file>": time scrolling top to bottom, written as text
        case "measureopen": chat.measureOpen(to: argument) // "measureopen:<file>": time decoding and first paint of the conversation, as text
        case "find": chat.previewFind(argument) // "find:<text>": the conversation's find bar on that text, its first match selected
        // ⌘G and ⇧⌘G in that find bar, two seconds on, once its search has counted the matches
        case "findnext": DispatchQueue.main.asyncAfter(deadline: .now() + 2) { self.chat.selector.perform(.nextMatch) }
        case "findprevious": DispatchQueue.main.asyncAfter(deadline: .now() + 2) { self.chat.selector.perform(.previousMatch) }
        case "findreport": // "findreport:<file>[|<seconds>]": the find bar's state as text, three seconds on (or as many as given)
            let parts = argument.split(separator: "|").map(String.init)
            let delay = parts.count > 1 ? Double(parts[1]) ?? 3 : 3
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { try? self.chat.selector.report.write(toFile: parts.first ?? argument, atomically: true, encoding: .utf8) }
        case "selectacross": chat.previewSelectAcross(argument) // "selectacross:<from>|<to>": a selection from one text to another, across rows
        case "selectall": chat.previewSelectAll() // Select All in the conversation
        case "copyselection": chat.writeSelection(to: argument) // "copyselection:<file>": what Copy would give, written to the file
        case "fulltranscript": chat.openFullTranscript() // the whole conversation, every step's input and output, in the reader
        // Turn review and undo. With the fake CLI and scripts/fixtures/stream/turn-review.jsonl the turn really edits
        // the fixture repo; these wait (up to 20 s) for the turn's record before acting.
        case "reviewpreview": chat.previewReviewBlock() // a finished turn with a review block and several flags, no CLI
        case "review": // "review:turn|uncommitted|branch": the review document of the latest turn in that scope
            let scope = ReviewScope(rawValue: argument) ?? .turn
            whenTurnRecorded(allowNone: scope != .turn) { [weak self] in self?.openReview(self?.chat.latestRecord, scope: scope) }
        case "reviewby": // "reviewby:file|purpose": the review in front file by file or as a story (-reviewStoryFixture for no model)
            whenTurnRecorded(allowNone: true) {
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in self?.reader.setReviewByPurpose(argument != "file") }
            }
        case "reviewunfold": // "reviewunfold:chapter-1" or "reviewunfold:routine": opens a folded group of the story
            whenTurnRecorded(allowNone: true) {
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in self?.reader.followReview(.unfold(argument)) }
            }
        case "undo": // "undo": Undo turn as clicked (dry run, then the confirmation); "undo:yes" also confirms
            whenTurnRecorded { [weak self] in self?.chat.undoLastTurn(confirm: argument != "yes") }
        case "reviewcomment": // "reviewcomment:src/cart.ts:2|Keep the old name": a comment on that line of the review
            let bits = argument.split(separator: "|", maxSplits: 1).map(String.init)
            guard bits.count == 2, let colon = bits[0].lastIndex(of: ":"), let line = Int(bits[0][bits[0].index(after: colon)...]) else { break }
            let path = String(bits[0][..<colon])
            // After the turn, once the review (opened by an earlier `review:` action) has loaded.
            whenTurnRecorded(allowNone: true) {
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
                    if self?.reader.addComment(path: path, line: line, text: bits[1]) != true { NSLog("initd: no review line %@", bits[0]) }
                }
            }
        case "reverthunk": // "reverthunk:0" asks to revert the first hunk of the review in front; "reverthunk:0|yes" reverts it
            let bits = argument.split(separator: "|").map(String.init)
            whenTurnRecorded(allowNone: true) {
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
                    self?.reader.revertHunk(Int(bits.first ?? "") ?? 0, confirm: bits.last != "yes")
                }
            }
        case "reviewsend": // Send to Claude on the review's comments, a moment after `reviewcomment` added them
            whenTurnRecorded(allowNone: true) {
                DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in self?.reader.sendComments() }
            }
        case "allowonce": // allows the next permission request in front, as Allow on its card would (for a real test turn)
            allowWhenAsked(tries: 120)
        case "answerask": // "answerask:yes|2": once a permission waits in front, answers it as its row's button would (yes, always or no), that many seconds on
            let parts = argument.split(separator: "|").map(String.init)
            let button: ChatViewController.AskButton = parts.first == "no" ? .no : parts.first == "always" ? .always : .yes
            answerWhenAsked(button, after: parts.count > 1 ? Double(parts[1]) ?? 0 : 0, tries: 120)
        case "openask": chat.previewOpenAsk() // opens the latest answered permission back to its preview
        // "answerquery:1,3,send|2": once a question or plan waits in front, that many seconds on, does each step as the
        // keys and buttons would: a number picks, "other=<text>" types into the focused question's Other, "send",
        // "skip", "approve", "keep=<notes>", "words=<text>" (a message from the composer)
        case "answerquery":
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            chat.previewAnswerQuery(parts.first?.split(separator: ",").map(String.init) ?? [], after: parts.count > 1 ? Double(parts[1]) ?? 0 : 0)
        case "openquery": chat.previewOpenAsk(query: true) // opens the latest answered question or plan back to what it asked
        case "undomenu": // the menu bar cannot be pictured: say whether Session ▸ Undo Last Turn is enabled now
            whenTurnRecorded { [weak self] in
                guard let self else { return }
                let item = NSMenuItem(title: "Undo Last Turn", action: #selector(self.undoLastTurn(_:)), keyEquivalent: "")
                self.chat.appendNote("Session ▸ Undo Last Turn is " + (self.validateMenuItem(item) ? "enabled" : "disabled") + ".")
            }
        default: return false
        }
        return true
    }

    /// Runs `action` once the conversation in front has a turn record and no turn running, checking every half
    /// second for up to 20 seconds. `allowNone` runs it anyway at the end (for scopes that need no turn).
    private func allowWhenAsked(tries: Int) {
        if let pending = chat.current?.pendingAnswer, pending.kind == .permission {
            chat.perform(.allow(rules: []))
            return
        }
        guard tries > 0 else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.allowWhenAsked(tries: tries - 1) }
    }

    private func answerWhenAsked(_ button: ChatViewController.AskButton, after delay: Double, tries: Int) {
        if chat.current?.pendingAnswer?.isPermission == true {
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in self?.chat.answerWaitingPermission(button) }
            return
        }
        guard tries > 0 else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.answerWhenAsked(button, after: delay, tries: tries - 1) }
    }

    private func whenTurnRecorded(allowNone: Bool = false, tries: Int = 120, _ action: @escaping () -> Void) {
        let ready = chat.latestRecord != nil && chat.current?.isRunning == false
        if ready || tries == 0 {
            if ready || allowNone { action() } else { NSLog("initd: no turn record to act on") }
            return
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.whenTurnRecorded(allowNone: allowNone, tries: tries - 1, action) }
    }
}
