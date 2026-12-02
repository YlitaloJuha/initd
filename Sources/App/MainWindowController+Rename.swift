import AppKit

/// Refactor ▸ Rename… (⇧F6), JetBrains' Rename without a language server: the name at the caret, a field under it for
/// the new name (`RenameField`), every place found across the repo and judged by Claude, and a preview in the Usages
/// tool window (`RenamePanel`) where each place shows as its change and can be left out before anything is written.
/// The rules are `Core/Rename.swift`; the state `RenameModel`; the writing `MultiFileEdit`, shared with Replace in Files.
///
/// Launch actions (each runs once the one before it has; all but the first three, `renamestop` and the pictures also
/// wait until the places are found, Claude has answered and any writing is done):
///   rename:<path>:<line>:<col>[|<new name>]  opens the file, puts the caret there (1-based) and presses ⇧F6; with a
///                                            new name, types it and presses Return (`-renameFixture <file.json>`
///                                            answers for Claude, `-renameFixtureDelay <seconds>` holds the check)
///   renametype:<text>, renamesubmit, renameescape   type into the field, press Return, press Escape
///   renamefieldsnap:<file.png>, renamesnap:<file.png>   the field, or the window, drawn into a file
///   renametoggle:<n>, renamefile:<n>         the n-th place's tick box (in the list's order), the n-th file's box
///   renameopen:<n>                           the n-th place clicked: its line in the editor
///   renamestop, renameask                    Stop Claude's check; Check with Claude
///   renameapply, renameundo, renamecancel    Rename, Undo, Cancel (Close once renamed)
///   renamereport:<file>                      the field and the preview as text
///   renameprompt:<file>                      what Claude's check asks, word for word
///   renamewait:<seconds>                     the next step waits
extension MainWindowController {
    func wireRename() {
        rename.buffers = { [weak self] in self?.reader.buffers ?? [:] }
        rename.save = { [weak self] buffer, action in self?.reader.save(buffer, as: action) ?? false }
        rename.openPlace = { [weak self] place, name in
            self?.openUsage(UsageHit(path: place.path, line: place.line, text: place.text, column: place.column), word: name)
        }
        rename.onClose = { [weak self] in self?.restoreBottomAfterRename() }
        // The declarations moved: the index reads the changed files again.
        rename.onWritten = { [weak self] _ in self?.refreshSymbolIndex(maxAge: 0) }
    }

    /// Refactor ▸ Rename… (⇧F6): the name at the caret, in a file being edited.
    @objc func renameSymbol(_ sender: Any?) {
        guard let repo = store.activeWorkingCopy, let tab = reader.active, tab.kind == .file, reader.document.showsCode,
              reader.document.buffer != nil, let (name, range) = reader.document.nameAtCaret, !CodeWords.isKeyword(name) else { return NSSound.beep() }
        let rootPath = ReaderPaths.normal(repo.url.path)
        guard let path = ReaderPaths.relative(tab.path, to: rootPath) else { return NSSound.beep() }
        let text = reader.document.textView.string as NSString
        let starts = RenamePlaces.lineStarts(text)
        // The last line that starts at or before the name.
        var low = 0, high = starts.count - 1
        while low < high {
            let middle = (low + high + 1) / 2
            if starts[middle] <= range.location { low = middle } else { high = middle - 1 }
        }
        var open: [String: String] = [:]
        for (absolute, buffer) in reader.buffers {
            if let relative = ReaderPaths.relative(absolute, to: rootPath) { open[relative] = buffer.storage.string }
        }
        open[path] = text as String
        rename.begin(name: name, root: repo.url, skipping: paletteContext.skipping, open: open,
                     picked: (path, low + 1, range.location - starts[low]))
        RenameField.shared.show(for: rename, under: reader.document.screenRect(of: range), in: window) { [weak self] newName in
            self?.previewRename(newName)
        }
    }

    /// Return in the field: the preview below the conversation, in the Usages tool window.
    private func previewRename(_ newName: String) {
        guard rename.submit(newName) else { return }
        // A rename started over another one's preview keeps what that one took the place of.
        if !rename.tookBottom {
            rename.tookBottom = !tools.layout.isShown(.usages)
            rename.bottomBefore = tools.layout[.bottom]
        }
        showTool(.usages)
    }

    /// The rename ended: the bottom tool window goes back to what it showed before the preview took it.
    private func restoreBottomAfterRename() {
        guard rename.tookBottom, tools.layout.isShown(.usages) else { return }
        rename.tookBottom = false
        if let before = rename.bottomBefore { showTool(before) } else { tools.layout.hide(.bottom) }
    }

    /// Rename's part of `validateMenuItem`; nil for items that are not its.
    func validateRenameMenuItem(_ item: NSMenuItem) -> Bool? {
        guard item.action == #selector(renameSymbol(_:)) else { return nil }
        return main.overlay == nil && store.activeWorkingCopy != nil && main.visible.reader && reader.active?.kind == .file
            && reader.document.buffer != nil && !reader.document.isInlineEditing && rename.stage != .applying
            && reader.document.nameAtCaret.map { !CodeWords.isKeyword($0.name) } == true
    }

    // MARK: Launch actions

    func renameLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "rename":
            // "rename:src/cart.ts:1:17|lineSubtotal"
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            let spec = (parts.first ?? "").split(separator: ":").map(String.init)
            guard spec.count == 3, let line = Int(spec[1]), let column = Int(spec[2]), let repo = store.activeWorkingCopy else { return true }
            let file = repo.url.appendingPathComponent(spec[0])
            renameStep {
                NotificationCenter.default.post(name: .openFile, object: file, userInfo: ["keep": true, PaletteOpen.lineKey: line])
                await self.editable(ReaderPaths.normal(file.path))
                let text = self.reader.document.textView
                let start = FileViewController.start(ofLine: line, in: text.string as NSString)
                text.setSelectedRange(NSRange(location: min(start + max(0, column - 1), (text.string as NSString).length), length: 0))
                text.scrollRangeToVisible(text.selectedRange())
                self.window?.makeFirstResponder(text)
                self.renameSymbol(nil)
                await self.renameSettled()
                guard parts.count > 1 else { return }
                RenameField.shared.type(parts[1])
                RenameField.shared.submit()
                // Not waiting for Claude: a picture can catch the check under way (`renamesnap`).
                try? await Task.sleep(nanoseconds: 300_000_000)
            }
        case "renametype":
            renameStep { RenameField.shared.type(argument) }
        case "renamesubmit":
            renameStep {
                RenameField.shared.submit()
                try? await Task.sleep(nanoseconds: 300_000_000)
            }
        case "renameescape":
            renameStep { RenameField.shared.close(cancelling: true) }
        case "renamefieldsnap":
            renameStep { RenameField.shared.snapshot(to: argument) }
        case "renamesnap":
            // "renamesnap:<file.png>": the window drawn into a file now, whatever is under way.
            renameStep {
                guard let frame = self.window?.contentView?.superview, let rep = frame.bitmapImageRepForCachingDisplay(in: frame.bounds) else { return }
                frame.cacheDisplay(in: frame.bounds, to: rep)
                try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: argument))
            }
        case "renametoggle", "renamefile", "renameopen":
            let number = max(1, Int(argument) ?? 1)
            renameStep {
                await self.renameSettled()
                if name == "renamefile" {
                    if self.rename.files.indices.contains(number - 1) { self.rename.toggle(file: self.rename.files[number - 1]) }
                } else if let place = self.rename.place(number) {
                    if name == "renametoggle" { self.rename.toggle(place) } else { self.rename.open(place) }
                }
                if name == "renameopen" { try? await Task.sleep(nanoseconds: 800_000_000) }
            }
        case "renamestop":
            renameStep { self.rename.stopCheck() }
        case "renameask":
            renameStep {
                await self.renameSettled()
                self.rename.askClaude()
                await self.renameSettled()
            }
        case "renameapply", "renameundo", "renamecancel":
            renameStep {
                await self.renameSettled()
                switch name {
                case "renameapply": self.rename.apply()
                case "renameundo": self.rename.undo()
                default: self.rename.close()
                }
                await self.renameSettled()
            }
        case "renamereport":
            renameStep {
                await self.renameSettled()
                let refactor = NSApp.mainMenu?.items.first { $0.submenu?.title == "Refactor" }?.submenu
                let item = refactor?.items.first { $0.action == #selector(self.renameSymbol(_:)) }
                let menu = "menu Refactor ▸ Rename…: " + (item.map { self.validateMenuItem($0) ? "enabled" : "disabled" } ?? "missing") + "\n"
                let field = RenameField.shared.isVisible ? RenameField.shared.report() : ""
                try? (menu + field + self.rename.reportText()).write(toFile: argument, atomically: true, encoding: .utf8)
            }
        case "renameprompt":
            // "renameprompt:<file>": what Claude's check is asked, word for word (empty when it is not asked).
            renameStep {
                await self.renameSettled()
                try? (self.rename.survey?.judge?.request.prompt ?? "").write(toFile: argument, atomically: true, encoding: .utf8)
            }
        case "renamewait":
            renameStep { try? await Task.sleep(nanoseconds: UInt64((Double(argument) ?? 1) * 1_000_000_000)) }
        default:
            return false
        }
        return true
    }

    /// Runs after the step before it has finished.
    private func renameStep(_ step: @escaping @MainActor () async -> Void) {
        let previous = RenameSteps.chain
        RenameSteps.chain = Task { @MainActor in
            await previous?.value
            await step()
        }
    }

    /// Waits (up to two minutes, a real check's time limit) while the places are found, Claude checks, or the rename
    /// or its undo writes.
    @MainActor private func renameSettled() async {
        try? await Task.sleep(nanoseconds: 200_000_000)
        for _ in 0..<1_200 where rename.working { try? await Task.sleep(nanoseconds: 100_000_000) }
    }

    /// Waits (up to ten seconds) until the file is in front, loaded and editable.
    @MainActor private func editable(_ path: String) async {
        for _ in 0..<100 {
            if reader.active?.path == path, reader.loaded?.id == reader.active?.id, reader.document.showsCode, reader.document.buffer?.path == path { return }
            try? await Task.sleep(nanoseconds: 100_000_000)
        }
    }
}

/// The rename launch actions' queue.
@MainActor
private enum RenameSteps {
    static var chain: Task<Void, Never>?
}
