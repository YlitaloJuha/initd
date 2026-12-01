import AppKit

/// How a caret came to where it is, for a caret that lands inside a fold (`FoldState.landing`).
enum CaretMove { case jump, key, pointer }

/// Code folding in the file editor: View ▸ Folding, the gutter's chevrons, a click on a placeholder. The regions and
/// their rules are `Core/FoldRegions.swift`; this is the editor's part, one per document view, so each editor group
/// folds on its own.
///
/// Folding is display only. The text storage keeps every character, so saving, undo, find, the carets and Claude
/// see the file as it is. The layout manager hides a fold as it makes glyphs (this object is its delegate): the
/// fold's characters get null glyphs, their line breaks no longer break, so the lines after the first join it, and
/// the fold's first character becomes a control glyph as wide as the placeholder, which `FoldingLayoutManager` draws.
/// This is TextKit's own way to hide text (not a second, shorter storage to map every offset through), and with
/// non-contiguous layout only what is on screen is laid out again. An edit that touches a fold opens it; a caret that
/// jumps into one (find, go to line, a declaration) opens it; the arrow keys and the pointer step over it.
final class CodeFolding: NSObject, NSLayoutManagerDelegate {
    private weak var textView: CodeTextView?
    private weak var zones: TextZones?
    private weak var ruler: LineNumberRuler?
    private(set) var state = FoldState()
    /// On while code is shown (not prose, diffs or images).
    private(set) var isEnabled = false
    /// True once the regions of the text shown have been found.
    private(set) var hasRegions = false
    /// How long the last search for regions took, off the main thread.
    private(set) var lastSearch: TimeInterval = 0
    private(set) var language: SyntaxLanguage?
    private weak var buffer: EditBuffer?
    /// Counts edits and documents, so regions found for an older text are dropped.
    private var version = 0
    private var work: DispatchWorkItem?
    /// The folds of tabs that are not in front, by path.
    private var memory: [String: Memory] = [:]
    /// Folds to put back once the regions are found (the tab's text changed while it was away): each fold's first
    /// line and that line's text.
    private var pendingHeaders: [Int: String]?
    private var widths: [String: CGFloat] = [:]
    /// The code's font, for a placeholder at the very end of the text, which has no character to ask.
    private var codeFont = NSFont.monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
    /// While the pointer is over the gutter every chevron shows; the one on the pointer's line is lit.
    var gutterHovered = false
    var hoveredLine: Int?
    /// True while the layout manager takes in an edit (`FoldingLayoutManager`), before the folds have moved with it.
    var isTakingEdit = false

    private struct Memory {
        let buffer: ObjectIdentifier
        let version: Int
        let state: FoldState
        let headers: [Int: String]
    }

    private static let queue = DispatchQueue(label: "initd.folding", qos: .userInitiated)
    /// How long after typing stops the regions are found again.
    private static let settle: TimeInterval = 0.25

    func attach(to textView: CodeTextView, zones: TextZones, ruler: LineNumberRuler) {
        self.textView = textView
        self.zones = zones
        self.ruler = ruler
        // TextZones made itself the delegate for the room between lines: its calls are passed on below.
        textView.layoutManager?.delegate = self
        (textView.layoutManager as? FoldingLayoutManager)?.folding = self
        textView.folding = self
        textView.setAccessibilityCustomActions([
            NSAccessibilityCustomAction(name: "Fold") { [weak self] in self?.foldAtCaret() ?? false },
            NSAccessibilityCustomAction(name: "Unfold") { [weak self] in self?.unfoldAtCaret() ?? false },
            NSAccessibilityCustomAction(name: "Fold all") { [weak self] in self?.foldAll() ?? false },
            NSAccessibilityCustomAction(name: "Unfold all") { [weak self] in self?.unfoldAll() ?? false },
        ])
    }

    // MARK: Documents

    /// Another document is about to be shown: the folds of an edited file are remembered for when its tab is back.
    func documentWillChange() {
        work?.cancel()
        version += 1
        if isEnabled, let buffer {
            memory[buffer.path] = state.isEmpty ? nil
                : Memory(buffer: ObjectIdentifier(buffer), version: buffer.version, state: state, headers: foldedHeaders())
        }
        let opened = state.folded.map(\.hidden)
        state = FoldState()
        hasRegions = false
        pendingHeaders = nil
        relayout(opened) // the same storage may stay (a reload of the same buffer)
    }

    /// A document is shown: folding is on for code, and an edited file gets its folds back.
    func documentShown(code: Bool, buffer: EditBuffer?, language: SyntaxLanguage?) {
        self.buffer = buffer
        self.language = language
        isEnabled = code && FoldRegions.strategy(for: language) != .none
        ruler?.folding = isEnabled ? self : nil
        guard isEnabled else { return }
        if let storage = textView?.textStorage, storage.length > 0, let font = storage.attribute(.font, at: 0, effectiveRange: nil) as? NSFont { codeFont = font }
        if let buffer, let saved = memory[buffer.path] {
            if saved.buffer == ObjectIdentifier(buffer), saved.version == buffer.version {
                state = saved.state
                hasRegions = true
                relayout(state.folded.map(\.hidden))
            } else {
                pendingHeaders = saved.headers
            }
        }
        findRegions(after: 0)
    }

    /// Each fold's first line (0-based) and that line's text, in the text as it is now.
    private func foldedHeaders() -> [Int: String] {
        guard let text = textView?.textStorage?.string as NSString? else { return [:] }
        let lines = ruler?.currentLines ?? LineIndex(text as String)
        var headers: [Int: String] = [:]
        for fold in state.folded { headers[lines.line(containing: fold.hidden.location)] = Self.header(of: fold, in: text) }
        return headers
    }

    /// A region's first line, trimmed.
    private static func header(of region: FoldRegion, in text: NSString) -> String {
        guard region.lineStart < text.length else { return "" }
        return text.substring(with: text.lineRange(for: NSRange(location: region.lineStart, length: 0))).trimmingCharacters(in: .whitespacesAndNewlines)
    }

    // MARK: Finding regions

    /// An edit (from `FoldingLayoutManager`, once the layout manager has taken it in): folds after it move, a fold
    /// it touched opens at once, and the regions are found again when typing stops.
    func textEdited(_ range: NSRange, changeInLength delta: Int) {
        guard isEnabled else { return }
        version += 1
        let opened = state.edited(range, changeInLength: delta)
        if !opened.isEmpty { relayout(opened) }
        findRegions(after: Self.settle)
    }

    private func findRegions(after delay: TimeInterval) {
        work?.cancel()
        let item = DispatchWorkItem { [weak self] in self?.search() }
        work = item
        DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: item)
    }

    /// Off the main thread, with the edit buffer's tokens when they are those of the text now.
    private func search() {
        guard isEnabled, let storage = textView?.textStorage else { return }
        let snapshot = Unchecked((storage.string as NSString).copy() as! NSString)
        let tokens = buffer.flatMap { $0.storage === storage ? $0.currentTokens : nil }
        let expected = version, language = language
        Self.queue.async { [weak self] in
            let start = Date()
            let found = Unchecked(FoldRegions.find(in: snapshot.value, language: language, tokens: tokens))
            let took = Date().timeIntervalSince(start)
            DispatchQueue.main.async {
                guard let self, self.version == expected, self.isEnabled else { return }
                self.lastSearch = took
                self.found(found.value)
            }
        }
    }

    /// For launch actions: the regions now, found on the main thread if the search has not finished.
    func ensureRegions() {
        guard isEnabled, !hasRegions, let storage = textView?.textStorage else { return }
        work?.cancel()
        let start = Date()
        let found = FoldRegions.find(in: storage.string as NSString, language: language)
        lastSearch = Date().timeIntervalSince(start)
        version += 1 // a search already under way is for this same text, but must not apply twice
        self.found(found)
    }

    private func found(_ regions: [FoldRegion]) {
        var opened = state.replaceRegions(regions)
        hasRegions = true
        if let headers = pendingHeaders, let text = textView?.textStorage?.string as NSString? {
            pendingHeaders = nil
            opened += state.foldHeaders(headers) { Self.header(of: $0, in: text) }
            keepCaretInView()
        }
        relayout(opened)
    }

    // MARK: Commands

    var canFoldAtCaret: Bool { caret.map { state.regionToFold(at: $0) != nil } ?? false }
    var canUnfoldAtCaret: Bool { caret.map { state.foldToUnfold(at: $0) != nil } ?? false }

    private var caret: Int? { isEnabled ? textView?.selectedRange().location : nil }

    /// Fold (⌥⌘[): the innermost open region around the caret.
    @discardableResult
    func foldAtCaret() -> Bool {
        guard let caret, let region = state.regionToFold(at: caret) else { return false }
        fold(region)
        return true
    }

    /// Unfold (⌥⌘]): the fold on the caret's line.
    @discardableResult
    func unfoldAtCaret() -> Bool {
        guard let caret, let fold = state.foldToUnfold(at: caret) else { return false }
        relayout(state.unfold(fold.hidden).map { [$0] } ?? [])
        return true
    }

    @discardableResult
    func foldAll() -> Bool {
        guard isEnabled else { return false }
        relayout(state.foldAll())
        keepCaretInView()
        return true
    }

    @discardableResult
    func unfoldAll() -> Bool {
        guard isEnabled else { return false }
        relayout(state.unfoldAll())
        return true
    }

    /// Fold Level n: the first n - 1 levels show, everything deeper folds.
    func foldLevel(_ level: Int) {
        guard isEnabled else { return }
        relayout(state.foldLevel(level))
        keepCaretInView()
    }

    /// The gutter's chevron on a line (its range): folds or unfolds the region that starts there.
    @discardableResult
    func toggle(line: NSRange) -> Bool {
        guard isEnabled, let region = state.region(on: line) else { return false }
        if state.isFolded(region) {
            relayout(state.unfold(region.hidden).map { [$0] } ?? [])
        } else {
            fold(region)
        }
        return true
    }

    private func fold(_ region: FoldRegion) {
        relayout(state.fold(region).map { [$0] } ?? [])
        keepCaretInView()
    }

    /// Opens whatever hides `location` (a jump is about to land there).
    func reveal(_ location: Int) {
        guard isEnabled, !state.isEmpty else { return }
        let opened = state.reveal(location)
        if !opened.isEmpty { relayout(opened) }
    }

    /// A caret the fold just hid goes to the fold's start, before the placeholder, as in JetBrains IDEs.
    private func keepCaretInView() {
        guard let textView else { return }
        let selection = textView.selectedRange()
        guard let fold = state.fold(hiding: selection.location) ?? state.fold(hiding: NSMaxRange(selection)) else { return }
        textView.setSelectedRange(NSRange(location: fold.hidden.location, length: 0))
    }

    // MARK: Carets

    /// Where a selection being set lands (`CodeTextView.setSelectedRanges`): a jump into a fold opens it; the arrow
    /// keys go on to its far side; the pointer stops at its nearer side.
    func landing(_ ranges: [NSValue], from old: [NSValue], by move: CaretMove) -> [NSValue] {
        guard isEnabled, !state.isEmpty, !isTakingEdit else { return ranges }
        let previous = old.first?.rangeValue
        var opened: [NSRange] = []
        var landed: [NSValue] = []
        for value in ranges {
            let range = value.rangeValue
            var ends = [range.location, NSMaxRange(range)]
            let before = [previous?.location, previous.map(NSMaxRange)]
            for index in 0..<2 where state.fold(hiding: ends[index]) != nil {
                switch move {
                case .jump: opened += state.reveal(ends[index])
                case .key: ends[index] = state.landing(ends[index], by: .key(forward: ends[index] >= (before[index] ?? ends[index]))).location
                case .pointer: ends[index] = state.landing(ends[index], by: .pointer).location
                }
            }
            landed.append(NSValue(range: NSRange(location: ends[0], length: max(0, ends[1] - ends[0]))))
        }
        if !opened.isEmpty { relayout(opened) }
        return landed
    }

    /// Carets other than the selection, put in place by a command: any in a fold open it.
    func reveal(carets: [Caret]) {
        guard isEnabled, !state.isEmpty else { return }
        var opened: [NSRange] = []
        for caret in carets { opened += state.reveal(caret.anchor) + state.reveal(caret.head) }
        if !opened.isEmpty { relayout(opened) }
    }

    // MARK: Placeholders

    /// The fold whose placeholder is under a point of the text view.
    func placeholder(at point: NSPoint) -> FoldRegion? {
        guard isEnabled, !state.isEmpty, let textView, let manager = textView.layoutManager, let container = textView.textContainer else { return nil }
        let origin = textView.textContainerOrigin
        let glyph = manager.glyphIndex(for: NSPoint(x: point.x - origin.x, y: point.y - origin.y), in: container)
        let character = manager.characterIndexForGlyph(at: glyph)
        guard let fold = state.fold(holding: character), let rect = placeholderRect(fold), rect.contains(point) else { return nil }
        return fold
    }

    /// Where a fold's placeholder is drawn, in the text view.
    func placeholderRect(_ fold: FoldRegion) -> NSRect? {
        // Not `numberOfGlyphs`: that would make the glyphs of the whole file.
        guard let textView, let manager = textView.layoutManager, let container = textView.textContainer,
              fold.hidden.location < (textView.textStorage?.length ?? 0) else { return nil }
        let glyph = manager.glyphIndexForCharacter(at: fold.hidden.location)
        let box = manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
        let used = manager.lineFragmentUsedRect(forGlyphAt: glyph, effectiveRange: nil)
        let origin = textView.textContainerOrigin
        return NSRect(x: box.minX, y: used.minY, width: box.width, height: used.height).offsetBy(dx: origin.x, dy: origin.y)
    }

    /// A click on a placeholder opens its fold, with the caret where the fold began.
    func clickPlaceholder(at point: NSPoint) -> Bool {
        guard let fold = placeholder(at: point) else { return false }
        relayout(state.unfold(fold.hidden).map { [$0] } ?? [])
        textView?.setSelectedRange(NSRange(location: fold.hidden.location, length: 0))
        return true
    }

    /// The room a placeholder takes: its text with a little space inside the fill and around it.
    private func width(of fold: FoldRegion, font: NSFont) -> CGFloat {
        let key = "\(font.pointSize) \(fold.placeholder)"
        let text = widths[key] ?? ceil((fold.placeholder as NSString).size(withAttributes: [.font: font]).width)
        widths[key] = text
        return gap(before: fold) + text + Space.xxs * 3
    }

    /// The space before a placeholder's fill: a brace's stands in the code (`f() {…}`), the end of a line's after a
    /// gap, as a space would be (`def run(): …`).
    private func gap(before fold: FoldRegion) -> CGFloat {
        fold.kind == .brackets || fold.kind == .comment ? Space.xxs : Space.s
    }

    private func font(at index: Int, in manager: NSLayoutManager) -> NSFont {
        (manager.textStorage.flatMap { index < $0.length ? $0.attribute(.font, at: index, effectiveRange: nil) as? NSFont : nil })
            ?? codeFont
    }

    /// Each fold's placeholder on the glyphs being drawn: muted text on a quiet fill, or on the selection while the
    /// selection holds the whole fold.
    func drawPlaceholders(forGlyphRange glyphs: NSRange, at origin: NSPoint, in manager: NSLayoutManager) {
        guard isEnabled, !state.outermost.isEmpty else { return }
        let characters = manager.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        let selection = textView?.selectedRanges.map(\.rangeValue) ?? []
        var index = state.firstOutermost(endingAfter: characters.location)
        while index < state.outermost.count, state.outermost[index].hidden.location < NSMaxRange(characters) {
            let fold = state.outermost[index]
            index += 1
            guard fold.hidden.location >= characters.location else { continue }
            let glyph = manager.glyphIndexForCharacter(at: fold.hidden.location)
            guard let container = manager.textContainer(forGlyphAt: glyph, effectiveRange: nil) else { continue }
            let box = manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
            let line = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
            let used = manager.lineFragmentUsedRect(forGlyphAt: glyph, effectiveRange: nil)
            let font = font(at: fold.hidden.location, in: manager)
            let gap = gap(before: fold)
            let fill = NSRect(x: box.minX + gap, y: used.minY + Stroke.hairline, width: box.width - gap - Space.xxs, height: used.height - Stroke.hairline * 2)
                .offsetBy(dx: origin.x, dy: origin.y)
            // Inside a selection the selection's own colour shows through (grey while the editor is not focused).
            let selected = selection.contains { $0.length > 0 && NSIntersectionRange($0, fold.hidden).length == fold.hidden.length }
            if !selected {
                Theme.foldPlaceholder.setFill()
                NSBezierPath(roundedRect: fill, xRadius: Radius.xs, yRadius: Radius.xs).fill()
            }
            let baseline = line.minY + manager.location(forGlyphAt: glyph).y + origin.y
            (fold.placeholder as NSString).draw(at: NSPoint(x: fill.minX + Space.xxs, y: baseline - font.ascender),
                                                withAttributes: [.font: font, .foregroundColor: Theme.muted])
        }
    }

    // MARK: Laying out again

    /// After folds open or close: their text gets new glyphs and layout, the view its new height, the gutter its marks.
    private func relayout(_ ranges: [NSRange]) {
        guard let textView, let manager = textView.layoutManager, let length = textView.textStorage?.length else { return }
        if !ranges.isEmpty, length > 0 {
            // Fold All on a long file: one span, not thousands of calls.
            let spans = ranges.count > 32 ? [ranges.dropFirst().reduce(ranges[0]) { NSUnionRange($0, $1) }] : ranges
            for span in spans {
                let clamped = NSIntersectionRange(span, NSRange(location: 0, length: length))
                guard clamped.length > 0 else { continue }
                manager.invalidateGlyphs(forCharacterRange: clamped, changeInLength: 0, actualCharacterRange: nil)
                manager.invalidateLayout(forCharacterRange: clamped, actualCharacterRange: nil)
            }
            textView.sizeToFit()
        }
        textView.needsDisplay = true
        ruler?.needsDisplay = true
    }

    // MARK: Layout manager delegate

    /// Hides each fold's characters: null glyphs, and a control glyph for its first, where the placeholder goes.
    func layoutManager(_ layoutManager: NSLayoutManager, shouldGenerateGlyphs glyphs: UnsafePointer<CGGlyph>,
                       properties: UnsafePointer<NSLayoutManager.GlyphProperty>, characterIndexes: UnsafePointer<Int>,
                       font: NSFont, forGlyphRange glyphRange: NSRange) -> Int {
        let folds = state.outermost
        guard !folds.isEmpty, glyphRange.length > 0 else { return 0 }
        var index = state.firstOutermost(endingAfter: characterIndexes[0])
        guard index < folds.count, folds[index].hidden.location <= characterIndexes[glyphRange.length - 1] else { return 0 }
        var changed = Array(UnsafeBufferPointer(start: properties, count: glyphRange.length))
        var placed = -1 // the fold whose placeholder glyph is made, so a character of two glyphs gets one
        for k in 0..<glyphRange.length {
            let character = characterIndexes[k]
            while index < folds.count, NSMaxRange(folds[index].hidden) <= character { index += 1 }
            guard index < folds.count else { break }
            let hidden = folds[index].hidden
            guard character >= hidden.location else { continue }
            if character == hidden.location, placed != index {
                changed[k] = .controlCharacter
                placed = index
            } else {
                changed[k] = .null
            }
        }
        changed.withUnsafeBufferPointer { buffer in
            layoutManager.setGlyphs(glyphs, properties: buffer.baseAddress!, characterIndexes: characterIndexes, font: font, forGlyphRange: glyphRange)
        }
        return glyphRange.length
    }

    /// A fold's first character makes room for the placeholder; its line breaks do not break.
    func layoutManager(_ layoutManager: NSLayoutManager, shouldUse action: NSLayoutManager.ControlCharacterAction,
                       forControlCharacterAt charIndex: Int) -> NSLayoutManager.ControlCharacterAction {
        guard !state.outermost.isEmpty, let fold = state.fold(holding: charIndex) else { return action }
        return fold.hidden.location == charIndex ? .whitespace : .zeroAdvancement
    }

    func layoutManager(_ layoutManager: NSLayoutManager, boundingBoxForControlGlyphAt glyphIndex: Int, for textContainer: NSTextContainer,
                       proposedLineFragment proposedRect: NSRect, glyphPosition: NSPoint, characterIndex charIndex: Int) -> NSRect {
        guard let fold = state.fold(holding: charIndex), fold.hidden.location == charIndex else {
            return NSRect(x: glyphPosition.x, y: 0, width: 0, height: proposedRect.height)
        }
        return NSRect(x: glyphPosition.x, y: 0, width: width(of: fold, font: font(at: charIndex, in: layoutManager)), height: proposedRect.height)
    }

    // The room between lines for other views (`TextZones`), which was the delegate before.
    func layoutManager(_ layoutManager: NSLayoutManager, paragraphSpacingAfterGlyphAt glyphIndex: Int, withProposedLineFragmentRect rect: NSRect) -> CGFloat {
        zones?.layoutManager(layoutManager, paragraphSpacingAfterGlyphAt: glyphIndex, withProposedLineFragmentRect: rect) ?? 0
    }

    func layoutManager(_ layoutManager: NSLayoutManager, paragraphSpacingBeforeGlyphAt glyphIndex: Int, withProposedLineFragmentRect rect: NSRect) -> CGFloat {
        zones?.layoutManager(layoutManager, paragraphSpacingBeforeGlyphAt: glyphIndex, withProposedLineFragmentRect: rect) ?? 0
    }

    func layoutManager(_ layoutManager: NSLayoutManager, didCompleteLayoutFor textContainer: NSTextContainer?, atEnd layoutFinishedFlag: Bool) {
        zones?.layoutManager(layoutManager, didCompleteLayoutFor: textContainer, atEnd: layoutFinishedFlag)
    }
}

/// The editor's layout manager: tells its `CodeFolding` about edits once it has taken them in (so a fold an edit
/// touched is laid out again with the right offsets), and draws the folds' placeholders.
final class FoldingLayoutManager: BlockLayoutManager {
    weak var folding: CodeFolding?

    override func processEditing(for textStorage: NSTextStorage, edited editMask: NSTextStorageEditActions, range newCharRange: NSRange,
                                 changeInLength delta: Int, invalidatedRange invalidatedCharRange: NSRange) {
        // The text view moves its selection along with the edit in here, before the folds have moved: that is not
        // a caret landing in a fold.
        folding?.isTakingEdit = true
        super.processEditing(for: textStorage, edited: editMask, range: newCharRange, changeInLength: delta, invalidatedRange: invalidatedCharRange)
        folding?.isTakingEdit = false
        if editMask.contains(.editedCharacters) { folding?.textEdited(newCharRange, changeInLength: delta) }
    }

    override func drawGlyphs(forGlyphRange glyphsToShow: NSRange, at origin: NSPoint) {
        super.drawGlyphs(forGlyphRange: glyphsToShow, at: origin)
        folding?.drawPlaceholders(forGlyphRange: glyphsToShow, at: origin, in: self)
    }
}

// MARK: - The gutter's chevrons

extension LineNumberRuler {
    /// The column at the gutter's right edge, beside the code, for the fold chevrons (as VS Code and JetBrains have it).
    static let foldColumnWidth = Space.l

    /// The fold column's width: none for diffs and text that does not fold.
    var foldColumn: CGFloat { folding != nil && diff == nil ? Self.foldColumnWidth : 0 }

    /// The chevron of the region that starts on a line (its range): always on a folded line, pointing right; on the
    /// others only while the pointer is over the gutter, pointing down, as in JetBrains IDEs.
    func drawFoldChevron(line: NSRange, fragment: NSRect, origin: NSPoint, textView: NSTextView) {
        guard let folding, foldColumn > 0, let region = folding.state.region(on: line) else { return }
        let folded = folding.state.isFolded(region)
        guard folded || folding.gutterHovered else { return }
        let top = convert(NSPoint(x: 0, y: fragment.minY + origin.y), from: textView).y
        let bottom = convert(NSPoint(x: 0, y: fragment.maxY + origin.y), from: textView).y
        let size = IconSize.small
        let box = NSRect(x: ruleThickness - foldColumn + (foldColumn - size) / 2, y: (top + bottom) / 2 - size / 2, width: size, height: size)
        let reach = size / 4 // half the chevron's depth
        let path = NSBezierPath()
        path.lineWidth = Stroke.ring
        path.lineCapStyle = .round
        path.lineJoinStyle = .round
        if folded {
            path.move(to: NSPoint(x: box.midX - reach, y: box.midY - reach * 2))
            path.line(to: NSPoint(x: box.midX + reach, y: box.midY))
            path.line(to: NSPoint(x: box.midX - reach, y: box.midY + reach * 2))
        } else {
            let tip = isFlipped ? reach : -reach
            path.move(to: NSPoint(x: box.midX - reach * 2, y: box.midY - tip))
            path.line(to: NSPoint(x: box.midX, y: box.midY + tip))
            path.line(to: NSPoint(x: box.midX + reach * 2, y: box.midY - tip))
        }
        (folding.hoveredLine == line.location || folded ? Theme.lineNumberActive : Theme.lineNumber).setStroke()
        path.stroke()
    }

    /// A click in the fold column folds or unfolds the region on that line. True when there was one.
    func clickFold(at point: NSPoint) -> Bool {
        guard let folding, foldColumn > 0, point.x >= ruleThickness - foldColumn, let line = foldLine(at: point) else { return false }
        return folding.toggle(line: line)
    }

    /// The line (its range in the text) under a point of the gutter; a folded line's is the line it starts on.
    func foldLine(at point: NSPoint) -> NSRange? {
        guard let textView = clientView as? NSTextView, let manager = textView.layoutManager, let container = textView.textContainer,
              let storage = textView.textStorage, storage.length > 0 else { return nil }
        let inText = convert(point, to: textView)
        let glyph = manager.glyphIndex(for: NSPoint(x: 0, y: inText.y - textView.textContainerOrigin.y), in: container)
        let character = min(manager.characterIndexForGlyph(at: glyph), storage.length - 1)
        return (storage.string as NSString).lineRange(for: NSRange(location: character, length: 0))
    }

    /// The pointer over the gutter shows every chevron and lights the one on its line; leaving hides them again.
    func hoverFolds(at point: NSPoint?) {
        guard let folding, foldColumn > 0 else { return }
        let inside = point.map { bounds.contains($0) } ?? false
        let line = inside ? point.flatMap(foldLine(at:))?.location : nil
        guard inside != folding.gutterHovered || line != folding.hoveredLine else { return }
        folding.gutterHovered = inside
        folding.hoveredLine = line
        needsDisplay = true
    }

    /// A line hidden inside a fold has no number: the fold that hides the line starting at `start`, if any.
    func foldHiding(lineStart start: Int) -> NSRange? {
        folding?.state.fold(hiding: start)?.hidden
    }
}
