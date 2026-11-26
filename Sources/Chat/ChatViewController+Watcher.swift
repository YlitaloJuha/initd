import AppKit

/// The model watcher's settings, read where they are needed so a change applies at the next turn.
enum WatcherSettings {
    static var enabled: Bool { UserDefaults.standard.bool(forKey: Settings.watcher) }
    static var autoCompact: Bool { UserDefaults.standard.bool(forKey: Settings.watcherAutoCompact) }
    static var contextTokens: Int {
        let value = UserDefaults.standard.integer(forKey: Settings.watcherContextTokens)
        return value > 0 ? value : DriftLimits.contextTokens
    }
    /// Stored as one comma-separated string, so Settings can observe it with `@AppStorage`.
    static var muted: Set<DriftSignal.Kind> { parse(UserDefaults.standard.string(forKey: Settings.watcherMuted) ?? "") }

    static func parse(_ stored: String) -> Set<DriftSignal.Kind> {
        Set(stored.split(separator: ",").compactMap { DriftSignal.Kind(rawValue: String($0)) })
    }

    static func setMuted(_ kind: DriftSignal.Kind, _ muted: Bool) {
        var kinds = self.muted
        if muted { kinds.insert(kind) } else { kinds.remove(kind) }
        UserDefaults.standard.set(kinds.map(\.rawValue).sorted().joined(separator: ","), forKey: Settings.watcherMuted)
    }
}

/// The model watcher on the conversation's side: every event and every user action goes into the conversation's
/// `DriftWatch`; at the end of each turn its reading goes to the `DriftLadder`, whose effects are carried out here
/// (ask the judge, send the focused compact, count again). The judge is a separate one-shot process: nothing it reads
/// or writes reaches the watched session. Logic lives in Sources/Core (DriftWatch, DriftJudge, DriftLadder).
extension ChatViewController {
    // MARK: Feeding

    /// Called after `+Stream` has handled each event.
    func observeWatcher(_ event: StreamEvent, in conversation: Conversation) {
        conversation.watch.observe(event)
        switch event {
        case .compacted:
            if case .compacting(_, _, true) = conversation.ladder.stage {
                apply(conversation.ladder.compacted(), in: conversation)
                watcherChanged(conversation)
            }
        case .conversationReset:
            conversation.ladder.reset()
            conversation.verdict = nil
            watcherChanged(conversation)
        case .turnDone(let result):
            if let command = result.localCommand {
                // The compaction line comes before the result; a compact that ends while the ladder still waits for
                // it failed or found nothing to compact.
                if command == "compact", case .compacting(_, _, true) = conversation.ladder.stage {
                    conversation.ladder.compactFailed()
                    watcherChanged(conversation)
                }
                return
            }
            if conversation.awaitingHandoff {
                finishHandoff(result, in: conversation)
                return
            }
            let reading = conversation.watch.reading(contextThreshold: WatcherSettings.contextTokens, muted: WatcherSettings.muted)
            apply(conversation.ladder.turnEnded(reading, enabled: WatcherSettings.enabled, autoCompact: WatcherSettings.autoCompact), in: conversation)
            WatcherLog.write("turn \(conversation.watch.turns.last?.number ?? 0): " + (reading.reasons.isEmpty ? "no signals" : reading.reasons.joined(separator: "; "))
                + " → \(conversation.ladder.stage)")
            watcherChanged(conversation)
        default:
            break
        }
    }

    /// A message the user sent (before it goes).
    func watcherUserMessage(_ text: String, in conversation: Conversation) {
        if conversation.watch.goal == nil, case .prompt(let first, _)? = conversation.transcript.entries.first(where: { $0.kind == .prompt }) {
            conversation.watch.seedGoal(first)
        }
        conversation.watch.userMessage(text)
    }

    // MARK: Effects

    private func apply(_ effects: [DriftLadder.Effect], in conversation: Conversation) {
        for effect in effects {
            switch effect {
            case .runJudge(let reading): runJudge(reading, in: conversation)
            case .sendCompact: sendCompactIfIdle(conversation)
            case .resetSignals: conversation.watch.resetSignals()
            }
        }
    }

    /// The compact goes only into an idle conversation in front; otherwise it waits for the end of the turn running
    /// or for the conversation to come to the front (`refreshWatcher`).
    private func sendCompactIfIdle(_ conversation: Conversation) {
        guard case .compacting(_, let verdict, false) = conversation.ladder.stage, let command = verdict.compactCommand,
              conversation === current, !conversation.isRunning, conversation.pendingAnswer == nil else { return }
        conversation.ladder.compactSent()
        WatcherLog.write("sent: " + command)
        DispatchQueue.main.async { [weak self] in self?.send(command) }
    }

    private func runJudge(_ reading: DriftReading, in conversation: Conversation) {
        let digest = DriftDigest.build(conversation.watch, reading: reading)
        let request = DriftJudge.request(digest: digest)
        WatcherLog.write("judge asked (\(digest.count) characters)\n--- digest\n" + digest + "\n---")
        WatcherLog.writeArguments(request)
        Task { @MainActor [weak self, weak conversation] in
            let result = await Self.ask(request)
            guard let self, let conversation else { return }
            switch result {
            case .success(let reply):
                if let verdict = DriftJudge.verdict(reply.object, digest: digest, costUSD: reply.costUSD) {
                    conversation.verdict = verdict
                    WatcherLog.write("verdict: degrading=\(verdict.degrading) kind=\(verdict.kind.rawValue) compactHelps=\(verdict.compactHelps) cost=\(reply.costUSD.map { String(format: "%.4f", $0) } ?? "?") evidence=\(verdict.evidence) keep=\(verdict.keep) summary=\(verdict.summary)")
                    self.apply(conversation.ladder.judged(verdict, autoCompact: WatcherSettings.autoCompact), in: conversation)
                } else {
                    WatcherLog.write("verdict unreadable: \(reply.object)")
                    conversation.ladder.judgeFailed("The check's answer could not be read.")
                }
            case .failure(let failure):
                WatcherLog.write("judge failed: \(failure)")
                conversation.ladder.judgeFailed(Self.words(failure))
            }
            self.watcherChanged(conversation)
        }
    }

    /// The real call, or with `-fakeJudge <file>` (Debug) a recorded CLI result read through the same parser, so
    /// screenshots and the fake CLI never call a model.
    private static func ask(_ request: OneShotRequest) async -> Result<OneShot.Reply, OneShot.Failure> {
        #if DEBUG
        if let path = UserDefaults.standard.string(forKey: "fakeJudge"), !path.isEmpty {
            try? await Task.sleep(nanoseconds: 1_500_000_000)
            guard let data = FileManager.default.contents(atPath: path) else { return .failure(.couldNotRun("No fake judge at \(path)")) }
            return OneShot.parse(data)
        }
        #endif
        return await OneShotRunner.run(request)
    }

    private static func words(_ failure: OneShot.Failure) -> String {
        switch failure {
        case .timedOut: return "The check took too long."
        case .couldNotRun(let why): return "The check could not run: \(why)"
        case .failed(let why): return "The check failed: \(why)"
        case .unreadable, .noStructuredOutput: return "The check's answer could not be read."
        }
    }

    /// Something the watcher shows changed: the card here, the status bar and Glim through the window.
    func watcherChanged(_ conversation: Conversation) {
        if conversation === current { refresh() }
        onActivity?()
    }

    // MARK: The card

    /// What the card above the composer shows, if anything: only with the watcher on, between turns, and never over
    /// a question Claude is waiting on.
    func driftCardContent(for conversation: Conversation) -> DriftCardContent? {
        guard WatcherSettings.enabled, !conversation.isRunning, conversation.pendingAnswer == nil else { return nil }
        let effort = conversation.chosenEffort
        switch conversation.ladder.stage {
        case .offerCompact(let reading, let verdict):
            return DriftCardContent(kind: .compact, reasons: reading.reasons, verdict: verdict, suggestions: [],
                                    signalKinds: reading.signals.map(\.kind), costLine: conversation.ladder.costLine)
        case .suggesting(let reading, let verdict):
            let canUndo = canUndoLastTurn && conversation.watch.latestTurnShowsSignals
            return DriftCardContent(kind: .suggestions(afterCompact: conversation.ladder.compacts > 0), reasons: reading.reasons, verdict: verdict,
                                    suggestions: DriftSuggestion.list(kind: verdict?.kind, canUndoLastTurn: canUndo, effort: effort),
                                    signalKinds: reading.signals.map(\.kind), costLine: conversation.ladder.costLine)
        default:
            return nil
        }
    }

    /// Called from `refresh`: the card, and a compact that waited for this conversation to be idle in front.
    func refreshWatcher() {
        guard let conversation = current else {
            driftCard.show(nil)
            return
        }
        if WatcherSettings.enabled { sendCompactIfIdle(conversation) }
        let wasHidden = driftCard.isHidden
        driftCard.show(driftCardContent(for: conversation))
        // The card takes room from the transcript: keep the turn it is about in view.
        if wasHidden, !driftCard.isHidden { scrollToEndSoon(conversation) }
    }

    func performDrift(_ action: DriftCardAction) {
        guard let conversation = current else { return }
        switch action {
        case .compact:
            apply(conversation.ladder.acceptCompact(), in: conversation)
        case .dismiss:
            conversation.ladder.dismiss()
        case .mute(let kind):
            WatcherSettings.setMuted(kind, true)
            conversation.ladder.dismiss()
            appendNote("The watcher no longer counts “\(kind.title.lowercased())”. Settings ▸ Model watcher can bring it back.")
        case .suggestion(let suggestion):
            conversation.ladder.dismiss()
            perform(suggestion, in: conversation)
        }
        watcherChanged(conversation)
    }

    private func perform(_ suggestion: DriftSuggestion, in conversation: Conversation) {
        switch suggestion {
        case .startFresh:
            conversation.awaitingHandoff = true
            send(DriftSuggestion.handoffRequest)
        case .splitTask:
            composer.text = DriftSuggestion.splitRequest
            focusComposer()
        case .undoLastTurn:
            undoLastTurn()
        case .raiseEffort(let level):
            chooseEffort(level)
            appendNote("Effort is now \(level) for this conversation.")
        }
    }

    /// The handoff turn ended: a new session for the same repo, with the handoff in the composer to read and send.
    private func finishHandoff(_ result: TurnResult, in conversation: Conversation) {
        conversation.awaitingHandoff = false
        guard !result.isError, let text = result.text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else {
            appendNote("Claude did not write a handoff, so the session was left as it is.", to: conversation)
            return
        }
        guard conversation === current else {
            appendNote("The handoff is above. Open this conversation and choose New Session to start fresh with it.", to: conversation)
            return
        }
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.newSession()
            self.composer.text = DriftSuggestion.freshStart(text)
            self.focusComposer()
        }
    }

    // MARK: Previews

    /// For launch actions: the conversation in front in one of the watcher's states, without a model.
    /// "compact", "suggest", "judging" or "signals".
    func previewDrift(_ state: String) {
        guard let conversation = current else { return }
        previewSteps()
        var watch = DriftWatch()
        watch.userMessage("Fix the rounding bug in the cart total")
        conversation.watch = watch
        let reading = DriftReading(signals: [
            DriftSignal(kind: .rereads, count: 6, subject: "cart.ts", trips: true),
            DriftSignal(kind: .repeatedFailure, count: 3, subject: "npm test", trips: true),
        ], contextTokens: 820_000, contextWindow: 1_000_000)
        let verdict = DriftVerdict(degrading: true, kind: .looping, evidence: ["Read: cart.ts ×6"], compactHelps: true,
                                   keep: ["Goal: line totals round half-even, per line", "Decision: keep the public API of Cart",
                                          "Open: the tax test still fails on 0.005"],
                                   summary: "Claude keeps re-reading cart.ts and re-running the same failing test without changing anything.",
                                   costUSD: 0.04)
        var ladder = DriftLadder()
        _ = ladder.turnEnded(reading, enabled: true, autoCompact: false)
        switch state {
        case "judging":
            break
        case "signals":
            ladder.judgeFailed("The check took too long.")
        case "suggest":
            _ = ladder.judged(verdict, autoCompact: false)
            _ = ladder.acceptCompact()
            ladder.compactSent()
            _ = ladder.compacted()
            _ = ladder.turnEnded(reading, enabled: true, autoCompact: false)
        default:
            _ = ladder.judged(verdict, autoCompact: false)
        }
        conversation.ladder = ladder
        conversation.verdict = verdict
        watcherChanged(conversation)
    }

    /// For launch actions: once the card offers the compact, accept it as the button would.
    func acceptDriftCompactWhenOffered(tries: Int = 120) {
        if let conversation = current, case .offerCompact = conversation.ladder.stage, !conversation.isRunning {
            performDrift(.compact)
            return
        }
        guard tries > 0 else { return NSLog("initd: no compact was offered") }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.acceptDriftCompactWhenOffered(tries: tries - 1) }
    }

    /// For launch actions: sends `text` once the watcher's compact is done and the conversation is idle.
    func sendAfterDriftCompact(_ text: String, tries: Int = 120) {
        if let conversation = current, case .observing = conversation.ladder.stage, !conversation.isRunning {
            send(text)
            return
        }
        guard tries > 0 else { return NSLog("initd: the compact did not finish") }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.sendAfterDriftCompact(text, tries: tries - 1) }
    }

    /// For launch actions: once the card suggests, chooses the suggestion with this title, as its button would.
    func chooseDriftSuggestionWhenOffered(_ title: String, tries: Int = 120) {
        if let conversation = current, !conversation.isRunning,
           let suggestion = driftCardContent(for: conversation)?.suggestions.first(where: { $0.title == title }) {
            performDrift(.suggestion(suggestion))
            return
        }
        guard tries > 0 else { return NSLog("initd: no suggestion %@", title) }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in self?.chooseDriftSuggestionWhenOffered(title, tries: tries - 1) }
    }

    /// What the watcher holds for the conversation in front, as text (`driftreport:<file>`).
    func driftReport() -> String {
        guard let conversation = current else { return "no conversation\n" }
        let reading = conversation.watch.reading(contextThreshold: WatcherSettings.contextTokens, muted: WatcherSettings.muted)
        var lines = [
            "watcher on: \(WatcherSettings.enabled)",
            "stage: \(conversation.ladder.stage)",
            "shows drifting: \(conversation.ladder.showsDrifting && WatcherSettings.enabled)",
            "status text: \(conversation.ladder.statusText ?? "-")",
            "card: " + (driftCardContent(for: conversation).map { "\($0.kind)" } ?? "none"),
            "signals counted now: " + (reading.reasons.isEmpty ? "none" : reading.reasons.joined(separator: "; ")),
            "triggers now: \(reading.triggers)",
            conversation.ladder.costLine,
            "turns watched: \(conversation.watch.turns.count)",
        ]
        if let verdict = conversation.verdict { lines.append("verdict: \(verdict.kind.rawValue) · \(verdict.summary)") }
        return lines.joined(separator: "\n") + "\n"
    }
}

/// `-watcherLog <file>`: what the watcher did, one entry per line, with the judge's digest and arguments, so a run
/// can be checked afterwards and the same call repeated by hand.
enum WatcherLog {
    private static let path = UserDefaults.standard.string(forKey: "watcherLog")

    static func write(_ text: String) {
        guard let path else { return }
        let line = ISO8601DateFormatter().string(from: Date()) + " " + text + "\n"
        if let handle = FileHandle(forWritingAtPath: path) {
            handle.seekToEndOfFile()
            handle.write(Data(line.utf8))
            try? handle.close()
        } else {
            try? line.write(toFile: path, atomically: true, encoding: .utf8)
        }
    }

    static func writeArguments(_ request: OneShotRequest) {
        guard path != nil, let data = try? JSONSerialization.data(withJSONObject: ["arguments": request.arguments, "stdin": request.prompt]),
              let text = String(data: data, encoding: .utf8) else { return }
        write("call: " + text)
    }
}
