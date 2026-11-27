import AppKit

/// The conversation as a document: entries in `conversation.transcript`, rendered into its text storage.
/// Every change goes through here, so the text and the entries never disagree. Each entry's text carries its index
/// (`.transcriptEntry`), which is how an entry is found again to be redrawn (a steps line growing, a reply streaming).
extension ChatViewController {
    // MARK: Adding and redrawing

    /// Adds an entry at the end and shows it.
    @discardableResult
    func add(_ entry: TranscriptEntry, to conversation: Conversation, forceScroll: Bool = false) -> Int {
        let index = conversation.transcript.append(entry)
        insertRendered(index, in: conversation, forceScroll: forceScroll)
        return index
    }

    /// Draws an entry that was just appended to the transcript.
    func insertRendered(_ index: Int, in conversation: Conversation, forceScroll: Bool = false) {
        let text = rendered(index, in: conversation)
        insertText(text, at: conversation.storage.length, in: conversation, forceScroll: forceScroll)
    }

    /// Draws an entry again in place, after it changed.
    func redraw(_ index: Int, in conversation: Conversation) {
        guard let range = range(of: index, in: conversation.storage) else {
            insertRendered(index, in: conversation)
            return
        }
        let visible = conversation === current
        let pinned = visible && isScrolledToEnd
        conversation.storage.replaceCharacters(in: range, with: rendered(index, in: conversation))
        repaint(conversation)
        if pinned { textView.scrollToEndOfDocument(nil) }
    }

    /// The text view redraws only the lines that changed, across the text column; prompt fills reach past the
    /// column, so redraw the full width of what is in view.
    func repaint(_ conversation: Conversation) {
        guard conversation === current else { return }
        textView.setNeedsDisplay(textView.visibleRect)
    }

    /// Renders every entry again: after a restore, or when the look changed.
    func renderAll(_ conversation: Conversation) {
        let text = NSMutableAttributedString()
        for index in conversation.transcript.entries.indices { text.append(rendered(index, in: conversation)) }
        conversation.storage.setAttributedString(text)
    }

    private func rendered(_ index: Int, in conversation: Conversation) -> NSAttributedString {
        let transcript = conversation.transcript
        guard let entry = transcript.entry(index) else { return NSAttributedString() }
        var context = TranscriptRenderer.Context(
            root: conversation.target.workingCopy,
            expanded: transcript.expanded,
            openSteps: transcript.openSteps,
            settled: transcript.openReply == index ? transcript.replySettled : nil
        )
        if case .review(let record) = entry { context.undo = undoAvailability(record, at: index, in: conversation) }
        return TranscriptRenderer.render(entry, index: index, previous: transcript.entry(index - 1)?.kind, context: context)
    }

    private func insertText(_ text: NSAttributedString, at location: Int, in conversation: Conversation, forceScroll: Bool) {
        let visible = conversation === current
        let pinned = visible && (forceScroll || isScrolledToEnd)
        conversation.storage.insert(text, at: location)
        repaint(conversation)
        if visible { updateEmptyState() }
        if pinned { textView.scrollToEndOfDocument(nil) }
    }

    /// Where an entry's text is now. Entries near the end are found quickly: the search walks back from the end.
    func range(of index: Int, in storage: NSTextStorage) -> NSRange? {
        var location = storage.length - 1
        while location >= 0 {
            var run = NSRange()
            let value = storage.attribute(.transcriptEntry, at: location, longestEffectiveRange: &run, in: NSRange(location: 0, length: location + 1))
            if let found = value as? Int {
                if found == index { return run }
                if found < index { return nil }
            }
            location = run.location - 1
        }
        return nil
    }

    // MARK: Text appended with a ChatStyle

    /// Text styled with `ChatStyle.prompt`, `.note`, `.markdown(…)` and so on becomes the matching entry.
    func addStyled(_ text: NSAttributedString, to conversation: Conversation, forceScroll: Bool) {
        guard text.length > 0 else { return }
        let kind = text.attribute(.transcriptKind, at: 0, effectiveRange: nil) as? String
        let plain = text.string.trimmingCharacters(in: .whitespacesAndNewlines)
        switch kind {
        case "markdown":
            let source = text.attribute(.transcriptSource, at: 0, effectiveRange: nil) as? String ?? text.string
            add(.reply(markdown: source), to: conversation, forceScroll: forceScroll)
        case "prompt":
            guard !plain.isEmpty else { return }
            startTurn(plain, in: conversation, forceScroll: forceScroll)
        case _ where plain.isEmpty:
            return // a spacing newline from older code; entries space themselves
        case "reply":
            add(.reply(markdown: plain), to: conversation, forceScroll: forceScroll)
        case "output":
            add(.output(text: text.string.trimmingCharacters(in: .newlines)), to: conversation, forceScroll: forceScroll)
        case "error":
            add(.error(text: plain), to: conversation, forceScroll: forceScroll)
        default:
            let note = NoteKind.classify(plain)
            let answersCard = note == .answered || note == .declined
            // What Claude does after an answer is a new phase: its steps start a new line under the answer.
            if answersCard, let closed = conversation.transcript.closeSteps() { redraw(closed, in: conversation) }
            add(.note(kind: note, text: plain), to: conversation, forceScroll: forceScroll)
            // The note lands where the card was: keep it in view however tall the card was.
            if answersCard { scrollToEndSoon(conversation) }
        }
    }

    /// The user's message. The first one in a conversation is preceded by what the session started with, which
    /// the empty conversation showed until now.
    func startTurn(_ prompt: String, in conversation: Conversation, forceScroll: Bool = true) {
        if !conversation.transcript.hasTurns {
            for note in introNotes(conversation) where !conversation.transcript.entries.contains(note) {
                add(note, to: conversation)
            }
        }
        conversation.transcript.turnStarted = Date()
        let previousReview = conversation.transcript.latestReview?.index
        add(.prompt(text: prompt, date: Date()), to: conversation, forceScroll: forceScroll)
        // That turn is no longer the latest, so its "Undo turn" goes quiet.
        if let previousReview { redraw(previousReview, in: conversation) }
    }

    /// The house rules and the read-only notice, as notes.
    func introNotes(_ conversation: Conversation) -> [TranscriptEntry] {
        var notes: [TranscriptEntry] = []
        if let rules = conversation.houseRules, let home = conversation.target.home {
            notes.append(.note(kind: .houseRules, text: "House rules: \(home.lastPathComponent)/\(rules)"))
        }
        if let ref = conversation.target.readOnlyRef {
            let who = conversation.target.author.map { " by \($0)" } ?? ""
            notes.append(.note(kind: .readOnly, text: "Read-only · \(ref)\(who). Ask anything about it; nothing here can change it."))
        }
        return notes
    }

    func scrollToEndSoon(_ conversation: Conversation) {
        guard conversation === current else { return }
        // After the card has gone and the transcript has taken its room.
        DispatchQueue.main.async { [weak self] in
            guard let self, conversation === self.current else { return }
            self.view.layoutSubtreeIfNeeded()
            self.textView.scrollToEndOfDocument(nil)
        }
    }

    // MARK: Replies streaming in

    func replyText(_ text: String, in conversation: Conversation) {
        let transcript = conversation.transcript
        let (index, isNew) = transcript.appendReplyText(text)
        guard case .reply(let markdown) = transcript.entries[index] else { return }
        let settled = MarkdownStream.settledLength(markdown)
        // A fence opening in the unfinished part turns it into code: draw it again in the code font.
        let source = markdown as NSString
        let tailStart = min(transcript.replySettled, source.length)
        let fenceOpened = MarkdownStream.opensFence(source.substring(from: tailStart))
            != MarkdownStream.opensFence(source.substring(with: NSRange(location: tailStart, length: max(0, source.length - (text as NSString).length - tailStart))))
        if isNew || settled != transcript.replySettled || fenceOpened {
            transcript.replySettled = settled
            if isNew { insertRendered(index, in: conversation) } else { redraw(index, in: conversation) }
            return
        }
        // The paragraph still arriving: add the new text before the entry's last newline, plain.
        guard let range = range(of: index, in: conversation.storage) else { return }
        // The entry's last newline carries the look of the text still arriving, and the entry's index.
        let attributes = conversation.storage.attributes(at: NSMaxRange(range) - 1, effectiveRange: nil)
        let visible = conversation === current
        let pinned = visible && isScrolledToEnd
        conversation.storage.insert(NSAttributedString(string: text, attributes: attributes), at: NSMaxRange(range) - 1)
        repaint(conversation)
        if pinned { textView.scrollToEndOfDocument(nil) }
    }

    func replyEnded(in conversation: Conversation) {
        guard let index = conversation.transcript.endReply() else { return }
        redraw(index, in: conversation)
    }

    // MARK: Steps

    func stepStarted(_ call: ToolCall, in conversation: Conversation) {
        let step = TranscriptStep(id: call.id, tool: call.name, detail: StepDetail.short(call.input),
                                  input: StepDetail.input(call.name, call.input), subagent: call.parentToolUseID != nil)
        let (index, isNew) = conversation.transcript.addStep(step, at: Date())
        if isNew { insertRendered(index, in: conversation) } else { redraw(index, in: conversation) }
    }

    func stepFinished(id: String, failed: Bool, output: String?, in conversation: Conversation) {
        guard let index = conversation.transcript.finishStep(id: id, failed: failed, output: output, at: Date()) else { return }
        redraw(index, in: conversation)
    }

    // MARK: Clicks

    /// Opens or closes a steps group or one step; copies a code block; opens a file in the reader or a page.
    func openLink(_ link: Any, at characterIndex: Int) -> Bool {
        guard let url = link as? URL ?? (link as? String).flatMap(URL.init(string:)) else { return false }
        if let action = TranscriptLink(url) {
            guard let conversation = current else { return true }
            let transcript = conversation.transcript
            switch action {
            case .steps(let index):
                if transcript.expanded.remove(index) == nil { transcript.expanded.insert(index) }
                redraw(index, in: conversation)
            case .step(let index, let position):
                let key = "\(index)/\(position)"
                if transcript.openSteps.remove(key) == nil { transcript.openSteps.insert(key) }
                redraw(index, in: conversation)
            case .copy:
                guard characterIndex < conversation.storage.length,
                      let code = conversation.storage.attribute(.transcriptCopy, at: characterIndex, effectiveRange: nil) as? String
                else { return true }
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(code, forType: .string)
            case .review(let index):
                guard case .review(let record) = transcript.entry(index) else { return true }
                openReview(record, scope: record.startTree != nil ? .turn : .uncommitted)
            case .undo(let index):
                undoTurn(at: index)
            }
            return true
        }
        let window = view.window?.windowController as? MainWindowController
        if url.isFileURL {
            let line = url.fragment.flatMap { $0.hasPrefix("L") ? Int($0.dropFirst()) : nil }
            window?.openInReader(.file, path: url.path, keep: false, line: line)
            return true
        }
        if let host = url.host, ["localhost", "127.0.0.1", "[::1]", "::1"].contains(host) || host.hasSuffix(".localhost"), let window {
            window.openInSideBrowser(url)
            return true
        }
        NSWorkspace.shared.open(url)
        return true
    }

    // MARK: Remember

    /// Adds "Remember…" to the transcript's menu when text is selected: the selection becomes a lesson draft.
    func transcriptMenu(_ menu: NSMenu) -> NSMenu {
        guard !selectedText.isEmpty else { return menu }
        let item = NSMenuItem(title: "Remember…", action: #selector(rememberSelection(_:)), keyEquivalent: "")
        item.target = self
        item.setAccessibilityLabel("Remember the selected text as a lesson")
        menu.insertItem(item, at: 0)
        menu.insertItem(.separator(), at: 1)
        return menu
    }

    @objc func rememberSelection(_ sender: Any?) {
        let text = selectedText
        guard !text.isEmpty else { return }
        (view.window?.windowController as? MainWindowController)?.showRemember(text)
    }
}
