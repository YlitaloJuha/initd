import AppKit

/// Changes one at a time. In a file tab: the gutter's marks follow edits (the text is compared with the last
/// commit's, `LineDiff`), a click on a mark or F7 opens that change's peek, and Revert puts it back as one undo step
/// of the unsaved text. In the review: Accept folds a hunk away, and Revert writes the file back for that hunk only,
/// through the editor's save rules, or into the file's tab when it has unsaved edits, which are never written over.
/// Edit with Claude starts here too (FileViewController+InlineEdit.swift draws it).
extension ReaderViewController {
    static let peekZone = "hunk-peek"
    /// How long after the last keystroke the marks are worked out again.
    private static let gutterSettle: TimeInterval = 0.15

    func wireHunks() {
        document.onMarkClick = { [weak self] line in self?.showHunkPeek(atLine: line) }
        document.onCommand = { [weak self] selector in
            guard let self, self.peekIndex != nil,
                  selector == #selector(NSResponder.cancelOperation(_:)) || selector == #selector(NSTextView.complete(_:)) else { return false }
            self.closeHunkPeek()
            return true
        }
    }

    /// The text shown, copied so it can be read off the main thread while typing goes on.
    var shownText: String {
        ((document.textView.textStorage?.string ?? "") as NSString).copy() as? String ?? ""
    }

    // MARK: Marks that follow edits

    /// After an edit of the file in front: its marks are worked out again a moment later. An open peek closes, since
    /// its lines moved.
    func gutterEdited(_ buffer: EditBuffer) {
        guard let tab = state.active, tab.kind == .file, tab.path == buffer.path, let base = gutterBase, base.id == tab.id else { return }
        if peekIndex != nil { closeHunkPeek() }
        gutterWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.recomputeHunks(tab: tab.id, base: base.text) }
        gutterWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.gutterSettle, execute: work)
    }

    private func recomputeHunks(tab: String, base: String) {
        let text = shownText
        gutterToken += 1
        let token = gutterToken
        Task { @MainActor in
            let hunks = await Task.detached(priority: .userInitiated) { LineDiff.hunks(old: base, new: text) }.value
            guard token == self.gutterToken, self.loaded?.id == tab else { return }
            self.gutterHunks = (text, hunks)
            let marks = GutterMarks(hunks: hunks)
            self.gutter = (tab, marks)
            self.document.setGutterMarks(marks)
            self.updateCrumbs()
        }
    }

    /// The changes of the text as it is now, worked out again at once if it was edited since. Nil when the file has
    /// no last commit to compare with (untracked) or is not a file's text.
    func currentHunks() -> [LineHunk]? {
        guard let base = gutterBase, base.id == state.active?.id, loaded?.id == base.id, document.isCode else { return nil }
        let text = shownText
        if let found = gutterHunks, found.text == text { return found.hunks }
        let hunks = LineDiff.hunks(old: base.text, new: text)
        gutterHunks = (text, hunks)
        return hunks
    }

    // MARK: The peek

    func showHunkPeek(atLine line: Int) {
        guard let hunks = currentHunks(), let index = LineDiff.hunk(at: line, in: hunks) else { return }
        showHunkPeek(index: index)
    }

    /// Opens the peek of a change under its lines. `moveCaret` puts the caret on its first line (F7, Previous and Next).
    func showHunkPeek(index: Int, moveCaret: Bool = false) {
        guard let hunks = currentHunks(), hunks.indices.contains(index), let tab = state.active, !document.isInlineEditing else { return }
        let hunk = hunks[index]
        let text = document.textView
        let inset = text.textContainerInset.width + (text.textContainer?.lineFragmentPadding ?? 0)
        let peek = HunkPeekView(hunk: hunk, index: index, count: hunks.count, fileName: tab.name,
                                canRevert: document.buffer != nil && text.isEditable, inset: inset,
                                wraps: text.textContainer?.widthTracksTextView ?? false)
        peek.onPrevious = { [weak self] in self?.stepHunkPeek(forward: false) }
        peek.onNext = { [weak self] in self?.stepHunkPeek(forward: true) }
        peek.onRevert = { [weak self] in self?.revertGutterHunk(index) }
        peek.onClose = { [weak self] in self?.closeHunkPeek() }
        let after = hunk.new.isEmpty ? hunk.new.lowerBound - 1 : hunk.new.upperBound - 1
        text.keepingSidewaysPlace {
            document.zones.set(TextZones.Zone(id: Self.peekZone, afterLine: after, view: peek, height: 0, pinned: true))
        }
        peekIndex = index
        if moveCaret {
            let start = FileViewController.start(ofLine: max(hunk.firstLine, 1), in: text.string as NSString)
            text.setSelectedRange(NSRange(location: start, length: 0))
        }
        DispatchQueue.main.async { [weak self] in
            guard let self, self.peekIndex == index, let frame = self.document.zones.frame(of: Self.peekZone) else { return }
            // The change's own lines above the peek as well, as many as fit.
            let above = CGFloat(min(max(hunk.new.count, 1), 6)) * TextStyle.code.lineHeight
            let visible = text.visibleRect // up or down only: the code keeps its place sideways
            text.keepingSidewaysPlace {
                _ = text.scrollToVisible(NSRect(x: visible.minX, y: frame.minY - above, width: visible.width, height: frame.height + above + Space.xl))
            }
        }
    }

    private func stepHunkPeek(forward: Bool) {
        guard let hunks = currentHunks(), !hunks.isEmpty else { return }
        let from = peekIndex ?? 0
        showHunkPeek(index: (from + (forward ? 1 : -1) + hunks.count) % hunks.count, moveCaret: true)
    }

    func closeHunkPeek() {
        guard peekIndex != nil || document.zones.zone(Self.peekZone) != nil else { return }
        document.zones.remove(Self.peekZone)
        peekIndex = nil
    }

    /// Revert in the peek: the change's lines go back to the last commit's, as one undo step of the unsaved text.
    func revertGutterHunk(_ index: Int) {
        guard let hunks = currentHunks(), hunks.indices.contains(index) else { return }
        closeHunkPeek()
        let edit = hunks[index].revert(in: VersionLines.split(shownText))
        guard document.apply(edit, actionName: "Revert Change") else { return NSSound.beep() }
        document.textView.setSelectedRange(NSRange(location: min(edit.range.location, document.textView.string.utf16.count), length: 0))
        document.textView.scrollRangeToVisible(document.textView.selectedRange())
    }

    // MARK: F7 in a file

    /// A file in front with changes against the last commit: F7 and ⇧F7 go through them with the peek open.
    var canMoveToHunk: Bool {
        document.diff == nil && document.isCode && !(gutterHunks?.hunks.isEmpty ?? true) && gutterBase?.id == state.active?.id
    }

    func moveToHunk(forward: Bool) {
        guard let hunks = currentHunks(), !hunks.isEmpty else { return }
        let index: Int
        if let open = peekIndex {
            index = (open + (forward ? 1 : -1) + hunks.count) % hunks.count
        } else {
            index = LineDiff.hunk(after: document.caretLine, in: hunks, forward: forward) ?? 0
        }
        showHunkPeek(index: index, moveCaret: true)
    }

    // MARK: Edit with Claude

    var canInlineEdit: Bool { state.active?.kind == .file && loaded?.id == state.active?.id && document.canInlineEdit }

    /// Edit ▸ Edit with Claude (⌘I): the bar goes in above the selected lines of the file in front.
    func startInlineEdit() {
        guard canInlineEdit, let tab = state.active else { return }
        closeHunkPeek()
        let relative = rootPath.flatMap { ReaderPaths.relative(tab.path, to: $0) } ?? tab.name
        document.startInlineEdit(path: relative, language: DocumentKind.language(of: tab.name))
    }

    // MARK: The review's Accept and Revert

    /// Accept folds a hunk of the review away, kept as it is, until its lines change again; Undo brings it back.
    func acceptReviewHunk(_ index: Int, accepted: Bool) {
        guard let model = reviewModel, model.hunkKeys.indices.contains(index) else { return }
        if accepted { acceptedHunks.insert(model.hunkKeys[index]) } else { acceptedHunks.remove(model.hunkKeys[index]) }
        reloadActive()
    }

    /// Revert in the review: the hunk's lines go back as they were. A file whose tab has unsaved edits is never written
    /// over: the revert can go into that tab instead, as an undo step. Otherwise the file is written as a save would
    /// write it (`HunkRevert.writeBack`); a file the hunk adds or deletes whole goes through git. History is never
    /// rewritten.
    func revertHunk(_ index: Int, confirm: Bool = true) {
        guard let model = reviewModel, model.patches.indices.contains(index), model.revertible.indices.contains(index), let repo = gitRepo else { return }
        let (file, hunk) = model.revertible[index]
        let patch = model.patches[index]
        let url = repo.url.appendingPathComponent(file.path)
        let path = ReaderPaths.normal(url.path)
        if let buffer = buffers[path], buffer.isDirty || buffer.conflict != nil {
            alert("“\(url.lastPathComponent)” has unsaved edits",
                  "The hunk can be reverted in its tab instead, as an unsaved change you can undo or save. The file on disk stays as it is.",
                  buttons: ["Revert in Tab", "Cancel"]) { [weak self] yes in if yes { self?.revertInTab(hunk, buffer: buffer, repo: repo) } }
            return
        }
        let detail = switch model.scope {
        case .turn: "The lines go back to how they were before this turn."
        case .uncommitted: "The lines go back to how they are in the last commit."
        case .branch: "The lines go back to how they were on the base branch. If they were committed, this becomes an uncommitted change."
        }
        let viaGit = file.status != .modified || file.binary
        let perform = { [weak self] in
            let root = repo.url
            Task { @MainActor in
                let outcome = await Task.detached(priority: .userInitiated) { () -> HunkRevert.WriteBack in
                    let before = try? Data(contentsOf: url)
                    let outcome = viaGit ? (TurnGit.revert(patch: patch, root: root).ok ? .written : .changedSince) : HunkRevert.writeBack(hunk, to: url)
                    if outcome == .written { // local history keeps the file as it was and as it is now
                        LocalHistoryRecorder.shared.recordDisk(url.path, LocalAction(kind: .revert, detail: "Reverted a hunk"), before: before)
                    }
                    return outcome
                }.value
                guard let self else { return }
                switch outcome {
                case .written: self.reloadActive()
                case .changedSince: self.cannotRevert("This hunk changed again later, so it can't be reverted on its own.")
                case .conflict: self.cannotRevert("The file changed on disk while it was being reverted, so nothing was written.")
                case .notText: self.cannotRevert("The file is not text the editor can write back exactly as it was.")
                case .failed(let why): self.cannotRevert(why)
                }
            }
        }
        guard confirm else { return perform() }
        alert("Revert this hunk?", detail, buttons: ["Revert Hunk", "Cancel"]) { first in if first { perform() } }
    }

    private func cannotRevert(_ why: String) {
        alert("Couldn't revert this hunk", why, buttons: ["OK"]) { _ in }
    }

    /// The revert as an unsaved edit of the file's tab, which then comes to the front at that place.
    private func revertInTab(_ hunk: DiffHunk, buffer: EditBuffer, repo: Repo) {
        let text = buffer.storage.string
        guard let edit = HunkRevert.edit(hunk, in: VersionLines.split(text)) else {
            return cannotRevert("Those lines changed in the tab since, so the hunk can't be reverted on its own.")
        }
        if document.buffer === buffer { document.apply(edit, actionName: "Revert Hunk") } else { buffer.apply(edit, actionName: "Revert Hunk") }
        let line = TextSelection(in: buffer.storage.string as NSString, location: edit.range.location, length: 0).line
        open(.file, path: buffer.path, in: repo, keep: true, line: line)
    }
}
