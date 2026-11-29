import AppKit

/// Claude's questions and plans, as rows in the conversation where they were asked (`TranscriptRenderer.query`).
/// The row is live while its request waits: options to pick (a click, or the number keys while it is the latest
/// thing), "Other" fields, and its buttons. Answered, it folds to one line. The composer stays free meanwhile, and a
/// message sent from it is the answer in the user's own words. Which row is live is `QueryRows`; the answers being
/// picked are `QuestionDraft`; both in `Sources/Core`.
extension ChatViewController {
    /// The waiting question's or plan's state for its row, made when first asked for.
    func queryState(_ pending: PendingAnswer, in conversation: Conversation) -> Conversation.QueryState {
        if let state = conversation.queryState, state.id == pending.request.requestID { return state }
        var draft: QuestionDraft?
        if case .question(let questions) = pending.kind { draft = QuestionDraft(questions) }
        let state = Conversation.QueryState(id: pending.request.requestID, draft: draft)
        conversation.queryState = state
        return state
    }

    /// Adds the row for a question or plan that has just started waiting. A question takes the keys from an empty
    /// composer, so its number keys work at once; a plan leaves the composer, where notes to keep planning go.
    func showQuery(_ pending: PendingAnswer, in conversation: Conversation) {
        guard let query = ClaudeQuery(pending) else { return }
        conversation.queryState = nil
        add(.query(query), to: conversation, forceScroll: conversation === current)
        setDoing(WorkingLine.waiting, tool: conversation.doingToolID, in: conversation)
        if conversation === current {
            // Once the row has its fields and the working line has taken its room: the whole row, buttons included.
            DispatchQueue.main.async { [weak self, weak conversation] in
                guard let self, let conversation, conversation === self.current else { return }
                self.view.layoutSubtreeIfNeeded()
                self.revealLiveQuery()
            }
        }
        guard conversation === current, !query.isPlan, composer.text.isEmpty,
              let window = view.window, let responder = window.firstResponder as? NSView, responder.isDescendant(of: composer)
        else { return }
        window.makeFirstResponder(table)
    }

    /// Shows the whole of the waiting question's or plan's row (its top, when it is taller than the view).
    func revealLiveQuery() {
        guard let conversation = current, let pending = conversation.pendingAnswer, !pending.isPermission,
              let index = QueryRows.live(in: conversation.transcript.entries, pendingID: pending.request.requestID) else { return }
        reveal(index)
    }

    /// Whether the row at `index` is the live one, and whether it takes the keys.
    func queryRowState(_ index: Int, in conversation: Conversation) -> (live: Bool, keyed: Bool) {
        let entries = conversation.transcript.entries
        let pendingID = conversation.pendingAnswer.flatMap { $0.isPermission ? nil : $0.request.requestID }
        return (QueryRows.live(in: entries, pendingID: pendingID) == index, QueryRows.keyed(in: entries, pendingID: pendingID) == index)
    }

    /// The fields and buttons for the live row, by the line each goes on; none for any other row. Made once per
    /// request and kept, so a row drawn again keeps what was typed and where focus was.
    func queryViews(for entry: TranscriptEntry, at index: Int, in conversation: Conversation) -> [String: NSView] {
        guard case .query(let query) = entry, queryRowState(index, in: conversation).live, let pending = conversation.pendingAnswer else { return [:] }
        let state = queryState(pending, in: conversation)
        if state.views.isEmpty {
            let requestID = query.requestID
            for (position, question) in query.questions.enumerated() {
                state.views[TranscriptRenderer.otherKey(position)] = OtherRow(multiple: question.multiSelect, onChange: { [weak self, weak conversation] text in
                    guard let self, let conversation else { return }
                    self.typeOther(text, in: position, requestID: requestID, conversation: conversation)
                }, onReturn: { [weak self, weak conversation] in
                    guard let self, let conversation else { return }
                    self.confirmQuery(in: conversation)
                })
            }
            state.views[TranscriptRenderer.actionsKey] = QueryButtons(plan: query.isPlan) { [weak self, weak conversation] press in
                guard let self, let conversation, conversation.pending?.requestID == requestID else { return }
                switch press {
                case .send: self.confirmQuery(in: conversation)
                case .skip: self.perform(.skipQuestion, in: conversation)
                case .build: self.perform(.approvePlan, in: conversation)
                case .keepPlanning: self.keepPlanning(in: conversation)
                }
            }
        }
        syncQueryViews(state)
        return state.views
    }

    /// The fields' marks and Send answers follow the answers picked.
    private func syncQueryViews(_ state: Conversation.QueryState) {
        guard let draft = state.draft else { return }
        for position in draft.questions.indices {
            (state.views[TranscriptRenderer.otherKey(position)] as? OtherRow)?.isOn = !draft.answers[position].otherText.isEmpty
        }
        (state.views[TranscriptRenderer.actionsKey] as? QueryButtons)?.canSend = draft.isComplete
    }

    // MARK: Picking

    /// A click on an option in the live row.
    func chooseOption(_ option: Int, question: Int, row index: Int, in conversation: Conversation) {
        guard queryRowState(index, in: conversation).live, let pending = conversation.pendingAnswer else { return }
        let state = queryState(pending, in: conversation)
        guard state.draft != nil else { return }
        state.draft?.pick(option, in: question)
        if let draft = state.draft, !draft.questions[question].multiSelect {
            (state.views[TranscriptRenderer.otherKey(question)] as? OtherRow)?.text = ""
        }
        queryChanged(index, state, in: conversation)
    }

    private func typeOther(_ text: String, in question: Int, requestID: String, conversation: Conversation) {
        guard let state = conversation.queryState, state.id == requestID, var draft = state.draft else { return }
        let picked = draft.answers[question].labels
        draft.type(text, in: question)
        state.draft = draft
        syncQueryViews(state)
        // Typing in a one-answer question's "Other" lets go of the option picked: its mark is text, drawn again.
        if picked != draft.answers[question].labels, let index = conversation.transcript.query(requestID: requestID)?.index {
            queryChanged(index, state, in: conversation)
        }
    }

    /// Draws the live row again after its answers changed, keeping focus in the field that had it.
    private func queryChanged(_ index: Int, _ state: Conversation.QueryState, in conversation: Conversation) {
        let window = view.window
        let focused = state.views.values.compactMap { $0 as? OtherRow }.first { row in
            (window?.firstResponder as? NSView)?.isDescendant(of: row) == true
        }
        syncQueryViews(state)
        redraw(index, in: conversation)
        if let focused, let window, (window.firstResponder as? NSView)?.isDescendant(of: focused) != true {
            window.makeFirstResponder(focused.field.field)
            focused.field.field.currentEditor()?.selectedRange = NSRange(location: focused.text.utf16.count, length: 0)
        }
    }

    // MARK: Keys

    /// Number keys pick an option in the focused question and Return confirms, while the live row is the latest thing
    /// in the conversation and focus is in the conversation (not in the composer, where they type).
    func queryKey(_ event: NSEvent) -> Bool {
        guard let conversation = current, let pending = conversation.pendingAnswer, !pending.isPermission,
              let index = QueryRows.keyed(in: conversation.transcript.entries, pendingID: pending.request.requestID) else { return false }
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting([.numericPad, .function])
        guard flags.isEmpty, let characters = event.charactersIgnoringModifiers else { return false }
        if characters == "\r" || characters == "\u{3}" {
            confirmQuery(in: conversation)
            return true
        }
        guard let number = Int(characters), (1...9).contains(number) else { return false }
        return pickNumber(number, row: index, in: conversation)
    }

    /// The number key `number` in the live row; false when there is no such option.
    @discardableResult
    func pickNumber(_ number: Int, row index: Int, in conversation: Conversation) -> Bool {
        guard let pending = conversation.pendingAnswer else { return false }
        let state = queryState(pending, in: conversation)
        guard var draft = state.draft else { return false }
        let question = draft.focused
        guard draft.pick(number: number) else { return false }
        state.draft = draft
        if !draft.questions[question].multiSelect { (state.views[TranscriptRenderer.otherKey(question)] as? OtherRow)?.text = "" }
        queryChanged(index, state, in: conversation)
        return true
    }

    /// Return or ⌘↩: sends the answers once every question has one; approves a plan.
    func confirmQuery(in conversation: Conversation) {
        guard let pending = conversation.pendingAnswer else { return }
        switch pending.kind {
        case .question:
            guard let draft = queryState(pending, in: conversation).draft, draft.isComplete else { return NSSound.beep() }
            perform(.answer(draft.answers), in: conversation)
        case .plan:
            perform(.approvePlan, in: conversation)
        case .permission:
            return
        }
    }

    /// Keep planning: what is in the composer goes with it as notes.
    private func keepPlanning(in conversation: Conversation) {
        let notes = conversation === current ? composer.text : ""
        if conversation === current { composer.text = "" }
        perform(.keepPlanning(feedback: notes), in: conversation)
    }

    // MARK: Answered

    /// Folds the question's or plan's row to its answer. What Claude does next is a new phase, so its steps start a
    /// new line under the row. False when the request has no row.
    func answeredQuery(_ request: PermissionRequest, _ outcome: ClaudeQuery.Outcome, answers: [String]? = nil, note: String? = nil,
                       in conversation: Conversation) -> Bool {
        conversation.queryState = nil
        setDoing(WorkingLine.thinking, in: conversation)
        guard let index = conversation.transcript.answerQuery(requestID: request.requestID, outcome, answers: answers, note: note) else { return false }
        redraw(index, in: conversation)
        if let closed = conversation.transcript.closeSteps() { redraw(closed, in: conversation) }
        scrollToEndSoon(conversation)
        if conversation === current, let window = view.window, window.firstResponder === table || window.firstResponder is TranscriptRowTextView {
            focusComposer()
        }
        return true
    }
}
