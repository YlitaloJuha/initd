import AppKit

/// Everyday editing commands on the file in front: toggling comments, duplicating, deleting and moving lines, and
/// several carets. The shortcuts are JetBrains' (⌘/, ⌘D, ⌘⌫, ⌥⇧↑ ↓, ⌃G, ⌃⌘G) with VS Code's ⌥⌘↑ ↓ for a caret
/// above or below; the text view does the work (`CodeTextView`), the rules are in `Sources/Core`.
extension MainWindowController {
    /// The editor's text view while typing goes to a file being edited in it.
    private var focusedCode: CodeTextView? {
        guard main.overlay == nil, reader.document.buffer != nil else { return nil }
        let view = reader.document.codeView
        return view.hasKeyboard ? view : nil
    }

    @objc func toggleLineComment(_ sender: Any?) { focusedCode?.toggleLineComment() }
    @objc func duplicateLineOrSelection(_ sender: Any?) { focusedCode?.duplicateLines() }
    @objc func deleteLines(_ sender: Any?) { focusedCode?.deleteLines() }
    @objc func moveLinesUp(_ sender: Any?) { focusedCode?.moveLines(up: true) }
    @objc func moveLinesDown(_ sender: Any?) { focusedCode?.moveLines(up: false) }
    @objc func addNextOccurrence(_ sender: Any?) { focusedCode?.addNextOccurrence() }
    @objc func selectAllOccurrences(_ sender: Any?) { focusedCode?.selectAllOccurrences() }
    @objc func addCaretAbove(_ sender: Any?) { focusedCode?.addCaret(below: false) }
    @objc func addCaretBelow(_ sender: Any?) { focusedCode?.addCaret(below: true) }

    /// The editing commands' part of `validateMenuItem`: on only while a file being edited has the keyboard. (Off
    /// is not enough for ⌘⌫ and ⌥⇧↑ ↓ to keep their meaning elsewhere: `MainMenu` holds those keys only then.)
    func validateCodeEditingMenuItem(_ item: NSMenuItem) -> Bool? {
        switch item.action {
        case #selector(toggleLineComment(_:)):
            guard let code = focusedCode else { return false }
            return !code.commentTokens.isEmpty
        case #selector(duplicateLineOrSelection(_:)), #selector(deleteLines(_:)), #selector(moveLinesUp(_:)), #selector(moveLinesDown(_:)),
             #selector(addNextOccurrence(_:)), #selector(selectAllOccurrences(_:)), #selector(addCaretAbove(_:)), #selector(addCaretBelow(_:)):
            return focusedCode != nil
        default:
            return nil
        }
    }

    // MARK: Launch actions

    /// Steps on the file being edited, in turn with `type:`, `caret:` and the other editing steps:
    /// `edit:<command>` runs an Edit menu command as its shortcut would (comment, duplicate, deleteline, moveup,
    /// movedown, nextoccurrence, alloccurrences, caretabove, caretbelow) or presses a key at every caret (esc, and any
    /// text view command by name: `edit:deleteBackward`, `edit:moveLeftAndModifySelection`);
    /// `addcaret:<line>:<column>` is an ⌥-click there; `column:<line>:<column>-<line>:<column>` an ⌥-drag between the
    /// two; `selecttext:<line>:<column>-<line>:<column>` a selection; `editpaste:<text>` pastes (`\n` a line break)
    /// without touching the clipboard; `codereport:<file>` writes the carets, the matched brackets and the text.
    func codeEditingLaunchAction(_ name: String, _ argument: String) -> Bool {
        let code = reader.document.codeView
        switch name {
        case "edit":
            queueEditStep { [weak self] in
                guard let self else { return }
                self.window?.makeFirstResponder(code)
                let commands: [String: Selector] = [
                    "comment": #selector(toggleLineComment(_:)), "duplicate": #selector(duplicateLineOrSelection(_:)),
                    "deleteline": #selector(deleteLines(_:)), "moveup": #selector(moveLinesUp(_:)), "movedown": #selector(moveLinesDown(_:)),
                    "nextoccurrence": #selector(addNextOccurrence(_:)), "alloccurrences": #selector(selectAllOccurrences(_:)),
                    "caretabove": #selector(addCaretAbove(_:)), "caretbelow": #selector(addCaretBelow(_:)),
                ]
                if let action = commands[argument] {
                    // Through the menu's own enabling, as the shortcut goes.
                    let item = NSMenuItem(title: argument, action: action, keyEquivalent: "")
                    if self.validateMenuItem(item) { self.perform(action, with: nil) } else { NSLog("initd: %@ is not available now", argument) }
                } else if argument == "esc" {
                    code.doCommand(by: #selector(NSResponder.cancelOperation(_:)))
                } else {
                    code.doCommand(by: NSSelectorFromString(argument + ":"))
                }
            }
        case "addcaret":
            queueEditStep { [weak self] in
                self?.window?.makeFirstResponder(code)
                guard let at = Self.location(argument, in: code) else { return }
                code.toggleCaret(at: at)
            }
        case "column", "selecttext":
            queueEditStep { [weak self] in
                self?.window?.makeFirstResponder(code)
                let ends = argument.split(separator: "-").map(String.init)
                guard ends.count == 2, let from = Self.location(ends[0], in: code), let to = Self.location(ends[1], in: code) else { return }
                if name == "selecttext" {
                    code.setSelectedRange(NSRange(location: min(from, to), length: abs(to - from)))
                } else {
                    code.scrollRangeToVisible(NSRange(location: to, length: 0))
                    guard let start = Self.point(ends[0], in: code), let end = Self.point(ends[1], in: code) else { return }
                    code.selectColumn(from: start, to: end)
                }
            }
        case "editpaste":
            queueEditStep { [weak self] in
                self?.window?.makeFirstResponder(code)
                code.paste(argument.replacingOccurrences(of: "\\n", with: "\n"))
            }
        case "codereport":
            queueEditStep(needsFile: false) { [weak self] in
                guard let self else { return }
                let text = code.string as NSString
                func place(_ offset: Int) -> String {
                    let line = text.substring(to: min(offset, text.length)).components(separatedBy: "\n")
                    return "\(line.count):\(((line.last ?? "") as NSString).length + 1)"
                }
                let carets = code.hasSeveralCarets ? code.carets : [Caret(code.selectedRange())]
                let lines = [
                    "carets: " + carets.map { $0.isEmpty ? place($0.head) : "\(place($0.anchor))-\(place($0.head))" }.joined(separator: ", "),
                    "primary: \(code.primary)",
                    "matched brackets: " + code.matchedBrackets.map { place($0.location) }.joined(separator: ", "),
                    "undo: \(code.undoManager?.canUndo == true ? code.undoManager?.undoActionName ?? "" : "nothing")",
                    // Whether long lines can be scrolled to: the text's width against the visible width.
                    "width: \(Int(code.frame.width)) of \(Int(code.enclosingScrollView?.contentSize.width ?? 0)) visible"
                        + (code.enclosingScrollView?.hasHorizontalScroller == true ? ", scrolls sideways" : ", wraps"),
                    // The menu bar cannot be pictured: the Edit menu's editing items, their keys and whether they are on.
                    "menu: " + self.codeEditingMenuItems().map { item in
                        let flags = item.keyEquivalentModifierMask
                        let keys = (flags.contains(.control) ? "⌃" : "") + (flags.contains(.option) ? "⌥" : "") + (flags.contains(.shift) ? "⇧" : "")
                            + (flags.contains(.command) ? "⌘" : "")
                        let names: [String: String] = ["\u{7F}": "⌫", "\u{F700}": "↑", "\u{F701}": "↓"]
                        return "\(item.title) \(keys)\(names[item.keyEquivalent] ?? item.keyEquivalent.uppercased()) \(self.validateMenuItem(item) ? "on" : "off")"
                    }.joined(separator: "; "),
                    "menu keys: " + CodeEditingLog.keys.joined(separator: ", "),
                    "--- text", code.string,
                ]
                try? lines.joined(separator: "\n").write(toFile: argument, atomically: true, encoding: .utf8)
            }
        // "editormenu:<line>:<col>|<file>": the editor's right-click menu as if clicked there (the caret moves to it),
        // as text: each item, its keys and whether it is on. A context menu can't be pictured in the background.
        case "editormenu":
            queueEditStep(needsFile: false) { [weak self] in
                guard let self else { return }
                let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
                let place = parts[0].split(separator: ":").compactMap { Int($0) }
                let out = parts.count > 1 ? parts[1] : parts[0]
                if place.count == 2 {
                    let text = code.string as NSString
                    var offset = 0
                    for _ in 1..<max(place[0], 1) {
                        let next = text.range(of: "\n", range: NSRange(location: offset, length: text.length - offset))
                        guard next.location != NSNotFound else { break }
                        offset = NSMaxRange(next)
                    }
                    // As the right-click does: a click inside the selection keeps it.
                    let index = min(offset + place[1] - 1, text.length)
                    if !code.selectedRanges.map(\.rangeValue).contains(where: { $0.length > 0 && NSLocationInRange(index, $0) }) {
                        code.setSelectedRange(NSRange(location: index, length: 0))
                    }
                }
                self.window?.makeFirstResponder(code)
                let menu = CodeContextMenu.menu()
                let lines = menu.items.map { item -> String in
                    if item.isSeparatorItem { return "---" }
                    let keys = Self.keys(of: item).joined()
                    // Up the window's own chain: launched in the background no window is key, so NSApp finds none.
                    var responder: NSResponder? = self.window?.firstResponder
                    while let next = responder, let action = item.action, !next.responds(to: action) { responder = next.nextResponder }
                    let on = (responder as? NSMenuItemValidation)?.validateMenuItem(item)
                        ?? (responder as? NSUserInterfaceValidations)?.validateUserInterfaceItem(item) ?? (responder != nil)
                    return item.title + (keys.isEmpty ? "" : " " + keys) + (on ? "" : " (off)")
                }
                try? lines.joined(separator: "\n").appending("\n").write(toFile: out, atomically: true, encoding: .utf8)
            }
        case "codebench": queueEditStep { [weak self] in self?.codeBenchmark(to: argument) }
        case "menukey":
            // "menukey:cmd+delete", "menukey:opt+shift+up", "menukey:ctrl+g": the menu bar is offered that key, as
            // it is before the focused view sees it, to check the shortcuts match. Nothing is posted to the system.
            // "|composer" after it offers the key with the composer focused instead, where it must not be taken.
            queueEditStep { [weak self] in
                guard let self, let window = self.window else { return }
                let away = argument.hasSuffix("|composer")
                if away { self.focusComposer(nil) } else { window.makeFirstResponder(code) }
                let parts = argument.replacingOccurrences(of: "|composer", with: "").lowercased().split(separator: "+").map(String.init)
                var flags: NSEvent.ModifierFlags = []
                for part in parts.dropLast() {
                    switch part {
                    case "cmd": flags.insert(.command)
                    case "opt": flags.insert(.option)
                    case "shift": flags.insert(.shift)
                    case "ctrl": flags.insert(.control)
                    default: break
                    }
                }
                let keys: [String: (String, UInt16)] = ["delete": ("\u{7F}", 51), "up": ("\u{F700}", 126), "down": ("\u{F701}", 125),
                                                        "d": ("d", 2), "g": ("g", 5), "/": ("/", 44), "-": ("-", 44), "´": ("´", 24)]
                guard let (characters, keyCode) = parts.last.flatMap({ keys[$0] }),
                      let event = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                                                   windowNumber: window.windowNumber, context: nil, characters: characters,
                                                   charactersIgnoringModifiers: characters, isARepeat: false, keyCode: keyCode) else { return }
                // Once the menu has heard where the keyboard went (`CodeTextView.keyboardChanged`).
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) {
                    // Launched in the background there is no key window for the menu to find this controller through.
                    let items = self.codeEditingMenuItems()
                    items.forEach { $0.target = self }
                    let enabled = items.filter { self.validateMenuItem($0) }.count
                    let handled = NSApp.mainMenu?.performKeyEquivalent(with: event) ?? false
                    items.forEach { $0.target = nil }
                    CodeEditingLog.keys.append("\(argument) \(handled ? "taken by the menu" : "left to the focused view") (\(enabled) of \(items.count) on)")
                }
            }
        default:
            return false
        }
        return true
    }

    /// Times the heavy cases on the file in front, each with its layout and drawing: every occurrence of a common
    /// word selected, a character typed at all of them, its undo, the whole file commented and that undone, and a
    /// caret moved beside a bracket. Writes the milliseconds to `path`.
    private func codeBenchmark(to path: String) {
        let code = reader.document.codeView
        window?.makeFirstResponder(code)
        var report = ["file: \(reader.active?.name ?? "?"), \((code.string as NSString).length) UTF-16 units"]
        func time(_ name: String, _ work: () -> Void) {
            let start = CACurrentMediaTime()
            work()
            code.displayIfNeeded()
            code.enclosingScrollView?.verticalRulerView?.displayIfNeeded()
            report.append(String(format: "%@: %.1f ms", name, (CACurrentMediaTime() - start) * 1000))
        }
        let text = code.string as NSString
        let word = text.range(of: "net")
        code.setSelectedRange(NSRange(location: word.location + 1, length: 0))
        code.scrollRangeToVisible(code.selectedRange())
        code.displayIfNeeded()
        time("select all occurrences") { code.selectAllOccurrences() }
        report.append("carets: \(code.carets.count)")
        let rules = CACurrentMediaTime()
        let typed = MultiCaret.typing("x", in: code.string as NSString, carets: code.carets, primary: code.primary, pairs: .of(.typescript))
        _ = typed.merged(in: code.string as NSString)
        report.append(String(format: "  of which the rules and the merged text: %.1f ms", (CACurrentMediaTime() - rules) * 1000))
        time("type a character at every caret") { code.insertText("x", replacementRange: NSRange(location: NSNotFound, length: 0)) }
        time("Backspace at every caret") { code.doCommand(by: #selector(NSResponder.deleteBackward(_:))) }
        time("arrow right at every caret") { code.doCommand(by: #selector(NSResponder.moveRight(_:))) }
        time("undo") { code.undoManager?.undo() }
        time("Esc") { code.collapseCarets() }
        // The everyday case: twenty carets in the middle of the file.
        let middle = TextLines.bounds(at: (code.string as NSString).length / 2, in: code.string as NSString).start
        code.setSelectedRange(NSRange(location: middle + 4, length: 0))
        code.scrollRangeToVisible(code.selectedRange())
        code.displayIfNeeded()
        time("twenty carets, one below another") { for _ in 0..<19 { code.addCaret(below: true) } }
        time("type a character at twenty carets") { code.insertText("y", replacementRange: NSRange(location: NSNotFound, length: 0)) }
        time("type another") { code.insertText("z", replacementRange: NSRange(location: NSNotFound, length: 0)) }
        time("Backspace at twenty carets") { code.doCommand(by: #selector(NSResponder.deleteBackward(_:))) }
        time("move those lines down") { code.moveLines(up: false) }
        time("comment those lines") { code.toggleLineComment() }
        time("undo") { code.undoManager?.undo() }
        code.collapseCarets()
        code.setSelectedRange(NSRange(location: 0, length: (code.string as NSString).length))
        time("comment the whole file") { code.toggleLineComment() }
        time("undo") { code.undoManager?.undo() }
        let bracket = (code.string as NSString).range(of: "(")
        time("caret beside a bracket, with the match found") { code.setSelectedRange(NSRange(location: bracket.location + 1, length: 0)) }
        report.append("matched: \(code.matchedBrackets.map { "\($0.location)" }.joined(separator: ", "))")
        try? report.joined(separator: "\n").write(toFile: path, atomically: true, encoding: .utf8)
    }

    /// The editing commands' items in the menu bar, as installed.
    private func codeEditingMenuItems() -> [NSMenuItem] {
        let ours: Set<Selector> = [#selector(toggleLineComment(_:)), #selector(duplicateLineOrSelection(_:)), #selector(deleteLines(_:)),
                                   #selector(moveLinesUp(_:)), #selector(moveLinesDown(_:)), #selector(addNextOccurrence(_:)),
                                   #selector(selectAllOccurrences(_:)), #selector(addCaretAbove(_:)), #selector(addCaretBelow(_:))]
        let edit = NSApp.mainMenu?.items.compactMap(\.submenu).first { $0.title == "Edit" }
        return edit?.items.filter { $0.action.map(ours.contains) == true } ?? []
    }

    /// `<line>:<column>`, both from 1, as an offset in the text (the column clamped to the line).
    private static func location(_ place: String, in code: NSTextView) -> Int? {
        let parts = place.split(separator: ":").compactMap { Int($0) }
        guard let line = parts.first else { return nil }
        let text = code.string as NSString
        let bounds = TextLines.bounds(at: FileViewController.start(ofLine: line, in: text), in: text)
        return min(bounds.start + max(0, (parts.count > 1 ? parts[1] : 1) - 1), bounds.contentEnd)
    }

    /// Where the pointer would be for `<line>:<column>` (both from 1): the middle of the line, that many spaces in,
    /// even past the end of a short line, as a drag can be.
    private static func point(_ place: String, in code: NSTextView) -> NSPoint? {
        let parts = place.split(separator: ":").compactMap { Int($0) }
        guard let manager = code.layoutManager, let container = code.textContainer, let line = parts.first, code.textStorage?.length ?? 0 > 0,
              let font = code.typingAttributes[.font] as? NSFont else { return nil }
        let text = code.string as NSString
        let start = min(FileViewController.start(ofLine: line, in: text), text.length - 1)
        let glyph = manager.glyphIndexForCharacter(at: start)
        let fragment = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        let space = (" " as NSString).size(withAttributes: [.font: font]).width
        let x = code.textContainerOrigin.x + container.lineFragmentPadding + CGFloat(max(0, (parts.count > 1 ? parts[1] : 1) - 1)) * space
        return NSPoint(x: x, y: fragment.midY + code.textContainerOrigin.y)
    }
}

/// What the `menukey` launch actions found, for `codereport`.
private enum CodeEditingLog {
    static var keys: [String] = []
}
