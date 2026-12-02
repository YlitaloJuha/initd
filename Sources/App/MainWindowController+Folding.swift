import AppKit

/// Code folding in the file in front: View ▸ Folding. Fold (⌥⌘[) and Unfold (⌥⌘]) as in VS Code, Fold All (⌥⇧⌘[) and
/// Unfold All (⌥⇧⌘]), Fold Level 1–5; JetBrains' ⌘- ⌘= ⇧⌘- ⇧⌘= work too. The rules are `Core/FoldRegions.swift`,
/// the editor's part `Files/CodeFolding.swift`.
///
/// Launch actions, each in turn with the editing steps (`type:`, `caret:` …), once the file in front can be edited and
/// its regions are known (lines from 1):
///   -open "fold:<line>"  "unfold:<line>"   the region that starts on that line, as its chevron does
///   -open foldall  unfoldall  "foldlevel:<n>"
///   -open "foldcommand:<fold|unfold|foldall|unfoldall|level=<n>>"   the menu command at the caret, through its enabling
///   -open foldhover[:off]                  the gutter as with the pointer over it: every chevron shows
///   -open "foldclick:<line>"               a click on that line's chevron
///   -open "foldplaceholder:<line>"         a click on the placeholder of the fold on that line
///   -open "foldreport:<file>[|<seconds>]"  the regions, the folds, the menu and the lines as laid out, as text; its
///                                          `kept:` line says how many folds the store keeps for the file and how many
///                                          came back when it opened ("restored 2 of 2, same text")
///   -open "foldbench:<file>"               times finding the regions, Fold All, scrolling and Unfold All
///   -open "foldopen:<path>"  foldclose     a file opened, or the tab in front closed, in turn with these steps
/// Folds are kept between launches (`CodeFolding.store`): fold, quit, and launch again on the same workspace without
/// the fold steps; the file's tab comes back with its folds, in either editor group.
extension MainWindowController {
    /// The folding of the document in front, while it is code that folds.
    private var folding: CodeFolding? {
        guard main.overlay == nil, main.visible.reader else { return nil }
        let folding = reader.document.folding
        return folding.isEnabled ? folding : nil
    }

    @objc func foldRegion(_ sender: Any?) { folding?.foldAtCaret() }
    @objc func unfoldRegion(_ sender: Any?) { folding?.unfoldAtCaret() }
    @objc func foldAllRegions(_ sender: Any?) { folding?.foldAll() }
    @objc func unfoldAllRegions(_ sender: Any?) { folding?.unfoldAll() }
    /// Fold Level n: the item's tag is n.
    @objc func foldToLevel(_ sender: Any?) { folding?.foldLevel(max(1, (sender as? NSMenuItem)?.tag ?? 1)) }

    /// This area's part of `validateMenuItem`.
    func validateFoldingMenuItem(_ item: NSMenuItem) -> Bool? {
        switch item.action {
        case #selector(foldRegion(_:)): return folding?.canFoldAtCaret ?? false
        case #selector(unfoldRegion(_:)): return folding?.canUnfoldAtCaret ?? false
        case #selector(foldAllRegions(_:)): return folding.map { !$0.state.regions.isEmpty } ?? false
        case #selector(unfoldAllRegions(_:)): return folding.map { !$0.state.isEmpty } ?? false
        case #selector(foldToLevel(_:)): return folding.map { folding in folding.state.regions.contains { $0.level >= item.tag } } ?? false
        default: return nil
        }
    }

    // MARK: Launch actions

    func foldingLaunchAction(_ name: String, _ argument: String) -> Bool {
        let document = reader.document
        switch name {
        case "fold", "unfold":
            foldStep { folding in
                guard let line = Int(argument), let range = Self.lineRange(line, in: document.textView) else { return }
                guard let region = folding.state.region(on: range) else { return NSLog("initd: no fold region starts on line %d", line) }
                if folding.state.isFolded(region) != (name == "fold") { folding.toggle(line: range) }
            }
        case "foldall": foldStep { $0.foldAll() }
        case "unfoldall": foldStep { $0.unfoldAll() }
        case "foldlevel": foldStep { $0.foldLevel(Int(argument) ?? 1) }
        case "foldcommand":
            foldStep { [weak self] _ in
                guard let self else { return }
                self.window?.makeFirstResponder(document.textView)
                let level = argument.hasPrefix("level=") ? Int(argument.dropFirst(6)) : nil
                let actions: [String: Selector] = ["fold": #selector(self.foldRegion(_:)), "unfold": #selector(self.unfoldRegion(_:)),
                                                   "foldall": #selector(self.foldAllRegions(_:)), "unfoldall": #selector(self.unfoldAllRegions(_:))]
                guard let action = level != nil ? #selector(self.foldToLevel(_:)) : actions[argument] else { return }
                // Through the menu's own enabling, as the shortcut goes.
                let item = NSMenuItem(title: argument, action: action, keyEquivalent: "")
                item.tag = level ?? 0
                if self.validateMenuItem(item) { self.perform(action, with: item) } else { NSLog("initd: %@ is not available now", argument) }
            }
        case "foldhover":
            foldStep { folding in
                folding.gutterHovered = argument != "off"
                document.textView.enclosingScrollView?.verticalRulerView?.needsDisplay = true
            }
        case "foldclick":
            foldStep { _ in
                guard let ruler = document.textView.enclosingScrollView?.verticalRulerView as? LineNumberRuler,
                      let point = Self.gutterPoint(line: Int(argument) ?? 1, in: document.textView, ruler: ruler) else { return }
                if !ruler.clickFold(at: point) { NSLog("initd: no chevron on line %@", argument) }
            }
        case "foldplaceholder":
            foldStep { folding in
                guard let range = Self.lineRange(Int(argument) ?? 1, in: document.textView),
                      let fold = folding.state.outermost.first(where: { $0.lineStart <= range.location && range.location <= $0.hidden.location }),
                      let rect = folding.placeholderRect(fold) else { return NSLog("initd: no placeholder on line %@", argument) }
                _ = folding.clickPlaceholder(at: NSPoint(x: rect.midX, y: rect.midY))
            }
        case "foldreport":
            let parts = argument.split(separator: "|").map(String.init)
            let pause = parts.count > 1 ? Double(parts[1]) ?? 0 : 0
            foldStep { [weak self] _ in
                DispatchQueue.main.asyncAfter(deadline: .now() + pause) { self?.writeFoldReport(to: parts.first ?? argument) }
            }
        case "foldbench":
            foldStep { [weak self] folding in self?.foldBenchmark(folding, to: argument) }
        case "foldopen":
            // `file:` opens at once; this opens in turn with the steps, and the next waits until the file shows.
            queueEditStep(needsFile: false) { [weak self] in
                guard let repo = self?.store.activeWorkingCopy else { return }
                NotificationCenter.default.post(name: .openFile, object: repo.url.appendingPathComponent(argument), userInfo: ["keep": true])
            }
        case "foldclose":
            queueEditStep { [weak self] in self?.reader.closeActive() }
        default:
            return false
        }
        return true
    }

    /// The app is quitting: each editor group's folds as they are now, written at once.
    func keepFoldsForQuit() {
        for group in [editor.groups.primary, editor.groups.secondary].compactMap({ $0 }) { group.document.folding.keepNow() }
        CodeFolding.store.flush()
    }

    /// A step in turn with the editing steps, once the file in front has its regions.
    private func foldStep(_ body: @escaping (CodeFolding) -> Void) {
        queueEditStep { [weak self] in
            guard let self else { return }
            let folding = self.reader.document.folding
            guard folding.isEnabled else { return NSLog("initd: the file in front does not fold") }
            folding.ensureRegions()
            body(folding)
        }
    }

    /// The range of a line (from 1) of the text view's text.
    private static func lineRange(_ line: Int, in textView: NSTextView) -> NSRange? {
        let text = textView.string as NSString
        guard line >= 1, text.length > 0 else { return nil }
        let start = FileViewController.start(ofLine: line, in: text)
        return text.lineRange(for: NSRange(location: min(start, text.length - 1), length: 0))
    }

    /// The middle of a line's chevron, in the gutter.
    private static func gutterPoint(line: Int, in textView: NSTextView, ruler: LineNumberRuler) -> NSPoint? {
        guard let range = lineRange(line, in: textView), let manager = textView.layoutManager else { return nil }
        textView.scrollRangeToVisible(NSRange(location: range.location, length: 0))
        let fragment = manager.lineFragmentUsedRect(forGlyphAt: manager.glyphIndexForCharacter(at: range.location), effectiveRange: nil)
        let y = ruler.convert(NSPoint(x: 0, y: fragment.midY + textView.textContainerOrigin.y), from: textView).y
        return NSPoint(x: ruler.ruleThickness - ruler.foldColumn / 2, y: y)
    }

    /// What folding looks like in the file in front, as text: for checking it without a picture.
    private func writeFoldReport(to path: String) {
        let document = reader.document
        let folding = document.folding
        let textView = document.textView
        let text = textView.string as NSString
        let lines = LineIndex(text as String)
        func line(_ offset: Int) -> Int { lines.line(containing: offset) + 1 }
        var report = [
            "file: \(reader.active?.name ?? "none"), language: \(folding.language?.rawValue ?? "none"), folding \(folding.isEnabled ? "on" : "off")",
            String(format: "regions: %d (found in %.1f ms off the main thread)", folding.state.regions.count, folding.lastSearch * 1000),
        ]
        for region in folding.state.regions.prefix(80) {
            report.append("  \(line(region.hidden.location))-\(line(max(region.hidden.location, NSMaxRange(region.hidden) - 1))) \(region.kind.rawValue) "
                + "\(region.placeholder) level \(region.level)\(folding.state.isFolded(region) ? " folded" : "")")
        }
        report.append("folds: \(folding.state.folded.count), in view: \(folding.state.outermost.count); lines hidden: "
            + folding.state.outermost.prefix(20).map { "\(line($0.hidden.location) + 1)-\(line(NSMaxRange($0.hidden) - 1))" }.joined(separator: ", "))
        // Kept between launches: what the store has for this file now, and what came back when it opened.
        let kept = document.buffer.flatMap { CodeFolding.store.folds(for: $0.path) }
        let opened = folding.lastRestore.map { restore in
            "restored \(restore.restored) of \(restore.kept), " + (restore.sameText
                ? String(format: "same text, %.1f ms on the main thread", restore.took * 1000)
                : "text changed since: found among the regions off the main thread")
        } ?? "nothing kept to restore"
        report.append("kept: \(kept?.folds.count ?? 0) folds kept for this file (\(CodeFolding.store.fileCount) files in "
            + "\(CodeFolding.store.url.lastPathComponent)); on opening: \(opened)")
        let caret = textView.selectedRange()
        report.append("caret: line \(line(caret.location)), offset \(caret.location)\(caret.length > 0 ? ", \(caret.length) selected" : "")")
        // The menu bar cannot be pictured: the Folding items, their keys and whether they are on.
        let menu = NSApp.mainMenu?.items.compactMap(\.submenu).first { $0.title == "View" }?.items.compactMap(\.submenu).first { $0.title == "Folding" }
        report.append("menu: " + (menu?.items.filter { !$0.isSeparatorItem && !$0.isHidden }.map { item in
            let flags = item.keyEquivalentModifierMask
            let keys = item.keyEquivalent.isEmpty ? "" : " " + (flags.contains(.control) ? "⌃" : "") + (flags.contains(.option) ? "⌥" : "")
                + (flags.contains(.shift) ? "⇧" : "") + (flags.contains(.command) ? "⌘" : "") + item.keyEquivalent
            return "\(item.title)\(keys) \(validateMenuItem(item) ? "on" : "off")"
        }.joined(separator: "; ") ?? "none"))
        if let ruler = textView.enclosingScrollView?.verticalRulerView as? LineNumberRuler {
            report.append("gutter: \(Int(ruler.ruleThickness)) wide, fold column \(Int(ruler.foldColumn)), every chevron shown: \(folding.gutterHovered)")
        }
        report.append("--- as laid out (each line on screen: its first line's number, then what is drawn; ⟦…⟧ a placeholder, "
            + "⟦…⟧→ one hanging past the wrap edge)")
        report += laidOutLines(textView, folding: folding, lines: lines, limit: 60)
        try? report.joined(separator: "\n").write(toFile: path, atomically: true, encoding: .utf8)
    }

    /// The first lines on screen as the layout manager has them: hidden glyphs left out, placeholders in brackets.
    private func laidOutLines(_ textView: NSTextView, folding: CodeFolding, lines: LineIndex, limit: Int) -> [String] {
        guard let manager = textView.layoutManager, let storage = textView.textStorage, storage.length > 0 else { return [] }
        let text = storage.string as NSString
        var out: [String] = []
        var glyph = 0
        let count = manager.numberOfGlyphs
        while glyph < count, out.count < limit {
            var range = NSRange()
            _ = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: &range)
            guard range.length > 0 else { break }
            var drawn = ""
            for g in range.location..<NSMaxRange(range) {
                let character = manager.characterIndexForGlyph(at: g)
                let property = manager.propertyForGlyph(at: g)
                if property.contains(.null) { continue }
                if property.contains(.controlCharacter) {
                    if let fold = folding.state.fold(holding: character), fold.hidden.location == character,
                       let shape = folding.placeholderShape(fold, in: manager, origin: textView.textContainerOrigin) {
                        drawn += "⟦\(shape.text)⟧" + (shape.hangs ? "→" : "")
                    }
                    continue
                }
                drawn += text.substring(with: NSRange(location: character, length: 1))
            }
            out.append(String(format: "%5d  ", lines.line(containing: manager.characterIndexForGlyph(at: range.location)) + 1)
                + drawn.trimmingCharacters(in: .newlines))
            glyph = NSMaxRange(range)
        }
        return out
    }

    /// Times the heavy cases on the file in front, each with its layout and drawing, and writes the milliseconds.
    private func foldBenchmark(_ folding: CodeFolding, to path: String) {
        let textView = reader.document.textView
        let text = (textView.string as NSString).copy() as! NSString
        var report = ["file: \(reader.active?.name ?? "?"), \(text.length) UTF-16 units, \(LineIndex(text as String).lineCount(length: text.length)) lines"]
        func time(_ name: String, _ work: () -> Void) {
            let start = CACurrentMediaTime()
            work()
            textView.displayIfNeeded()
            textView.enclosingScrollView?.verticalRulerView?.displayIfNeeded()
            report.append(String(format: "%@: %.1f ms", name, (CACurrentMediaTime() - start) * 1000))
        }
        report.append(String(format: "finding the regions off the main thread, last time: %.1f ms", folding.lastSearch * 1000))
        var found: [FoldRegion] = []
        time("finding the regions again, tokens included (measured on the main thread)") { found = FoldRegions.find(in: text, language: folding.language) }
        report.append("regions: \(found.count)")
        time("Fold All") { folding.foldAll() }
        report.append("folds: \(folding.state.folded.count), in view: \(folding.state.outermost.count)")
        // What each keystroke adds: the regions and folds after it move along (on a copy, so nothing changes here).
        var copy = folding.state
        let start = CACurrentMediaTime()
        for _ in 0..<100 { _ = copy.edited(NSRange(location: 0, length: 1), changeInLength: 1) } // at the top: everything moves
        report.append(String(format: "following one typed character, the regions and folds moved: %.3f ms", (CACurrentMediaTime() - start) * 10))
        time("scroll to the middle") { textView.scrollRangeToVisible(NSRange(location: text.length / 2, length: 0)) }
        time("scroll to the end") { textView.scrollRangeToVisible(NSRange(location: text.length, length: 0)) }
        time("Unfold All") { folding.unfoldAll() }
        time("Fold Level 2") { folding.foldLevel(2) }
        time("Unfold All") { folding.unfoldAll() }
        try? report.joined(separator: "\n").write(toFile: path, atomically: true, encoding: .utf8)
    }
}
