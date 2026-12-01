import AppKit

/// The conversation as rows: entries in `conversation.transcript`, one row each in the table (TranscriptRows.swift).
/// Every change goes through here, so the rows and the entries never disagree. Entries are only ever appended or
/// changed in place, so row `i` is always entry `i`: a change redraws that one row, a new entry inserts one at the end.
/// A conversation that is not in front only forgets its cached rows; the table reloads when it comes forward.
extension ChatViewController: NSTableViewDataSource, NSTableViewDelegate {
    // MARK: Adding and redrawing

    /// Adds an entry at the end and shows it.
    @discardableResult
    func add(_ entry: TranscriptEntry, to conversation: Conversation, forceScroll: Bool = false) -> Int {
        let index = conversation.transcript.append(entry)
        insertRendered(index, in: conversation, forceScroll: forceScroll)
        return index
    }

    /// Shows an entry that was just appended to the transcript.
    func insertRendered(_ index: Int, in conversation: Conversation, forceScroll: Bool = false) {
        conversation.rows.forget(index)
        guard conversation === current else { return }
        selector.rowsChanged()
        let pinned = forceScroll || isScrolledToEnd
        if table.numberOfRows == index, index == conversation.transcript.entries.count - 1 {
            table.insertRows(at: IndexSet(integer: index), withAnimation: [])
        } else {
            table.reloadData()
        }
        updateEmptyState()
        if pinned { scrollToEnd() }
    }

    /// Draws an entry again in place, after it changed.
    func redraw(_ index: Int, in conversation: Conversation) {
        conversation.rows.forget(index)
        guard conversation === current else { return }
        guard index < table.numberOfRows else {
            insertRendered(index, in: conversation)
            return
        }
        selector.rowsChanged()
        let pinned = isScrolledToEnd
        table.reloadData(forRowIndexes: IndexSet(integer: index), columnIndexes: IndexSet(integer: 0))
        noteHeight(of: index)
        if pinned { scrollToEnd() }
    }

    /// The text of the rows changed under them (the look changed): render and measure every row again, the ones in
    /// view now and the others as they come near it.
    func repaint(_ conversation: Conversation) {
        conversation.rows.forgetAll(rows: conversation.transcript.entries.count)
        guard conversation === current else { return }
        selector.rowsChanged()
        let pinned = isScrolledToEnd
        table.reloadData()
        settleRowHeights()
        if pinned { scrollToEnd() }
    }

    /// After a restore: nothing is rendered or laid out until its row comes near the view.
    func renderAll(_ conversation: Conversation) {
        repaint(conversation)
    }

    // MARK: Heights

    /// Measures the rows in view and a screen above and below it whose heights are still estimates, and keeps what
    /// is in view where it is (or the end in view, when it was). Called after every scroll, before drawing, so a row
    /// is measured before it is seen and a long conversation opens without laying out every row.
    func settleRowHeights() {
        guard !settlingRows, let conversation = current, table.numberOfRows > 0 else { return }
        settlingRows = true
        defer { settlingRows = false }
        let visible = scrollView.contentView.bounds
        let near = table.rows(in: visible.insetBy(dx: 0, dy: -max(visible.height, 200)))
        guard near.length > 0 else { return }
        let width = TranscriptColumn.textWidth(for: table.bounds.width)
        var changed = IndexSet()
        for row in near.location..<NSMaxRange(near) where conversation.rows.isLazy(row) {
            conversation.rows.setHeight(measuredHeight(row, in: conversation, width: width), of: row)
            changed.insert(row)
        }
        guard !changed.isEmpty else { return }
        let pinned = isScrolledToEnd
        let anchor = topRowAnchor()
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0
            table.noteHeightOfRows(withIndexesChanged: changed)
        }
        if pinned { scrollToEnd() } else { scrollBack(to: anchor) }
    }

    /// The row at the top of the view and how far into it the view starts.
    func topRowAnchor() -> (row: Int, offset: CGFloat)? {
        let top = scrollView.contentView.bounds.minY
        let row = table.row(at: NSPoint(x: table.bounds.midX, y: max(0, top)))
        guard row >= 0 else { return nil }
        return (row, top - table.rect(ofRow: row).minY)
    }

    /// Scrolls so that row starts where it did, whatever the rows above it did meanwhile.
    func scrollBack(to anchor: (row: Int, offset: CGFloat)?) {
        guard let anchor, anchor.row < table.numberOfRows else { return }
        let clip = scrollView.contentView
        let y = table.rect(ofRow: anchor.row).minY + anchor.offset
        guard abs(clip.bounds.minY - y) >= 0.5 else { return }
        clip.scroll(to: NSPoint(x: clip.bounds.minX, y: y))
        scrollView.reflectScrolledClipView(clip)
    }

    private func estimatedHeight(_ row: Int, in conversation: Conversation, width: CGFloat) -> CGFloat {
        guard let entry = conversation.transcript.entry(row) else { return 1 }
        return max(1, TranscriptRowEstimate.height(entry, width: width, gap: gapAbove(row, in: conversation),
                                                   expanded: conversation.transcript.expanded.contains(row)))
    }

    private func measuredHeight(_ row: Int, in conversation: Conversation, width: CGFloat) -> CGFloat {
        if case .images = conversation.transcript.entry(row) {
            let sizes = pictures(row, in: conversation).map { $0?.size ?? .zero }
            return max(1, TranscriptImagesCell.height(sizes, width: table.bounds.width, gap: gapAbove(row, in: conversation)))
        }
        return max(1, TranscriptTextCell.height(of: renderedText(row, in: conversation), width: width))
    }

    /// A row's text as its text view shows it: rendered, without the final newline. Empty for a row of pictures.
    func shownText(_ row: Int, in conversation: Conversation) -> NSString {
        guard let entry = conversation.transcript.entry(row), entry.kind != .images else { return "" }
        let text = renderedText(row, in: conversation).string as NSString
        return text.hasSuffix("\n") ? text.substring(to: text.length - 1) as NSString : text
    }

    /// A row's height changed: the table moves the rows below, without animation.
    private func noteHeight(of index: Int) {
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0
            table.noteHeightOfRows(withIndexesChanged: IndexSet(integer: index))
        }
    }

    /// An entry's text, rendered once and kept until it changes.
    private func renderedText(_ index: Int, in conversation: Conversation) -> NSMutableAttributedString {
        if let known = conversation.rows.rendered[index] { return known }
        let transcript = conversation.transcript
        guard let entry = transcript.entry(index) else { return NSMutableAttributedString() }
        var context = TranscriptRenderer.Context(
            root: conversation.target.workingCopy,
            expanded: transcript.expanded,
            openSteps: transcript.openSteps,
            settled: transcript.openReply == index ? transcript.replySettled : nil
        )
        if case .review(let record) = entry { context.undo = undoAvailability(record, at: index, in: conversation) }
        if case .query = entry, let pending = conversation.pendingAnswer {
            let row = queryRowState(index, in: conversation)
            context.live = row.live
            context.keyed = row.keyed
            if row.live { context.draft = queryState(pending, in: conversation).draft }
        }
        let text = NSMutableAttributedString(attributedString: TranscriptRenderer.render(entry, index: index, previous: transcript.entry(index - 1)?.kind, context: context))
        conversation.rows.rendered[index] = text
        return text
    }

    /// A turn's pictures, loaded once: from the bytes the tool returned, else the copy kept in the session's folder,
    /// else the file it showed.
    private func pictures(_ index: Int, in conversation: Conversation) -> [NSImage?] {
        if let known = conversation.rows.pictures[index] { return known }
        guard case .images(let images) = conversation.transcript.entry(index) else { return [] }
        let loaded = images.map { image -> NSImage? in
            if let data = image.data, let picture = NSImage(data: data) { return picture }
            if let kept = keptPicture(image, of: conversation), let picture = NSImage(contentsOf: kept) { return picture }
            return image.path.flatMap { NSImage(contentsOfFile: $0) }
        }
        conversation.rows.pictures[index] = loaded
        return loaded
    }

    private func gapAbove(_ index: Int, in conversation: Conversation) -> CGFloat {
        guard let entry = conversation.transcript.entry(index) else { return 0 }
        return TranscriptRenderer.gap(after: conversation.transcript.entry(index - 1)?.kind, before: entry.kind)
    }

    // MARK: Table

    func numberOfRows(in tableView: NSTableView) -> Int {
        current?.transcript.entries.count ?? 0
    }

    /// The table asks for every row's height when it loads: rows far from view answer with an estimate.
    func tableView(_ tableView: NSTableView, heightOfRow row: Int) -> CGFloat {
        guard let conversation = current else { return 1 }
        let width = TranscriptColumn.textWidth(for: tableView.bounds.width > 0 ? tableView.bounds.width : scrollView.contentView.bounds.width)
        if let known = conversation.rows.knownHeight(row, width: width, rows: conversation.transcript.entries.count) { return known }
        if conversation.rows.isLazy(row) { return estimatedHeight(row, in: conversation, width: width) }
        let height = measuredHeight(row, in: conversation, width: width)
        conversation.rows.setHeight(height, of: row)
        return height
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard let conversation = current, let entry = conversation.transcript.entry(row) else { return nil }
        if case .images(let images) = entry {
            let cell = tableView.makeView(withIdentifier: TranscriptImagesCell.identifier, owner: self) as? TranscriptImagesCell ?? TranscriptImagesCell()
            cell.show(images, pictures: pictures(row, in: conversation), gap: gapAbove(row, in: conversation))
            cell.onOpen = { [weak self, weak conversation] position in
                guard let self, let conversation, case .images(let images)? = conversation.transcript.entry(row), images.indices.contains(position) else { return }
                self.openImage(images[position], in: conversation)
            }
            return cell
        }
        let cell = tableView.makeView(withIdentifier: TranscriptTextCell.identifier, owner: self) as? TranscriptTextCell ?? TranscriptTextCell(delegate: self)
        cell.textView.row = -1 // the new text is not a selection of its own
        var views = queryViews(for: entry, at: row, in: conversation)
        if let ask = askButtons(for: entry, in: conversation), case .ask(let request) = entry { views[request.requestID] = ask }
        cell.show(renderedText(row, in: conversation), views: views)
        cell.textView.selector = selector
        cell.textView.row = row
        selector.apply(to: cell.textView, row: row)
        return cell
    }

    func tableView(_ tableView: NSTableView, shouldSelectRow row: Int) -> Bool { false }

    /// The row views draw nothing of their own: the table's background shows through.
    func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
        let view = NSTableRowView()
        view.backgroundColor = Theme.background
        return view
    }

    /// Yes, Always allow and No for the permission that waits now; nil for any other row. Made fresh for each show,
    /// so a reused cell never carries the answers of another request.
    private func askButtons(for entry: TranscriptEntry, in conversation: Conversation) -> NSView? {
        guard case .ask(let ask) = entry, !ask.isAnswered, conversation.pending?.requestID == ask.requestID else { return nil }
        return AskButtons(always: ask.alwaysLine) { [weak self, weak conversation] button in
            guard let self, let conversation, conversation === self.current, conversation.pending?.requestID == ask.requestID else { return }
            self.answerWaitingPermission(button)
        }
    }

    /// The text view showing a row, when that row is in view.
    private func visibleTextView(_ row: Int) -> NSTextView? {
        guard row < table.numberOfRows else { return nil }
        return (table.view(atColumn: 0, row: row, makeIfNecessary: false) as? TranscriptTextCell)?.textView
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

    /// A message just sent pops in: it grows from a little smaller with a springy overshoot about its own middle,
    /// fading in as it starts. Only a row in view, in the conversation in front; with Reduce Motion it only fades.
    func popIn(_ row: Int, in conversation: Conversation) {
        guard conversation === current, row < table.numberOfRows, let cell = table.view(atColumn: 0, row: row, makeIfNecessary: true) else { return }
        cell.wantsLayer = true
        guard let layer = cell.layer else { return }
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 0
        fade.toValue = 1
        fade.duration = Motion.sentFade
        layer.add(fade, forKey: "sentFade")
        guard !Theme.reduceMotion else { return }
        // A layer scales about its anchor, which is a corner in AppKit: the scale is wrapped in a move to the middle
        // and back, so the message grows from its own centre.
        let middle = CGPoint(x: layer.bounds.midX, y: layer.bounds.midY)
        var start = CATransform3DMakeTranslation(middle.x, middle.y, 0)
        start = CATransform3DScale(start, Motion.sentScale, Motion.sentScale, 1)
        start = CATransform3DTranslate(start, -middle.x, -middle.y, 0)
        let spring = CASpringAnimation(keyPath: "transform")
        spring.fromValue = NSValue(caTransform3D: start)
        spring.toValue = NSValue(caTransform3D: CATransform3DIdentity)
        spring.damping = Motion.sentDamping
        spring.stiffness = Motion.sentStiffness
        spring.duration = spring.settlingDuration
        layer.add(spring, forKey: "sentPop")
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
        conversation.turnToolCalls = [:]
        let previousReview = conversation.transcript.latestReview?.index
        let row = add(.prompt(text: prompt, date: Date()), to: conversation, forceScroll: forceScroll)
        popIn(row, in: conversation)
        // That turn is no longer the latest, so its "Undo turn" goes quiet.
        if let previousReview { redraw(previousReview, in: conversation) }
    }

    /// The read-only notice, as a note.
    func introNotes(_ conversation: Conversation) -> [TranscriptEntry] {
        var notes: [TranscriptEntry] = []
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
            self.scrollToEnd()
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
        // The paragraph still arriving: add the new text before the row's last newline, plain, in the kept text and
        // in the row's own text view if it is in view, then let the row grow.
        guard let kept = conversation.rows.rendered[index], kept.length > 0 else {
            redraw(index, in: conversation)
            return
        }
        // The last newline carries the look of the text still arriving.
        let attributes = kept.attributes(at: kept.length - 1, effectiveRange: nil)
        let piece = NSAttributedString(string: text, attributes: attributes)
        kept.insert(piece, at: kept.length - 1)
        conversation.rows.forgetHeight(index)
        guard conversation === current else { return }
        selector.rowsChanged()
        let pinned = isScrolledToEnd
        // The row shows its text without the final newline, so there the new text goes at the very end.
        if let textView = visibleTextView(index), let storage = textView.textStorage {
            storage.append(piece)
        }
        noteHeight(of: index)
        if pinned { scrollToEnd() }
    }

    func replyEnded(in conversation: Conversation) {
        guard let index = conversation.transcript.endReply() else { return }
        redraw(index, in: conversation)
        // Pictures the reply points to join the turn's images card, so they show once, as pictures.
        if case .reply(let markdown) = conversation.transcript.entry(index) {
            let found = ProducedImages.inReply(markdown, root: conversation.target.workingCopy.path)
                .filter { $0.path.map(FileManager.default.fileExists(atPath:)) ?? false }
            addImages(found, to: conversation)
        }
    }

    // MARK: Pictures

    func addImages(_ images: [TranscriptImage], to conversation: Conversation) {
        guard !images.isEmpty, let (index, isNew) = conversation.transcript.addImages(images) else { return }
        if isNew { insertRendered(index, in: conversation) } else { redraw(index, in: conversation) }
    }

    /// What a finished tool call produced or looked at: the pictures in its result, or the picture it wrote.
    func collectImages(_ outcome: ToolOutcome, in conversation: Conversation) {
        let call = conversation.turnToolCalls[outcome.toolUseID]
        var images: [TranscriptImage] = []
        if !outcome.images.isEmpty {
            images += ProducedImages.fromTool(outcome.images, tool: call?.name ?? "Tool", path: call?.input["file_path"]?.string)
        }
        if let call, !outcome.isError, let written = ProducedImages.written(tool: call.name, input: call.input),
           written.path.map(FileManager.default.fileExists(atPath:)) ?? false {
            images.append(written)
        }
        addImages(images, to: conversation)
    }

    /// The picture's copy in the session's folder, when it has one on disk.
    private func keptPicture(_ image: TranscriptImage, of conversation: Conversation) -> URL? {
        guard let name = image.file, let url = sessions.store.pictureURL(conversation.target.id, name),
              FileManager.default.fileExists(atPath: url.path) else { return nil }
        return url
    }

    /// Opens a picture in the reader: its file, else its copy in the session's folder, written there first when the
    /// conversation has not been saved since (the same file the save will refer to).
    func openImage(_ image: TranscriptImage, in conversation: Conversation) {
        var path = image.path.flatMap { FileManager.default.fileExists(atPath: $0) ? $0 : nil } ?? keptPicture(image, of: conversation)?.path
        if path == nil, let data = image.data {
            let name = PictureFile.name(for: data, mediaType: image.mediaType)
            if Self.startsFresh {
                // Nothing is saved in this mode, so the picture goes to a temporary folder rather than the store.
                let file = FileManager.default.temporaryDirectory.appendingPathComponent(name)
                if (try? data.write(to: file, options: .atomic)) != nil { path = file.path }
            } else if (try? sessions.store.writePictures([name: data], of: conversation.target.id)) != nil {
                path = sessions.store.pictureURL(conversation.target.id, name)?.path
            }
        }
        guard let path else { return }
        (view.window?.windowController as? MainWindowController)?.openInReader(.file, path: path, keep: false)
    }

    // MARK: Steps

    func stepStarted(_ call: ToolCall, in conversation: Conversation) {
        conversation.turnToolCalls[call.id] = call
        let step = TranscriptStep(id: call.id, tool: call.name, detail: StepDetail.short(call.input),
                                  input: StepDetail.input(call.name, call.input), subagent: call.parentToolUseID != nil)
        let (index, isNew) = conversation.transcript.addStep(step, at: Date())
        if isNew { insertRendered(index, in: conversation) } else { redraw(index, in: conversation) }
    }

    func stepFinished(id: String, failed: Bool, output: String?, in conversation: Conversation) {
        guard let index = conversation.transcript.finishStep(id: id, failed: failed, output: output, at: Date()) else { return }
        redraw(index, in: conversation)
    }

    // MARK: Full transcript

    /// The whole conversation, every step with its input and output, as a page in the reader.
    func openFullTranscript() {
        guard let conversation = current else { return }
        let page = TranscriptExport.markdown(title: conversation.target.title, entries: conversation.transcript.entries) {
            DateFormatter.localizedString(from: $0, dateStyle: .short, timeStyle: .short)
        }
        // One folder per session, so the reader's tab reads "Full transcript.md" rather than an id.
        let folder = AppSupport.folder.appendingPathComponent("transcripts/\(conversation.target.id)", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent("Full transcript.md")
        guard (try? page.write(to: file, atomically: true, encoding: .utf8)) != nil else { return }
        (view.window?.windowController as? MainWindowController)?.openInReader(.file, path: file.path, keep: true)
    }

    // MARK: Clicks

    /// Opens or closes a steps group or one step; copies a code block; opens a file in the reader or a page.
    func openLink(_ link: Any, in textView: NSTextView, at characterIndex: Int) -> Bool {
        guard let url = link as? URL ?? (link as? String).flatMap(URL.init(string:)) else { return false }
        let window = view.window?.windowController as? MainWindowController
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
                guard let storage = textView.textStorage, characterIndex < storage.length,
                      let code = storage.attribute(.transcriptCopy, at: characterIndex, effectiveRange: nil) as? String
                else { return true }
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(code, forType: .string)
            case .review(let index):
                guard case .review(let record) = transcript.entry(index) else { return true }
                openReview(record, scope: record.startTree != nil ? .turn : .uncommitted)
            case .undo(let index):
                undoTurn(at: index)
            case .diff(let index, let position):
                guard case .review(let record) = transcript.entry(index), record.files.indices.contains(position) else { return true }
                let path = record.files[position].path
                let absolute = path.hasPrefix("/") ? path : conversation.target.workingCopy.appendingPathComponent(path).path
                window?.openInReader(.diff, path: absolute, keep: false)
            case .full:
                openFullTranscript()
            case .ask(let index):
                if transcript.expanded.remove(index) == nil { transcript.expanded.insert(index) }
                redraw(index, in: conversation)
            case .choose(let index, let question, let option):
                chooseOption(option, question: question, row: index, in: conversation)
            }
            return true
        }
        if url.isFileURL {
            // "L12", or "L12C5" from a compiler's or a stack trace's place (`OutputLinks`).
            let place = FileLocationLink.place(url.fragment)
            window?.openInReader(.file, path: url.path, keep: false, line: place?.line, column: place?.column)
            return true
        }
        if let host = url.host, ["localhost", "127.0.0.1", "[::1]", "::1"].contains(host) || host.hasSuffix(".localhost"), let window {
            window.openInSideBrowser(url)
            return true
        }
        NSWorkspace.shared.open(url)
        return true
    }

    // MARK: Menu

    /// Adds "Show Full Transcript" to the transcript's menu.
    func transcriptMenu(_ menu: NSMenu) -> NSMenu {
        let full = NSMenuItem(title: "Show Full Transcript", action: #selector(showFullTranscript(_:)), keyEquivalent: "")
        full.target = self
        menu.insertItem(full, at: 0)
        menu.insertItem(.separator(), at: 1)
        return menu
    }

    @objc func showFullTranscript(_ sender: Any?) { openFullTranscript() }
}
