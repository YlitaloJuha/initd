import AppKit

/// The agentic editor: Edit ▸ Edit with Claude (⌘I) on lines of the file in front, the change peek in a file's gutter,
/// and Accept and Revert in the review, with their launch actions. The reader does the work
/// (ReaderViewController+Hunks.swift, FileViewController+InlineEdit.swift).
extension MainWindowController {
    /// Edit ▸ Edit with Claude (⌘I): the bar above the selected lines, or the caret's line. ⌘K is the palette, so
    /// this takes VS Code's inline chat key.
    @objc func editWithClaude(_ sender: Any?) {
        main.reveal(.reader)
        reader.startInlineEdit()
    }

    /// The agentic editor's part of `validateMenuItem`; nil for items that are not its.
    func validateInlineEditMenuItem(_ item: NSMenuItem) -> Bool? {
        guard item.action == #selector(editWithClaude(_:)) else { return nil }
        return main.overlay == nil && store.editorFolder != nil && main.visible.reader && reader.canInlineEdit
    }

    // MARK: Launch actions

    /// `inlineedit:<file>:<from>-<to>[|<instruction>]` opens the file, selects those lines and presses ⌘I; with an
    /// instruction it is sent as Return would (`-inlineEditFixture <file.json>` answers instead of the model).
    /// `inlineaccept`, `inlinereject`, `inlineretry` and `inlinesend:<text>` act as the bar's controls;
    /// `inlinereport:<file>` writes what the edit shows. `hunkpeek:<n>` opens the peek of the n-th change of the file
    /// in front (its gutter mark clicked), `hunkrevert:<n>` reverts that change, `hunknext` presses F7.
    /// `hunkreview:<scope>` opens the review; `reviewaccept:<n>` and `reviewrevert:<n>` press Accept and Revert on its
    /// n-th hunk (no confirmation).
    func inlineEditLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "inlineedit":
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            guard let spec = parts.first, let colon = spec.lastIndex(of: ":"), let repo = store.activeWorkingCopy else { break }
            let bounds = spec[spec.index(after: colon)...].split(separator: "-").compactMap { Int($0) }
            guard let from = bounds.first else { break }
            let to = bounds.count > 1 ? bounds[1] : from
            let file = repo.url.appendingPathComponent(String(spec[..<colon]))
            NotificationCenter.default.post(name: .openFile, object: file, userInfo: ["keep": true, "line": from])
            whenEditable(file.path) { [weak self] in
                guard let self else { return }
                let text = self.reader.document.textView
                let string = text.string as NSString
                let start = FileViewController.start(ofLine: from, in: string)
                let end = FileViewController.start(ofLine: to + 1, in: string)
                text.setSelectedRange(NSRange(location: start, length: max(0, end - start)))
                self.window?.makeFirstResponder(text)
                self.editWithClaude(nil)
                guard parts.count > 1 else { return }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak self] in
                    self?.reader.document.inlineEdit?.bar.input.field.stringValue = parts[1]
                    self?.reader.document.askInlineEdit(parts[1])
                }
            }
        case "inlineaccept", "inlinereject", "inlineretry":
            // Once there is a proposal to act on (the call may still be running).
            waitFor({ [weak self] in self?.reader.document.inlineEdit?.proposal != nil }) { [weak self] in
                guard let document = self?.reader.document else { return }
                switch name {
                case "inlineaccept": document.acceptInlineEdit()
                case "inlinereject": document.escapeInlineEdit()
                default: document.retryInlineEdit()
                }
            }
        case "inlinesend": reader.document.askInlineEdit(argument)
        case "inlinereport": // "inlinereport:<file>[|<seconds>]": a moment later, so the call can answer first
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            DispatchQueue.main.asyncAfter(deadline: .now() + (parts.count > 1 ? Double(parts[1]) ?? 0 : 0)) { [weak self] in
                guard let self, let path = parts.first else { return }
                let report = self.reader.document.inlineEditReport + "\n--- editor\n" + self.reader.document.textView.string
                try? report.write(toFile: path, atomically: true, encoding: .utf8)
            }
        case "hunkpeek", "hunkrevert":
            let index = max(1, Int(argument) ?? 1) - 1
            whenChangesKnown { [weak self] in
                if name == "hunkpeek" { self?.reader.showHunkPeek(index: index, moveCaret: true) } else { self?.reader.revertGutterHunk(index) }
            }
        case "hunknext": whenChangesKnown { [weak self] in self?.nextChange(nil) }
        case "hunkreview": // "hunkreview:uncommitted|branch": the review at once, without waiting for a turn as `review:` does
            openReview(chat.latestRecord, scope: ReviewScope(rawValue: argument) ?? .uncommitted)
        case "reviewaccept", "reviewrevert":
            let index = max(1, Int(argument) ?? 1) - 1
            waitFor({ [weak self] in self?.reader.reviewModel?.hunkKeys.isEmpty == false }) { [weak self] in
                if name == "reviewaccept" { self?.reader.acceptReviewHunk(index, accepted: true) } else { self?.reader.revertHunk(index, confirm: false) }
            }
        default: return false
        }
        return true
    }

    /// Runs `step` once the file is in front and can be edited (it may still be loading), or after ten seconds.
    private func whenEditable(_ path: String, _ step: @escaping () -> Void) {
        let normal = ReaderPaths.normal(path)
        waitFor({ [weak self] in self?.reader.document.buffer?.path == normal && self?.reader.active?.path == normal }, step)
    }

    /// Runs `step` once the file in front has had its changes against the last commit worked out.
    private func whenChangesKnown(_ step: @escaping () -> Void) {
        waitFor({ [weak self] in self?.reader.gutterHunks != nil }, step)
    }

    private func waitFor(_ ready: @escaping () -> Bool, waited: TimeInterval = 0, _ step: @escaping () -> Void) {
        guard ready() || waited >= 10 else {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { [weak self] in self?.waitFor(ready, waited: waited + 0.2, step) }
            return
        }
        step()
    }
}
