import AppKit

/// The editor's text view. On top of NSTextView it has several carets (⌥-click, an ⌥-drag for a column, ⌃G, ⌃⌘G,
/// ⌥⌘↑ ↓; Esc goes back to one), brackets and quotes that close themselves, the bracket that pairs with the one
/// beside the caret, and the line commands of the Edit menu. The rules live in `Sources/Core` (`MultiCaret`,
/// `BracketPairs`, `LineComments`, `LineEdits`); this view applies each result as one undo step and draws the carets.
///
/// NSTextView keeps one selection (several only as non-empty ranges), so the carets are kept here: the text view's
/// own selection is the primary caret, the others are drawn on top, and every keystroke is turned into an edit at
/// all of them. With one caret it is an ordinary text view, apart from brackets and quotes.
final class CodeTextView: NSTextView {
    /// Posted (the object is the view) when typing starts or stops going to a file being edited here: some of the
    /// editor's shortcuts mean something else in other text (⌘⌫ deletes to the line start), so the menu holds them
    /// only while it does.
    static let keyboardChanged = Notification.Name("initd.codeKeyboardChanged")

    /// The file being edited: its language, indentation and line ending. Nil for everything read-only.
    weak var buffer: EditBuffer? {
        didSet {
            guard buffer !== oldValue else { return }
            carets = []
            primary = 0
            insertionPointColor = Theme.text
            updateBracketMatch()
            announceKeyboard()
        }
    }

    /// True while keys typed go to a file being edited here: this view has focus in the key window (or in the
    /// app's only window while no window is key, as when launched in the background for a screenshot).
    var hasKeyboard: Bool {
        guard isEditingFile, let window, window.firstResponder === self else { return false }
        return window.isKeyWindow || NSApp.keyWindow == nil
    }

    /// After the focus has settled: during `becomeFirstResponder` the window's first responder is still the old one.
    private func announceKeyboard() {
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            NotificationCenter.default.post(name: Self.keyboardChanged, object: self)
        }
    }

    /// Every caret while there are several, sorted; empty while there is one (the text view's own selection).
    private(set) var carets: [Caret] = []
    private(set) var primary = 0
    /// True while this view sets the selection or edits the text itself, so neither is taken for a click.
    private var applying = false
    /// The two brackets highlighted now.
    private var matched: [NSRange] = []
    /// Folded code (CodeFolding.swift): where a selection that lands in a fold goes.
    weak var folding: CodeFolding?
    /// How the selection is being moved now: by the arrow keys, by the pointer, or (otherwise) by a jump.
    private var moving = CaretMove.jump

    /// More changes than this go in as one replacement from the first to the last (see `EditResult.merged`).
    private static let separateLimit = 300

    // MARK: State

    /// True while a file is being edited here.
    var isEditingFile: Bool { buffer != nil && isEditable }
    var hasSeveralCarets: Bool { carets.count > 1 }

    private var text: NSString { (textStorage?.string ?? "") as NSString }
    private var pairs: PairSet? { buffer.map { PairSet.of($0.language) } }
    private var indent: IndentStyle { buffer?.indent ?? .fallback }
    private var lineEnding: String { buffer?.format.lineEnding.rawValue ?? "\n" }
    private var fileName: String { buffer.map { ($0.path as NSString).lastPathComponent } ?? "" }

    /// The carets a command acts on: all of them, or the selection as one caret. Carets left past the end by an
    /// edit made elsewhere (a reload from disk) give way to the selection.
    private var current: (carets: [Caret], primary: Int) {
        let length = text.length
        if carets.count > 1, carets.allSatisfy({ $0.end <= length }) { return (carets, primary) }
        if carets.count > 1 { carets = [] }
        return ([Caret(selectedRange())], 0)
    }

    // MARK: Applying

    /// Makes the changes as one undo step and puts the carets where the command left them.
    @discardableResult
    func apply(_ result: EditResult, actionName: String? = nil) -> Bool {
        guard let storage = textStorage else { return false }
        if !result.changes.isEmpty {
            let changes = result.changes.count > Self.separateLimit ? [result.merged(in: text)!] : result.changes
            let before = current
            applying = true
            defer { applying = false }
            breakUndoCoalescing()
            guard isEditable else { return false }
            // Undo runs a step's actions last to first: this one, registered before the text view registers the
            // text's (in `shouldChangeText`), puts the carets back after the text is restored; the one registered
            // after the edit puts them back after a redo.
            registerCaretStep(set: before, mirror: nil)
            guard shouldChangeText(inRanges: changes.map { NSValue(range: $0.range) }, replacementStrings: changes.map(\.text)) else { return false }
            storage.beginEditing()
            for change in changes.reversed() {
                storage.replaceCharacters(in: change.range, with: NSAttributedString(string: change.text, attributes: typingAttributes))
            }
            storage.endEditing()
            didChangeText()
            registerCaretStep(set: nil, mirror: (result.carets, result.primary))
            if let actionName { undoManager?.setActionName(actionName) }
            breakUndoCoalescing()
        }
        setCarets(result.carets, primary: result.primary)
        return true
    }

    /// An undo action that puts carets back (`set`, if any) and registers its mirror for redo, which puts back
    /// `mirror`: so undo restores the carets from before an edit and redo the ones after it, all of them.
    private func registerCaretStep(set: (carets: [Caret], primary: Int)?, mirror: (carets: [Caret], primary: Int)?) {
        undoManager?.registerUndo(withTarget: self) { view in
            view.registerCaretStep(set: mirror, mirror: set)
            if let set { view.setCarets(set.carets, primary: set.primary) }
        }
    }

    /// Puts the carets in place: one becomes the text view's selection, several are kept and drawn here.
    func setCarets(_ list: [Caret], primary index: Int, scroll: Bool = true) {
        applying = true
        defer { applying = false }
        let length = text.length
        let clamped = list.map { Caret(anchor: min($0.anchor, length), head: min($0.head, length), goal: $0.goal) }
        if clamped.count > 1 { folding?.reveal(carets: clamped) }
        if clamped.count > 1 {
            carets = clamped
            primary = min(max(0, index), clamped.count - 1)
        } else {
            carets = []
            primary = 0
        }
        let main = clamped.isEmpty ? Caret(0) : clamped[min(max(0, index), clamped.count - 1)]
        setSelectedRange(main.range)
        // Several carets do not blink: all of them are drawn here, still, so none disappears mid-blink.
        insertionPointColor = carets.isEmpty ? Theme.text : .clear
        needsDisplay = true
        if scroll { scrollRangeToVisible(NSRange(location: main.head, length: 0)) }
        updateBracketMatch()
    }

    /// Back to one caret, the primary one (Esc).
    func collapseCarets() {
        guard carets.count > 1 else { return }
        setCarets([carets[primary]], primary: 0)
    }

    override func setSelectedRanges(_ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
        let ranges = folding?.landing(ranges, from: selectedRanges, by: moving) ?? ranges
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        guard !applying else { return }
        if carets.count > 1 || (ranges.count > 1 && isEditingFile) {
            // The selection was chosen elsewhere (a click, ⌘A, Undo): it replaces the carets. Several ranges (the
            // find bar's Select All) become several carets. Read-only text keeps AppKit's own ⌥-drag selection.
            let list = ranges.map { Caret($0.rangeValue) }
            setCarets(list, primary: list.count - 1, scroll: false)
            return
        }
        if !stillSelecting { updateBracketMatch() }
    }

    override func didChangeText() {
        super.didChangeText()
        // An edit this view did not make (the find bar's Replace All) leaves one caret: the selection.
        if !applying, carets.count > 1 { setCarets([Caret(selectedRange())], primary: 0, scroll: false) }
    }

    // MARK: Typing

    override func insertText(_ string: Any, replacementRange: NSRange) {
        let typed = (string as? NSAttributedString)?.string ?? (string as? String) ?? ""
        guard isEditingFile, !typed.isEmpty else { return super.insertText(string, replacementRange: replacementRange) }
        let selection = selectedRange()
        if carets.count > 1 {
            var (list, index) = current
            if hasMarkedText() {
                // A composed character (a dead key) was being built at the primary caret: it replaces what was marked.
                let marked = markedRange()
                applying = true
                unmarkText()
                applying = false
                list[index] = Caret(marked)
            } else if replacementRange.location != NSNotFound, replacementRange != selection {
                list[index] = Caret(replacementRange)
            }
            apply(MultiCaret.typing(typed, in: text, carets: list, primary: index, pairs: pairs, inStringOrComment: inStringOrComment), actionName: "Typing")
            return
        }
        // One caret: only a bracket or quote typed at the selection is ours.
        if !hasMarkedText(), let pairs, typed.utf16.count == 1, replacementRange.location == NSNotFound || replacementRange == selection,
           let paired = BracketPairs.typing(typed.utf16.first!, in: text, caret: Caret(selection), pairs: pairs, inStringOrComment: inStringOrComment(selection.location)) {
            apply(EditResult(edits: [paired], primary: 0), actionName: "Typing")
            return
        }
        super.insertText(string, replacementRange: replacementRange)
    }

    override func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
        guard carets.count > 1 else { return super.setMarkedText(string, selectedRange: selectedRange, replacementRange: replacementRange) }
        // The marked text goes in at the primary caret only; the carets after it move along.
        let before = text.length
        let at = self.selectedRange().location
        applying = true
        super.setMarkedText(string, selectedRange: selectedRange, replacementRange: replacementRange)
        applying = false
        let delta = text.length - before
        carets = carets.enumerated().map { index, caret in
            index == primary ? Caret(self.selectedRange()) : (caret.start > at ? caret.shifted(by: delta) : caret)
        }
        needsDisplay = true
    }

    /// Commands from the keyboard (arrows, Backspace, Return …): at every caret when there are several.
    override func doCommand(by selector: Selector) {
        if isEditingFile {
            if carets.count > 1 {
                if performAtEveryCaret(selector) { return }
                // Anything else acts at the primary caret alone; scrolling and keys that do nothing leave them all.
                let name = NSStringFromSelector(selector)
                if !name.hasPrefix("scroll"), name != "noop:" { collapseCarets() }
            } else if performAtTheCaret(selector) {
                return
            }
        }
        moving = .key
        defer { moving = .jump }
        super.doCommand(by: selector)
    }

    /// The one-caret extras: Backspace deletes an empty pair, Return between brackets opens an indented line.
    private func performAtTheCaret(_ selector: Selector) -> Bool {
        let selection = selectedRange()
        guard selection.length == 0, let pairs else { return false }
        switch selector {
        case #selector(deleteBackward(_:)):
            guard let pair = BracketPairs.deletingPair(in: text, caret: selection.location, pairs: pairs) else { return false }
            return apply(EditResult(edits: [CaretEdit(replacing: pair, with: "")], primary: 0), actionName: "Typing")
        case #selector(insertNewline(_:)):
            guard let split = BracketPairs.newlineBetween(in: text, caret: selection.location, pairs: pairs, indent: indent, lineEnding: lineEnding) else { return false }
            return apply(EditResult(edits: [split], primary: 0), actionName: "Typing")
        default:
            return false
        }
    }

    private static let motions: [Selector: (MultiCaret.Motion, Bool)] = [
        #selector(moveLeft(_:)): (.left, false), #selector(moveBackward(_:)): (.left, false),
        #selector(moveRight(_:)): (.right, false), #selector(moveForward(_:)): (.right, false),
        #selector(moveUp(_:)): (.up, false), #selector(moveDown(_:)): (.down, false),
        #selector(moveWordLeft(_:)): (.wordLeft, false), #selector(moveWordBackward(_:)): (.wordLeft, false),
        #selector(moveWordRight(_:)): (.wordRight, false), #selector(moveWordForward(_:)): (.wordRight, false),
        #selector(moveToLeftEndOfLine(_:)): (.lineStart, false), #selector(moveToBeginningOfLine(_:)): (.lineStart, false),
        #selector(moveToBeginningOfParagraph(_:)): (.lineStart, false),
        #selector(moveToRightEndOfLine(_:)): (.lineEnd, false), #selector(moveToEndOfLine(_:)): (.lineEnd, false),
        #selector(moveToEndOfParagraph(_:)): (.lineEnd, false),
        #selector(moveLeftAndModifySelection(_:)): (.left, true), #selector(moveBackwardAndModifySelection(_:)): (.left, true),
        #selector(moveRightAndModifySelection(_:)): (.right, true), #selector(moveForwardAndModifySelection(_:)): (.right, true),
        #selector(moveUpAndModifySelection(_:)): (.up, true), #selector(moveDownAndModifySelection(_:)): (.down, true),
        #selector(moveWordLeftAndModifySelection(_:)): (.wordLeft, true), #selector(moveWordBackwardAndModifySelection(_:)): (.wordLeft, true),
        #selector(moveWordRightAndModifySelection(_:)): (.wordRight, true), #selector(moveWordForwardAndModifySelection(_:)): (.wordRight, true),
        #selector(moveToLeftEndOfLineAndModifySelection(_:)): (.lineStart, true), #selector(moveToBeginningOfLineAndModifySelection(_:)): (.lineStart, true),
        #selector(moveParagraphBackwardAndModifySelection(_:)): (.lineStart, true),
        #selector(moveToRightEndOfLineAndModifySelection(_:)): (.lineEnd, true), #selector(moveToEndOfLineAndModifySelection(_:)): (.lineEnd, true),
        #selector(moveParagraphForwardAndModifySelection(_:)): (.lineEnd, true),
    ]

    private static let deletions: [Selector: MultiCaret.Deletion] = [
        #selector(deleteBackward(_:)): .backward, #selector(deleteBackwardByDecomposingPreviousCharacter(_:)): .backward,
        #selector(deleteForward(_:)): .forward,
        #selector(deleteWordBackward(_:)): .wordBackward, #selector(deleteWordForward(_:)): .wordForward,
        #selector(deleteToBeginningOfLine(_:)): .toLineStart, #selector(deleteToBeginningOfParagraph(_:)): .toLineStart,
        #selector(deleteToEndOfLine(_:)): .toLineEnd, #selector(deleteToEndOfParagraph(_:)): .toLineEnd,
    ]

    private func performAtEveryCaret(_ selector: Selector) -> Bool {
        let (list, index) = current
        guard list.count > 1 else { return false }
        if let (motion, extend) = Self.motions[selector] {
            setCarets(MultiCaret.move(motion, in: text, carets: list, primary: index, extend: extend, tabWidth: IndentStyle.tabWidth))
            return true
        }
        if let deletion = Self.deletions[selector] {
            return apply(MultiCaret.delete(deletion, in: text, carets: list, primary: index, pairs: pairs), actionName: "Typing")
        }
        switch selector {
        case #selector(insertNewline(_:)), #selector(insertLineBreak(_:)), #selector(insertNewlineIgnoringFieldEditor(_:)):
            return apply(MultiCaret.newline(in: text, carets: list, primary: index, indent: indent, lineEnding: lineEnding, pairs: pairs), actionName: "Typing")
        case #selector(insertTab(_:)), #selector(insertTabIgnoringFieldEditor(_:)):
            return apply(MultiCaret.tab(in: text, carets: list, primary: index, indent: indent), actionName: "Typing")
        case #selector(insertBacktab(_:)):
            if let result = LineEdits.shift(in: text, carets: list, primary: index, inward: false, style: indent) { apply(result, actionName: "Outdent") }
            return true
        case #selector(cancelOperation(_:)), #selector(complete(_:)):
            collapseCarets()
            return true
        case #selector(moveToBeginningOfDocument(_:)), #selector(moveToEndOfDocument(_:)):
            // As in VS Code: the carets become one, at the top or the bottom.
            setCarets([Caret(selector == #selector(moveToBeginningOfDocument(_:)) ? 0 : text.length)], primary: 0)
            return true
        default:
            return false
        }
    }

    /// True when `location` is inside a string or a comment: the character before it has their colour.
    private func inStringOrComment(_ location: Int) -> Bool {
        guard location > 0, let storage = textStorage, location <= storage.length, !TextLines.isLineBreak(text.character(at: location - 1)) else { return false }
        let colour = storage.attribute(.foregroundColor, at: location - 1, effectiveRange: nil) as? NSColor
        return colour == Highlighter.color(for: .string) || colour == Highlighter.color(for: .comment)
    }

    // MARK: Copy and paste

    override func copy(_ sender: Any?) {
        guard carets.count > 1 else { return super.copy(sender) }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(MultiCaret.copied(from: text, carets: carets, lineEnding: lineEnding), forType: .string)
    }

    override func cut(_ sender: Any?) {
        guard carets.count > 1, isEditingFile else { return super.cut(sender) }
        copy(sender)
        if carets.allSatisfy(\.isEmpty) {
            apply(LineEdits.delete(in: text, carets: carets, primary: primary, tabWidth: IndentStyle.tabWidth), actionName: "Cut")
        } else {
            apply(EditResult(edits: carets.map { $0.isEmpty ? .keep($0) : CaretEdit(replacing: $0.range, with: "") }, primary: primary), actionName: "Cut")
        }
    }

    override func paste(_ sender: Any?) {
        guard carets.count > 1, isEditingFile, let string = NSPasteboard.general.string(forType: .string) else { return super.paste(sender) }
        paste(string)
    }

    /// Pastes `string` at every caret (one line each when the counts match).
    func paste(_ string: String) {
        let (list, index) = current
        if list.count > 1 {
            apply(MultiCaret.paste(string, carets: list, primary: index), actionName: "Paste")
        } else {
            insertText(string, replacementRange: selectedRange())
        }
    }

    // MARK: Commands

    /// The comment tokens where the primary caret is.
    var commentTokens: CommentTokens {
        CommentTokens.at(selectedRange().location, in: text, language: buffer?.language, fileName: fileName)
    }

    /// Edit ▸ Toggle Line Comment (⌘/).
    func toggleLineComment() {
        let (list, index) = current
        let text = self.text, language = buffer?.language, fileName = fileName
        let result = LineComments.toggle(in: text, carets: list, primary: index, tokens: { CommentTokens.at($0, in: text, language: language, fileName: fileName) },
                                         tabWidth: IndentStyle.tabWidth, indentWidth: indent.width)
        if let result { apply(result, actionName: "Toggle Line Comment") } else { NSSound.beep() }
    }

    /// Edit ▸ Duplicate Line or Selection (⌘D).
    func duplicateLines() {
        let (list, index) = current
        apply(LineEdits.duplicate(in: text, carets: list, primary: index, lineEnding: lineEnding), actionName: "Duplicate")
    }

    /// Edit ▸ Delete Line (⌘⌫).
    func deleteLines() {
        let (list, index) = current
        apply(LineEdits.delete(in: text, carets: list, primary: index, tabWidth: IndentStyle.tabWidth), actionName: "Delete Line")
    }

    /// Edit ▸ Move Line Up and Down (⌥⇧↑ ↓).
    func moveLines(up: Bool) {
        let (list, index) = current
        if let result = LineEdits.move(in: text, carets: list, primary: index, up: up) { apply(result, actionName: "Move Line") } else { NSSound.beep() }
    }

    /// Edit ▸ Add Next Occurrence (⌃G).
    func addNextOccurrence() {
        let (list, index) = current
        if let result = MultiCaret.addingNextOccurrence(in: text, carets: list, primary: index) { setCarets(result) } else { NSSound.beep() }
    }

    /// Edit ▸ Select All Occurrences (⌃⌘G).
    func selectAllOccurrences() {
        let (list, index) = current
        if let result = MultiCaret.selectingAllOccurrences(in: text, carets: list, primary: index) { setCarets(result) } else { NSSound.beep() }
    }

    /// Edit ▸ Add Caret Above and Below (⌥⌘↑ ↓).
    func addCaret(below: Bool) {
        let (list, index) = current
        setCarets(MultiCaret.addingLine(below: below, in: text, carets: list, primary: index, tabWidth: IndentStyle.tabWidth))
    }

    /// A caret added at `location`, or the one there taken away (⌥-click).
    func toggleCaret(at location: Int) {
        let (list, index) = current
        setCarets(MultiCaret.toggling(min(max(0, location), text.length), carets: list, primary: index), scroll: false)
    }

    /// A column of carets or selections between two points in the view (⌥-drag).
    func selectColumn(from start: NSPoint, to end: NSPoint) {
        let anchor = characterIndexForInsertion(at: NSPoint(x: textContainerOrigin.x, y: start.y))
        let head = characterIndexForInsertion(at: NSPoint(x: textContainerOrigin.x, y: end.y))
        let result = MultiCaret.column(in: text, anchor: anchor, anchorColumn: column(atX: start.x), head: head, headColumn: column(atX: end.x), tabWidth: IndentStyle.tabWidth)
        setCarets(result, scroll: false)
    }

    /// The visual column under an x in the view: code is in a fixed-width font, so it is the distance in spaces.
    private func column(atX x: CGFloat) -> Int {
        let font = (typingAttributes[.font] as? NSFont) ?? self.font ?? NSFont.monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
        let space = max(1, (" " as NSString).size(withAttributes: [.font: font]).width)
        let left = textContainerOrigin.x + (textContainer?.lineFragmentPadding ?? 0)
        return max(0, Int(((x - left) / space).rounded()))
    }

    // MARK: Mouse

    /// ⌥-click adds a caret (or takes one away); ⌥-drag selects a column. Any other click is the text view's own,
    /// and leaves one caret.
    override func menu(for event: NSEvent) -> NSMenu? { contextMenu(for: event) }

    override func mouseDown(with event: NSEvent) {
        // A fold's placeholder opens it.
        if folding?.clickPlaceholder(at: convert(event.locationInWindow, from: nil)) == true { return }
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        guard isEditingFile, flags.contains(.option), !flags.contains(.command), !flags.contains(.control), event.clickCount == 1, let window else {
            moving = .pointer
            defer { moving = .jump }
            return super.mouseDown(with: event)
        }
        window.makeFirstResponder(self)
        let start = convert(event.locationInWindow, from: nil)
        var dragged = false
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]), next.type == .leftMouseDragged {
            let point = convert(next.locationInWindow, from: nil)
            if !dragged, hypot(point.x - start.x, point.y - start.y) < Metric.dragThreshold { continue }
            dragged = true
            autoscroll(with: next)
            selectColumn(from: start, to: point)
        }
        if !dragged { toggleCaret(at: characterIndexForInsertion(at: start)) }
    }

    // MARK: Drawing

    override func drawBackground(in rect: NSRect) {
        super.drawBackground(in: rect)
        guard carets.count > 1 else { return }
        // The other carets' selections; the primary's is the text view's own. They go grey with it when the editor
        // is not where typing goes, in the colour AppKit uses for the primary then.
        let active = window?.isKeyWindow == true && window?.firstResponder === self
        (active ? (selectedTextAttributes[.backgroundColor] as? NSColor) ?? Theme.textSelection : NSColor.unemphasizedSelectedTextBackgroundColor).setFill()
        for index in visibleCarets(in: rect) where index != primary && !carets[index].isEmpty {
            for box in rects(for: carets[index].range) { box.fill() }
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard carets.count > 1, window?.firstResponder === self else { return }
        Theme.text.setFill()
        for index in visibleCarets(in: dirtyRect) {
            if let box = caretRect(at: carets[index].head), box.intersects(dirtyRect) { box.fill() }
        }
    }

    /// With wrapping on, a line drawn again up to the wrap edge is drawn to the view's own edge: a fold's placeholder
    /// may hang into the margin there (`CodeFolding.placeholderShape`), and must not be left half drawn.
    override func setNeedsDisplay(_ rect: NSRect, avoidAdditionalLayout flag: Bool) {
        var rect = rect
        if let container = textContainer, container.widthTracksTextView, rect.maxX >= textContainerOrigin.x + container.size.width - 1,
           rect.maxX < bounds.maxX {
            rect.size.width = bounds.maxX - rect.minX
        }
        super.setNeedsDisplay(rect, avoidAdditionalLayout: flag)
    }

    override func becomeFirstResponder() -> Bool {
        needsDisplay = true
        announceKeyboard()
        return super.becomeFirstResponder()
    }

    private var keyObservers: [NSObjectProtocol] = []

    /// The window becoming key or not changes the selections' colour (AppKit redraws only the primary's) and where
    /// typing goes.
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        keyObservers.forEach(NotificationCenter.default.removeObserver)
        keyObservers = []
        guard let window else { return }
        for name in [NSWindow.didBecomeKeyNotification, NSWindow.didResignKeyNotification] {
            keyObservers.append(NotificationCenter.default.addObserver(forName: name, object: window, queue: .main) { [weak self] _ in
                guard let self else { return }
                if self.carets.count > 1 { self.needsDisplay = true }
                self.announceKeyboard()
            })
        }
    }

    override func resignFirstResponder() -> Bool {
        needsDisplay = true
        announceKeyboard()
        return super.resignFirstResponder()
    }

    /// The carets whose text is in `rect`, found by binary search: thousands of carets cost only the visible ones.
    private func visibleCarets(in rect: NSRect) -> Range<Int> {
        guard let manager = layoutManager, let container = textContainer, !carets.isEmpty else { return 0..<0 }
        let origin = textContainerOrigin
        let glyphs = manager.glyphRange(forBoundingRectWithoutAdditionalLayout: rect.offsetBy(dx: -origin.x, dy: -origin.y), in: container)
        let characters = manager.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        let low = carets.partitionIndex { $0.end >= characters.location }
        let high = carets.partitionIndex { $0.start > NSMaxRange(characters) }
        return low..<max(low, high)
    }

    private func rects(for range: NSRange) -> [NSRect] {
        guard let manager = layoutManager, let container = textContainer, NSMaxRange(range) <= text.length else { return [] }
        let origin = textContainerOrigin
        let glyphs = manager.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
        var out: [NSRect] = []
        manager.enumerateEnclosingRects(forGlyphRange: glyphs, withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0), in: container) { box, _ in
            out.append(box.offsetBy(dx: origin.x, dy: origin.y))
        }
        return out
    }

    /// Where a caret at `index` is drawn: the height of its line, at the left edge of the character after it.
    private func caretRect(at index: Int) -> NSRect? {
        guard let manager = layoutManager, let container = textContainer else { return nil }
        let length = text.length
        let line: NSRect
        let x: CGFloat
        if index < length {
            let glyph = manager.glyphIndexForCharacter(at: index)
            line = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
            x = line.minX + manager.location(forGlyphAt: glyph).x
        } else if length == 0 || TextLines.isLineBreak(text.character(at: length - 1)) {
            line = manager.extraLineFragmentRect
            x = line.minX + container.lineFragmentPadding
        } else {
            let glyph = manager.glyphIndexForCharacter(at: length - 1)
            line = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
            x = manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).maxX
        }
        guard line.height > 0 else { return nil }
        let origin = textContainerOrigin
        // From the boundary rightwards, as the system's caret: centred on it, half would cover the glyph before.
        return NSRect(x: (x + origin.x).rounded(.down), y: line.minY + origin.y, width: Metric.caretWidth, height: line.height)
    }

    // MARK: Matching bracket

    /// With one caret beside a bracket, that bracket and its partner get a quiet fill (JetBrains' matched brace).
    private func updateBracketMatch() {
        guard let manager = layoutManager else { return }
        // Over the whole text: an edit since may have moved the pair. Nothing else here uses a temporary fill.
        if !matched.isEmpty { manager.removeTemporaryAttribute(.backgroundColor, forCharacterRange: NSRange(location: 0, length: text.length)) }
        matched = []
        let selection = selectedRange()
        guard isEditingFile, carets.isEmpty, selection.length == 0,
              let match = BracketPairs.match(in: text, at: selection.location, isCode: { [weak self] in self?.isCode($0) ?? false }) else { return }
        matched = [NSRange(location: match.open, length: 1), NSRange(location: match.close, length: 1)]
        for range in matched { manager.addTemporaryAttribute(.backgroundColor, value: Theme.bracketMatch, forCharacterRange: range) }
    }

    /// The bracket at `index` is code, not part of a string or comment (by its colour, as drawn).
    private func isCode(_ index: Int) -> Bool {
        guard let storage = textStorage, index < storage.length else { return false }
        let colour = storage.attribute(.foregroundColor, at: index, effectiveRange: nil) as? NSColor
        return colour != Highlighter.color(for: .string) && colour != Highlighter.color(for: .comment)
    }

    /// The bracket pair highlighted now, for launch-action reports.
    var matchedBrackets: [NSRange] { matched }
}

private extension CodeTextView {
    /// Where a command that only moves carets left them.
    func setCarets(_ result: EditResult, scroll: Bool = true) { setCarets(result.carets, primary: result.primary, scroll: scroll) }
}

private extension Array {
    /// The first index whose element satisfies `belongs`, for an array where every element that satisfies it
    /// comes after every one that does not.
    func partitionIndex(where belongs: (Element) -> Bool) -> Int {
        var low = 0, high = count
        while low < high {
            let middle = (low + high) / 2
            if belongs(self[middle]) { high = middle } else { low = middle + 1 }
        }
        return low
    }
}
