import AppKit

/// Reading files and diffs: tab and history commands, the status bar toggle, and their launch actions.
extension MainWindowController {
    // MARK: Actions

    /// File ▸ Close Tab (⌘W). In another window (Settings) it closes that window instead.
    @objc func closeReaderTab(_ sender: Any?) {
        if let key = NSApp.keyWindow, key !== window {
            key.performClose(sender)
            return
        }
        reader.closeActive()
    }

    @objc func closeOtherReaderTabs(_ sender: Any?) { reader.closeOthers() }

    @objc func reopenClosedReaderTab(_ sender: Any?) {
        main.reveal(.reader)
        reader.reopenClosed()
    }

    /// File ▸ Keep Tab Open: the preview tab stays when the next file opens.
    @objc func keepReaderTabOpen(_ sender: Any?) { reader.keepActive() }

    /// File ▸ Save (⌘S): the file in front, if it has unsaved edits.
    @objc func saveReaderTab(_ sender: Any?) {
        if reader.hasTabs { reader.saveActive() }
        else if main.overlay == nil { editor.scratch.save(in: reader) }
    }

    /// Before quitting: Save / Don't Save / Cancel when files have unsaved edits. `reply(true)` lets the app quit.
    func confirmQuit(_ reply: @escaping (Bool) -> Void) {
        let unsaved = reader.unsavedBuffers
        guard !unsaved.isEmpty else { return reply(true) }
        reader.askToSave(unsaved, done: reply)
    }

    @objc func goBackInReader(_ sender: Any?) {
        main.reveal(.reader)
        reader.goBack()
    }

    @objc func goForwardInReader(_ sender: Any?) {
        main.reveal(.reader)
        reader.goForward()
    }

    @objc func showNextReaderTab(_ sender: Any?) {
        main.reveal(.reader)
        reader.cycle(by: 1)
    }

    @objc func showPreviousReaderTab(_ sender: Any?) {
        main.reveal(.reader)
        reader.cycle(by: -1)
    }

    /// Go ▸ Move Tab Left / Right: the active tab swaps with its neighbour, as dragging it one place would.
    @objc func moveReaderTabLeft(_ sender: Any?) { reader.moveActive(by: -1) }
    @objc func moveReaderTabRight(_ sender: Any?) { reader.moveActive(by: 1) }

    /// View ▸ Reader Only: hide the conversation while reading, or switch between the two when only one fits.
    @objc func toggleReaderOnly(_ sender: Any?) {
        main.toggleReaderOnly()
    }

    /// View ▸ Show Status Bar.
    @objc func toggleStatusBar(_ sender: Any?) {
        root.showsStatusBar.toggle()
        UserDefaults.standard.set(root.showsStatusBar, forKey: "showStatusBar")
    }

    /// View ▸ Word Wrap (⌥Z) and the breadcrumb's "Wrap": code wraps at the edge or runs on. One setting for all
    /// code, kept between launches; prose and markdown always wrap.
    @objc func toggleWordWrap(_ sender: Any?) {
        CodeLayout.toggleWrap()
    }

    /// Go ▸ Next Change (F7) and Previous Change (⇧F7), and the diff bar's arrows: the diff in front's changes; in
    /// the merge view, its conflicts (MainWindowController+Merge.swift).
    @objc func nextChange(_ sender: Any?) {
        if let merge = mergeInFront { return merge.moveToConflict(forward: true) }
        reader.moveToChange(forward: true)
    }

    @objc func previousChange(_ sender: Any?) {
        if let merge = mergeInFront { return merge.moveToConflict(forward: false) }
        reader.moveToChange(forward: false)
    }

    /// View ▸ Markdown Source: the markdown file in front as its own text, or rendered again.
    @objc func toggleMarkdownSource(_ sender: Any?) {
        reader.setMarkdownMode(MarkdownMode.current == .source ? .preview : .source)
    }

    /// A localhost link in a markdown file opens beside the app, as a script's local address does.
    func openInSideBrowser(_ url: URL) {
        browser.load(url.absoluteString)
        showTool(.browser)
    }

    // MARK: Menu enabling

    /// True while the reader's tabs are on screen.
    private var readerInView: Bool { main.overlay == nil && store.editorFolder != nil && main.visible.reader }
    /// True while the repo in front has tabs, shown or not.
    private var readerHasTabs: Bool { main.overlay == nil && store.editorFolder != nil && reader.hasTabs }

    /// The reader's part of `validateMenuItem`; nil for items that are not the reader's.
    func validateReaderMenuItem(_ item: NSMenuItem) -> Bool? {
        switch item.action {
        case #selector(askAboutReader(_:)):
            return readerInView && reader.active != nil
        case #selector(closeReaderTab(_:)):
            if let key = NSApp.keyWindow, key !== window { return true }
            return readerInView
        case #selector(closeOtherReaderTabs(_:)):
            return readerInView && reader.tabCount > 1
        case #selector(reopenClosedReaderTab(_:)):
            return main.overlay == nil && store.editorFolder != nil && reader.canReopen
        case #selector(keepReaderTabOpen(_:)):
            return readerInView && reader.activeIsPreview
        case #selector(saveReaderTab(_:)):
            return reader.hasTabs ? readerInView && reader.canSaveActive : main.overlay == nil && editor.scratch.canSave
        case #selector(goBackInReader(_:)):
            return readerHasTabs && reader.canGoBack
        case #selector(goForwardInReader(_:)):
            return readerHasTabs && reader.canGoForward
        case #selector(showNextReaderTab(_:)), #selector(showPreviousReaderTab(_:)):
            return readerHasTabs && reader.tabCount > 1
        case #selector(moveReaderTabLeft(_:)):
            return readerInView && (reader.activeTabIndex ?? 0) > 0
        case #selector(moveReaderTabRight(_:)):
            return readerInView && reader.activeTabIndex.map { $0 < reader.tabCount - 1 } ?? false
        case #selector(toggleReaderOnly(_:)):
            item.state = main.conversationHidden ? .on : .off
            return readerHasTabs
        case #selector(toggleStatusBar(_:)):
            item.state = root.showsStatusBar ? .on : .off
            return true
        case #selector(toggleWordWrap(_:)):
            item.state = CodeLayout.wrapsCode ? .on : .off
            return readerInView && reader.canToggleWrap
        case #selector(nextChange(_:)):
            return readerInView && (reader.canMoveToChange(forward: true) || mergeInFront?.canMoveToConflict == true)
        case #selector(previousChange(_:)):
            return readerInView && (reader.canMoveToChange(forward: false) || mergeInFront?.canMoveToConflict == true)
        case #selector(toggleMarkdownSource(_:)):
            item.state = MarkdownMode.current == .source ? .on : .off
            return readerInView && reader.showsMarkdown
        default:
            return nil
        }
    }

    // MARK: Launch actions

    /// The first visible view whose accessibility label is `label` (case-insensitive).
    private static func find(_ label: String, in view: NSView) -> NSView? {
        if !view.isHiddenOrHasHiddenAncestor, view.accessibilityLabel()?.caseInsensitiveCompare(label) == .orderedSame { return view }
        for child in view.subviews {
            if let found = find(label, in: child) { return found }
        }
        return nil
    }

    /// A file's diff at some revision (a commit, two branches, a pull request) in the editor, read-only. The working
    /// copy is named rather than found from the path: a file the revision adds or deletes need not be on disk.
    func openRevisionDiff(_ subject: DiffSubject, in repo: Repo) {
        // A session's worktree is not one of the repos: its repo is selected already.
        if store.selectedID != repo.id, store.repos.contains(where: { $0.id == repo.id }) { store.selectedID = repo.id }
        main.reveal(.reader)
        reader.open(.compare, path: ReaderPaths.normal(repo.url.appendingPathComponent(subject.file).path), in: repo, keep: false, compare: subject)
    }

    /// `file:<path>` and `preview:<path>` open a preview tab, as a click in the tree does; `tabs:<a>,<b>` opens
    /// kept tabs with the last in front; `diff:<path>` the changes in a file; `line:<path>:<n>` and
    /// `anchor:<path>#<heading>` open at a place. `back`, `forward`, `closetab`, `closeall`, `nexttab`, `reopen`, `keep`,
    /// `readeronly` and `conversation` act as their menu items do; `readermenus` notes which of them are enabled.
    /// `claudechanged:<path>` marks a file as changed by Claude. `press:<label>` presses an AppKit control by its accessibility label, and
    /// `snapshot:[<seconds>|]<file.png>` draws the window into a file: both for when the display is asleep or the
    /// accessibility API cannot see into a background window. `statusdemo` fills Claude's status bar slots.
    func readerLaunchAction(_ name: String, _ argument: String) -> Bool {
        let repo = UserDefaults.standard.string(forKey: "repo") == nil ? store.editorFolder : store.activeWorkingCopy
        func url(_ path: String) -> URL? { repo.map { $0.url.appendingPathComponent(path) } }
        switch name {
        case "file", "preview":
            guard !argument.isEmpty, let file = url(argument) else { break }
            NotificationCenter.default.post(name: .openFile, object: file)
        case "tabs":
            for path in argument.split(separator: ",") {
                guard let file = url(String(path)) else { continue }
                NotificationCenter.default.post(name: .openFile, object: file, userInfo: ["keep": true])
            }
        case "diff":
            guard !argument.isEmpty else { break }
            NotificationCenter.default.post(name: .openDiff, object: argument)
        case "line":
            guard let colon = argument.lastIndex(of: ":"), let line = Int(argument[argument.index(after: colon)...]), let file = url(String(argument[..<colon])) else { break }
            NotificationCenter.default.post(name: .openFile, object: file, userInfo: ["keep": true, "line": line])
        case "anchor":
            let parts = argument.split(separator: "#", maxSplits: 1).map(String.init)
            guard parts.count == 2, let file = url(parts[0]) else { break }
            NotificationCenter.default.post(name: .openFile, object: file, userInfo: ["keep": true, "anchor": parts[1]])
        case "back": goBackInReader(nil)
        case "forward": goForwardInReader(nil)
        case "closetab": reader.closeActive()
        case "closeall": reader.closeAll()
        case "nexttab": showNextReaderTab(nil)
        case "movetab": // "movetab:left", "movetab:right" (the menu items) or "movetab:<from>,<to>" (what a drop does)
            switch argument {
            case "left": moveReaderTabLeft(nil)
            case "right": moveReaderTabRight(nil)
            default:
                let parts = argument.split(separator: ",").compactMap { Int($0) }
                if parts.count == 2 { reader.move(from: parts[0], to: parts[1]) }
            }
        case "tabdrag": // "tabdrag:<tab>,<gap>": a drag held mid-way, the tab dimmed and the line at gap 0…count
            let parts = argument.split(separator: ",").compactMap { Int($0) }
            if parts.count == 2 { reader.previewDrag(source: parts[0], gap: parts[1]) }
        case "reopen": reopenClosedReaderTab(nil)
        case "keep": keepReaderTabOpen(nil)
        case "readeronly": toggleReaderOnly(nil)
        case "conversation": main.reveal(.conversation)
        case "claudechanged":
            guard let file = url(argument) else { break }
            NotificationCenter.default.post(name: .claudeChangedFiles, object: [file])
        case "press":
            // Presses an AppKit control in this window by its accessibility label, as scripts/press.swift would,
            // for when the accessibility API cannot see into the window (a window opened in the background).
            guard let root = window?.contentView, let control = Self.find(argument, in: root) else {
                NSLog("initd: nothing labelled %@", argument)
                break
            }
            if let button = control as? NSButton { button.performClick(nil) } else { _ = control.accessibilityPerformPress() }
        case "snapshot":
            // "snapshot:<file.png>" or "snapshot:<seconds>|<file.png>": draws the window into a PNG a moment (or
            // that many seconds) later, without the screen. For checks while the display is asleep, when
            // screencapture only gets black.
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            let delay = parts.count == 2 ? Double(parts[0]) ?? 2 : 2
            let path = parts.last ?? argument
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
                guard let frame = self?.window?.contentView?.superview else { return }
                guard let rep = frame.bitmapImageRepForCachingDisplay(in: frame.bounds) else { return }
                frame.cacheDisplay(in: frame.bounds, to: rep)
                try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
            }
        case "readermenus": // the menu bar cannot be pictured: say which reader commands are enabled now
            let commands: [(String, Selector)] = [
                ("Close Tab", #selector(closeReaderTab(_:))), ("Close Other Tabs", #selector(closeOtherReaderTabs(_:))),
                ("Reopen Closed Tab", #selector(reopenClosedReaderTab(_:))), ("Keep Tab Open", #selector(keepReaderTabOpen(_:))),
                ("Back", #selector(goBackInReader(_:))), ("Forward", #selector(goForwardInReader(_:))),
                ("Next Tab", #selector(showNextReaderTab(_:))), ("Reader Only", #selector(toggleReaderOnly(_:))),
                ("Move Tab Left", #selector(moveReaderTabLeft(_:))), ("Move Tab Right", #selector(moveReaderTabRight(_:))),
            ]
            let enabled = commands.filter { validateMenuItem(NSMenuItem(title: $0.0, action: $0.1, keyEquivalent: "")) }.map(\.0)
            chat.appendNote("Enabled: " + (enabled.isEmpty ? "none" : enabled.joined(separator: ", ")) + ".")
        case "statusdemo":
            status.claude = .waiting
            status.model = "Opus"
            status.context = 0.62
            status.permissionMode = "Ask before edits"
        case "diffnext", "diffprev", "diffunfold":
            // A diff's F7 or ⇧F7 ("diffnext:2" presses it twice), or Expand all ("diffunfold"; "diffunfold:off" folds
            // again), once the diff in front has loaded.
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
                guard let self else { return }
                if name == "diffunfold" { self.reader.document.unfoldAll(argument != "off"); return }
                for _ in 0..<(Int(argument) ?? 1) { self.reader.moveToChange(forward: name == "diffnext") }
            }
        case "wrap": // "wrap:on" or "wrap:off" sets View ▸ Word Wrap; "wrap" flips it
            if argument.isEmpty || (argument == "on") != CodeLayout.wrapsCode { CodeLayout.toggleWrap() }
        case "markdown": // "markdown:source" or "markdown:preview", as the breadcrumb's switch does
            guard let mode = MarkdownMode(rawValue: argument) else { break }
            // The file may still be loading: wait until it is in front.
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in
                if self?.reader.showsMarkdown == true { self?.reader.setMarkdownMode(mode) } else { MarkdownMode.current = mode }
            }
        case "link": // "link:<href>": what clicking that link in the markdown file in front does
            guard let url = URL(string: argument) else { break }
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in _ = self?.reader.follow(url) }
        default: return editingLaunchAction(name, argument)
        }
        return true
    }

    // MARK: Editing launch actions

    /// Steps on the file being edited, run one after another in the order given, each once the file in front can
    /// be edited (it may still be loading) and a moment after the step before:
    /// `type:<text>` types as the keyboard would (`\n` is Return, `\t` Tab, `\b` ⇧Tab); `caret:<line>[:<column>]`;
    /// `save`; `editundo`; `editredo`; `editclose` (File ▸ Close Tab, asking about unsaved edits); `quit`; `wait:<seconds>`;
    /// `diskchange:<path>` (another program, as Claude would, rewrites the file with a line added); `editfind` and
    /// `editreplace` (the find bar, and with Replace); `editpress:<label>` (`press`, in turn); `editreport:<file>`
    /// (the buffer's state as text);
    /// `typebench:<file>` (types 200 characters into the middle of the file in front and writes the timings).
    private func editingLaunchAction(_ name: String, _ argument: String) -> Bool {
        let text = reader.document.textView
        switch name {
        case "type": queueEditStep { [weak self] in self?.typeForLaunch(argument) }
        case "caret":
            queueEditStep {
                let parts = argument.split(separator: ":").compactMap { Int($0) }
                guard let line = parts.first else { return }
                let string = text.string as NSString
                let start = FileViewController.start(ofLine: line, in: string)
                var contentEnd = 0
                string.getLineStart(nil, end: nil, contentsEnd: &contentEnd, for: NSRange(location: start, length: 0))
                let location = min(start + max(0, (parts.count > 1 ? parts[1] : 1) - 1), contentEnd)
                text.setSelectedRange(NSRange(location: min(location, string.length), length: 0))
                text.scrollRangeToVisible(text.selectedRange())
            }
        case "save": queueEditStep { [weak self] in self?.saveReaderTab(nil) }
        // Up the responder chain from the text, as Edit ▸ Undo goes when the text has focus.
        case "editundo": queueEditStep { _ = text.tryToPerform(Selector(("undo:")), with: nil) }
        case "editredo": queueEditStep { _ = text.tryToPerform(Selector(("redo:")), with: nil) }
        case "editclose": queueEditStep(needsFile: false) { [weak self] in self?.reader.closeActive() }
        case "quit": queueEditStep(needsFile: false) { NSApp.terminate(nil) }
        case "wait": queueEditStep(needsFile: false, after: Double(argument) ?? 1) {}
        case "diskchange":
            queueEditStep(needsFile: false) { [weak self] in
                guard let file = self?.store.activeWorkingCopy?.url.appendingPathComponent(argument),
                      let old = try? Data(contentsOf: file) else { return }
                // A new file renamed over the old one, as Claude's edits and most editors save.
                try? (old + Data("// Changed on disk by another program\n".utf8)).write(to: file, options: .atomic)
            }
        case "editfind", "editreplace":
            queueEditStep { [weak self] in
                self?.window?.makeFirstResponder(text)
                let item = NSMenuItem()
                item.tag = (name == "editfind" ? NSTextFinder.Action.showFindInterface : .showReplaceInterface).rawValue
                text.performFindPanelAction(item)
            }
        case "editreport": queueEditStep(needsFile: false) { [weak self] in self?.writeEditReport(to: argument) }
        case "editpress": queueEditStep(needsFile: false) { [weak self] in _ = self?.readerLaunchAction("press", argument) } // `press`, in turn
        case "typebench": queueEditStep { [weak self] in self?.typeBenchmark(to: argument) }
        default: return false
        }
        return true
    }

    /// Also used by the code-editing steps (`codeEditingLaunchAction`), so all of them run in one queue, in order.
    func queueEditStep(needsFile: Bool = true, after pause: TimeInterval = 0.4, _ step: @escaping () -> Void) {
        EditSteps.queue.append((needsFile, pause, step))
        runEditSteps()
    }

    private func runEditSteps(waited: TimeInterval = 0) {
        guard !EditSteps.running, let next = EditSteps.queue.first else { return }
        // The file may still be loading: wait for it (up to ten seconds), then go on regardless.
        let editing = reader.document.buffer.map { $0.path == reader.active?.path } ?? false
        if next.needsFile, !editing, waited < 10 {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { [weak self] in self?.runEditSteps(waited: waited + 0.2) }
            return
        }
        EditSteps.queue.removeFirst()
        EditSteps.running = true
        next.step()
        DispatchQueue.main.asyncAfter(deadline: .now() + next.pause) { [weak self] in
            EditSteps.running = false
            self?.runEditSteps()
        }
    }

    /// Types into the file in front through the text view's own input path, so undo, colours and indentation
    /// behave as with the keyboard.
    private func typeForLaunch(_ input: String) {
        let text = reader.document.textView
        window?.makeFirstResponder(text)
        var characters = Array(input)[...]
        while let character = characters.popFirst() {
            if character == "\\", let code = characters.first, let command = Self.typedCommands[code] {
                characters.removeFirst()
                text.doCommand(by: command)
            } else {
                text.insertText(String(character), replacementRange: text.selectedRange())
            }
        }
    }

    private static let typedCommands: [Character: Selector] = [
        "n": #selector(NSResponder.insertNewline(_:)), "t": #selector(NSResponder.insertTab(_:)), "b": #selector(NSResponder.insertBacktab(_:)),
    ]

    /// What the file in front holds now, as text: for checking edits, saves and undo without a picture.
    private func writeEditReport(to path: String) {
        let tab = reader.active
        let buffer = tab.flatMap { reader.buffers[$0.path] }
        var lines = ["tab: \(tab?.name ?? "none")", "editable: \(reader.document.buffer != nil)"]
        let view = reader.document.textView
        if let container = view.textContainer {
            lines.append("layout: container \(Int(min(container.size.width, 99_999))) wide, tracks \(container.widthTracksTextView), "
                + "view \(Int(view.frame.width)) wide, resizes \(view.isHorizontallyResizable), wraps setting \(CodeLayout.wrapsCode)")
        }
        if let buffer {
            lines += [
                "unsaved: \(buffer.isDirty)", "conflict: \(buffer.conflict.map { "\($0)" } ?? "none")",
                "undo: \(buffer.undo.canUndo), redo: \(buffer.undo.canRedo)",
                "indent: \(buffer.indent.usesTabs ? "tabs" : "\(buffer.indent.width) spaces"), line ending: \(buffer.format.lineEnding), "
                    + "final line break: \(buffer.format.endsWithLineBreak)",
                "--- editor (first 12 lines)", buffer.storage.string.components(separatedBy: "\n").prefix(12).joined(separator: "\n"),
            ]
        }
        if let tab, let disk = try? String(contentsOfFile: tab.path, encoding: .utf8) {
            lines += ["--- disk (first 12 lines)", disk.components(separatedBy: "\n").prefix(12).joined(separator: "\n")]
        }
        lines.append("--- tabs: " + reader.state.tabs.map(\.name).joined(separator: ", "))
        try? lines.joined(separator: "\n").write(toFile: path, atomically: true, encoding: .utf8)
    }

    /// Types 200 characters (a Return every 40) into the middle of the file in front, one per run of the main
    /// loop, and writes how long each took: the edit with layout and drawing, and the whole turn of the loop with
    /// the work queued behind it (line numbers, the unsaved check). Then times one full colour pass of the file.
    private func typeBenchmark(to path: String) {
        let text = reader.document.textView
        guard let buffer = reader.document.buffer else { return }
        window?.makeFirstResponder(text)
        let string = text.string as NSString
        let middle = string.lineRange(for: NSRange(location: string.length / 2, length: 0))
        text.setSelectedRange(NSRange(location: NSMaxRange(middle) - 1, length: 0))
        text.scrollRangeToVisible(text.selectedRange())
        var edits: [Double] = []
        var turns: [Double] = []
        var turnStart = CACurrentMediaTime()
        func step(_ index: Int) {
            let now = CACurrentMediaTime()
            if index > 0 { turns.append(now - turnStart) }
            turnStart = now
            guard index < 200 else { return finish() }
            if index % 40 == 39 { text.doCommand(by: #selector(NSResponder.insertNewline(_:))) } else { text.insertText("x", replacementRange: text.selectedRange()) }
            text.displayIfNeeded()
            text.enclosingScrollView?.verticalRulerView?.displayIfNeeded()
            edits.append(CACurrentMediaTime() - now)
            DispatchQueue.main.async { step(index + 1) }
        }
        func finish() {
            let snapshot = (buffer.storage.string as NSString).copy() as! NSString
            let start = CACurrentMediaTime()
            let tokens = buffer.language.map { Tokenizer.tokens(in: snapshot, language: $0) } ?? []
            let pass = CACurrentMediaTime() - start
            // What opening the tab costs the main thread for the buffer: reading the format, indentation, the copy.
            let data = (try? Data(contentsOf: URL(fileURLWithPath: buffer.path))) ?? Data()
            let opening = CACurrentMediaTime()
            _ = EditBuffer(path: buffer.path, data: data, shown: buffer.storage, attributes: ReaderDocument.codeAttributes)
            let open = CACurrentMediaTime() - opening
            // The parts, each averaged over ten runs, to see where a keystroke and an open go.
            func average(_ work: () -> Void) -> String {
                let start = CACurrentMediaTime()
                for _ in 0..<10 { work() }
                return String(format: "%.2f", (CACurrentMediaTime() - start) * 100)
            }
            let caret = text.selectedRange().location
            let string = buffer.storage.string as NSString
            let index = LineIndex(string as String)
            let parts = [
                "status bar line and column, from the line index: " + average { _ = TextSelection(in: string, lines: index, location: caret, length: 0) },
                "line numbers after one typed character: " + average {
                    var lines = index
                    lines.update(edited: NSRange(location: caret, length: 1), changeInLength: 0, in: string)
                },
                "(before: line numbers read again in full: " + average { _ = LineIndex(string as String) } + ")",
                "insert one character, no drawing: " + average { text.insertText("y", replacementRange: text.selectedRange()) },
                "insert one character and draw: " + average {
                    text.insertText("z", replacementRange: text.selectedRange())
                    text.displayIfNeeded()
                },
                "read the file's format: " + average { _ = TextFileFormat.read(data) },
                "copy the coloured text into a storage: " + average { _ = NSTextStorage(attributedString: buffer.storage) },
            ]
            func ms(_ values: [Double], _ quantile: Double) -> String {
                let sorted = values.sorted()
                guard !sorted.isEmpty else { return "-" }
                return String(format: "%.2f", sorted[min(sorted.count - 1, Int(Double(sorted.count) * quantile))] * 1000)
            }
            let report = [
                "file: \(reader.active?.name ?? "?"), \(snapshot.length) UTF-16 units, \(LineIndex(snapshot as String).lineCount(length: snapshot.length)) lines, \(tokens.count) tokens",
                "edit + layout + draw (ms): median \(ms(edits, 0.5)), p95 \(ms(edits, 0.95)), max \(ms(edits, 1))",
                "whole main-loop turn (ms): median \(ms(turns, 0.5)), p95 \(ms(turns, 0.95)), max \(ms(turns, 1))",
                String(format: "full colour pass, off the main thread (ms): %.1f", pass * 1000),
                String(format: "making the edit buffer when the tab opens, main thread (ms): %.1f", open * 1000),
                "parts (ms each):",
            ] + parts.map { "  " + $0 }
            try? report.joined(separator: "\n").write(toFile: path, atomically: true, encoding: .utf8)
        }
        step(0)
    }
}

/// The queue behind the editing launch actions.
private enum EditSteps {
    static var queue: [(needsFile: Bool, pause: TimeInterval, step: () -> Void)] = []
    static var running = false
}
