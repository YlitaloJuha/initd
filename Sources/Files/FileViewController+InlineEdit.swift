import AppKit

/// One Edit with Claude on lines of the file in front: which lines, what was asked, the call under way and the
/// proposal on screen. The lines are fixed while it lasts (the text is read-only), so the proposal always applies to
/// exactly the lines it was made for.
final class InlineEditSession {
    let buffer: EditBuffer
    let path: String
    let language: String?
    let target: Range<Int>
    let original: [String]
    let bar: InlineEditBar
    /// What was asked last, and the answers before it that it refines: Retry asks it again.
    var instruction = ""
    var earlier: [InlineEdit.Attempt] = []
    var proposal: InlineProposal?
    var task: Task<Void, Never>?

    init(buffer: EditBuffer, path: String, language: String?, target: Range<Int>, original: [String], bar: InlineEditBar) {
        self.buffer = buffer
        self.path = path
        self.language = language
        self.target = target
        self.original = original
        self.bar = bar
    }
}

extension Settings {
    /// `-inlineEditFixture <file.json>`: a recorded answer (`{"replacement": "…"}`) instead of the model, for screenshots.
    static let inlineEditFixture = "inlineEditFixture"
}

/// Edit with Claude (⌘I) in a file tab: the bar above the lines, the call, the proposal drawn in place (removed
/// lines struck on a red band, new lines on a green band in the room below them) and Accept as one undo step of the
/// file's unsaved text. The rules and the call are `InlineEdit` and `InlineProposal` in `Sources/Core`.
extension FileViewController {
    private static let barZone = "inline-edit-bar"
    private static let addedZone = "inline-edit-added-"
    /// How strongly the proposal's lines are tinted: as the diff views tint changed lines.
    private static let band: CGFloat = 0.13

    /// Edit with Claude can start: a file's own text is in front, being edited, with no edit under way.
    var canInlineEdit: Bool { buffer != nil && isCode && textView.isEditable && inlineEdit == nil }

    /// True while Edit with Claude has its bar up in this document.
    var isInlineEditing: Bool { inlineEdit != nil }

    /// Starts an edit of the selected lines (the caret's line when nothing is selected): the bar goes in above them.
    /// `path` is the file as the model sees it, relative to its repo.
    func startInlineEdit(path: String, language: String?) {
        guard canInlineEdit, let buffer, let storage = textView.textStorage else { return }
        let lines = VersionLines.split(storage.string)
        let target = InlineEdit.target(in: storage.string, selection: textView.selectedRange())
        let bar = InlineEditBar(inset: textView.textContainerInset.width + (textView.textContainer?.lineFragmentPadding ?? 0))
        bar.document = textView
        let session = InlineEditSession(buffer: buffer, path: path, language: language, target: target, original: Array(lines[target]), bar: bar)
        inlineEdit = session
        bar.onSubmit = { [weak self] text in self?.askInlineEdit(text) }
        bar.onAccept = { [weak self] in self?.acceptInlineEdit() }
        bar.onEscape = { [weak self] in self?.escapeInlineEdit() }
        bar.onRetry = { [weak self] in self?.retryInlineEdit() }
        textView.breakUndoCoalescing()
        textView.isEditable = false
        textView.keepingSidewaysPlace {
            zones.set(TextZones.Zone(id: Self.barZone, afterLine: target.lowerBound - 1, view: bar, height: InlineEditBar.zoneHeight, pinned: true))
        }
        bar.focus()
        revealInlineEdit()
    }

    /// Sends the instruction: the first one, or a follow-up to the proposal on screen.
    func askInlineEdit(_ text: String) {
        guard let session = inlineEdit else { return }
        if let proposal = session.proposal, !proposal.isUnchanged {
            session.earlier.append(InlineEdit.Attempt(instruction: session.instruction, replacement: proposal.replacement))
        }
        session.instruction = text
        call(session)
    }

    /// Asks the last instruction again.
    func retryInlineEdit() {
        guard let session = inlineEdit, !session.instruction.isEmpty else { return }
        call(session)
    }

    private func call(_ session: InlineEditSession) {
        session.task?.cancel()
        clearProposal(session)
        let lines = VersionLines.split(session.buffer.storage.string)
        guard let request = InlineEdit.request(path: session.path, language: session.language, lines: lines, target: session.target,
                                               instruction: session.instruction, earlier: session.earlier) else {
            session.bar.set(.failed("These lines are too long to send."))
            return
        }
        session.bar.set(.working(session.instruction))
        // The selection would cover the proposal's bands: the caret goes to the first line instead.
        let firstLine = Self.start(ofLine: session.target.lowerBound + 1, in: textView.string as NSString)
        textView.setSelectedRange(NSRange(location: firstLine, length: 0))
        let target = session.target
        let neighbours = Array(lines[max(0, target.lowerBound - 2)..<min(lines.count, target.upperBound + 2)]).filter { !$0.isEmpty }
        let endsText = target.upperBound == lines.count
        session.task = Task { @MainActor [weak self, weak session] in
            let answer = await Self.answer(request)
            guard !Task.isCancelled, let self, let session, self.inlineEdit === session else { return }
            switch answer {
            case .success(let object):
                guard let replacement = InlineEdit.replacement(object, original: session.original, neighbours: neighbours, endsText: endsText) else {
                    session.bar.set(.failed("Claude's answer had no lines in it."))
                    return
                }
                self.show(InlineProposal(target: target, original: session.original, replacement: replacement), in: session)
            case .failure(let failure):
                session.bar.set(.failed(Self.words(failure)))
            }
            session.bar.focus()
        }
    }

    /// The model's answer, or the recorded one when `-inlineEditFixture` names a file.
    private static func answer(_ request: OneShotRequest) async -> Result<[String: Any], OneShot.Failure> {
        if let fixture = UserDefaults.standard.string(forKey: Settings.inlineEditFixture) {
            // Long enough to see Glim at work; `-inlineEditFixtureDelay <seconds>` holds it there for a screenshot.
            let delay = UserDefaults.standard.object(forKey: "inlineEditFixtureDelay") == nil ? 1.2 : UserDefaults.standard.double(forKey: "inlineEditFixtureDelay")
            try? await Task.sleep(nanoseconds: UInt64(max(0, delay) * 1_000_000_000))
            guard let data = FileManager.default.contents(atPath: fixture),
                  let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return .failure(.unreadable) }
            return .success(object)
        }
        return await OneShotRunner.runNow(request).map(\.object)
    }

    private static func words(_ failure: OneShot.Failure) -> String {
        switch failure {
        case .timedOut: return "Claude took too long. Retry?"
        case .couldNotRun: return "Couldn't start Claude Code."
        case .cancelled: return "Stopped."
        case .failed, .unreadable, .noStructuredOutput: return "Couldn't get an edit back. Retry?"
        }
    }

    // MARK: The proposal

    private func show(_ proposal: InlineProposal, in session: InlineEditSession) {
        session.proposal = proposal
        guard let storage = textView.textStorage, let manager = textView.layoutManager as? BlockLayoutManager else { return }
        let text = storage.string as NSString
        var bands: [(range: NSRange, color: NSColor)] = []
        for line in proposal.removedLines {
            let start = Self.start(ofLine: line + 1, in: text)
            guard start < text.length else { continue }
            var end = 0, contentsEnd = 0
            text.getLineStart(nil, end: &end, contentsEnd: &contentsEnd, for: NSRange(location: start, length: 0))
            bands.append((NSRange(location: start, length: end - start), Theme.removed.withAlphaComponent(Self.band)))
            if contentsEnd > start {
                manager.addTemporaryAttributes([.strikethroughStyle: NSUnderlineStyle.single.rawValue, .strikethroughColor: Theme.removed],
                                               forCharacterRange: NSRange(location: start, length: contentsEnd - start))
            }
        }
        manager.overlayBands = bands
        let inset = textView.textContainerInset.width + (textView.textContainer?.lineFragmentPadding ?? 0)
        let name = (session.buffer.path as NSString).lastPathComponent
        let wraps = textView.textContainer?.widthTracksTextView ?? false
        for (index, insertion) in proposal.insertions.enumerated() {
            let view = ZoneCodeView(lines: insertion.lines, fileName: name, band: Theme.added.withAlphaComponent(Self.band), inset: inset, wraps: wraps)
            view.setAccessibilityLabel(insertion.lines.count == 1 ? "1 proposed line" : "\(insertion.lines.count) proposed lines")
            textView.keepingSidewaysPlace {
                zones.set(TextZones.Zone(id: Self.addedZone + "\(index)", afterLine: insertion.afterLine, view: view, height: 0, pinned: false))
            }
        }
        session.bar.set(.proposed(summary: proposal.summary))
        revealInlineEdit()
    }

    private func clearProposal(_ session: InlineEditSession) {
        session.proposal = nil
        for zone in zones.zones where zone.id.hasPrefix(Self.addedZone) { zones.remove(zone.id) }
        guard let manager = textView.layoutManager as? BlockLayoutManager, let length = textView.textStorage?.length else { return }
        manager.overlayBands = []
        let all = NSRange(location: 0, length: length)
        manager.removeTemporaryAttribute(.strikethroughStyle, forCharacterRange: all)
        manager.removeTemporaryAttribute(.strikethroughColor, forCharacterRange: all)
    }

    /// Accept: the proposed lines replace the old ones as one undo step. The file stays unsaved until saved.
    func acceptInlineEdit() {
        guard let session = inlineEdit, let proposal = session.proposal, let storage = textView.textStorage, storage === session.buffer.storage else { return }
        let lines = VersionLines.split(storage.string)
        // The lines are held while the bar is up; should they have changed anyway (an undo), nothing is put in blind.
        guard proposal.target.upperBound <= lines.count, Array(lines[proposal.target]) == proposal.original else {
            session.bar.set(.failed("These lines changed. Ask again."))
            return
        }
        let edit = proposal.edit(in: lines)
        endInlineEdit()
        guard !proposal.isUnchanged else { return }
        textView.breakUndoCoalescing()
        guard textView.shouldChangeText(in: edit.range, replacementString: edit.replacement) else { return }
        storage.replaceCharacters(in: edit.range, with: edit.replacement)
        textView.didChangeText()
        textView.breakUndoCoalescing()
        textView.undoManager?.setActionName("Edit with Claude")
        // The caret at the end of the last new line, not on the line after it.
        let end = edit.range.location + (edit.replacement as NSString).length - (edit.replacement.hasSuffix("\n") ? 1 : 0)
        textView.setSelectedRange(NSRange(location: min(max(end, 0), storage.length), length: 0))
        textView.scrollRangeToVisible(textView.selectedRange())
    }

    /// Esc: stops the call under way (the instruction stays to edit), or rejects the proposal, or closes the bar.
    func escapeInlineEdit() {
        guard let session = inlineEdit else { return }
        if session.task != nil, case .working = session.bar.state {
            session.task?.cancel()
            session.task = nil
            session.bar.set(.asking)
            session.bar.input.field.stringValue = session.instruction
            session.bar.focus()
            return
        }
        endInlineEdit()
    }

    /// Takes the bar, the proposal and the read-only hold away, and gives the keyboard back to the code (`focus`; not
    /// when another document is about to be shown).
    func endInlineEdit(focus: Bool = true) {
        guard let session = inlineEdit else { return }
        session.task?.cancel()
        clearProposal(session)
        zones.remove(Self.barZone)
        inlineEdit = nil
        textView.isEditable = buffer != nil
        if focus { view.window?.makeFirstResponder(textView) }
    }

    /// Keys in the code while the bar is up: Esc and Tab act on the edit, as in the bar.
    func inlineEditCommand(_ selector: Selector) -> Bool {
        guard let session = inlineEdit else { return false }
        switch selector {
        case #selector(NSResponder.cancelOperation(_:)), #selector(NSTextView.complete(_:)):
            escapeInlineEdit()
            return true
        case #selector(NSResponder.insertTab(_:)):
            guard session.proposal != nil else { return false }
            acceptInlineEdit()
            return true
        default:
            return false
        }
    }

    /// Scrolls so the bar and the proposal below it are in view.
    private func revealInlineEdit() {
        DispatchQueue.main.async { [weak self] in
            guard let self, let session = self.inlineEdit else { return }
            self.zones.place()
            var rect = session.bar.frame
            for zone in self.zones.zones where zone.id.hasPrefix(Self.addedZone) { rect = rect.union(zone.view.frame) }
            // Up or down only: the code keeps its place sideways.
            let visible = self.textView.visibleRect
            guard !rect.isEmpty else { return }
            self.textView.keepingSidewaysPlace {
                _ = self.textView.scrollToVisible(NSRect(x: visible.minX, y: rect.minY - Space.xl, width: visible.width, height: rect.height + Space.xl * 2))
            }
        }
    }

    /// For launch actions: what the edit shows, as text.
    var inlineEditReport: String {
        guard let session = inlineEdit else { return "no edit" }
        var lines = ["target: lines \(session.target.lowerBound + 1)-\(session.target.upperBound)", "state: \(session.bar.state)", "instruction: \(session.instruction)"]
        if let proposal = session.proposal {
            lines.append("removed: \(proposal.removedLines.map { $0 + 1 })")
            lines.append("insertions: " + proposal.insertions.map { "after \($0.afterLine + 1): \($0.lines.joined(separator: " | "))" }.joined(separator: "; "))
        }
        return lines.joined(separator: "\n")
    }
}
