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
///
/// A file's folds are kept while its tab is closed and between launches (`store`, rules in `Core/SavedFolds.swift`):
/// whenever they change, and again once the regions are found after typing, a copy of the text goes to the store's
/// queue, which works out what to keep there. A file shown again with the same text gets its folds back before it is
/// drawn; one that changed meanwhile is hidden for a moment while its regions are found and the folds found among them.
final class CodeFolding: NSObject, NSLayoutManagerDelegate {
    /// Every editor's kept folds, in the app's own data folder.
    static let store = FoldStore(url: AppSupport.folder.appendingPathComponent("folds.json"))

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
    /// Counts documents shown: a keep queued for one is dropped once another is shown.
    private var shown = 0
    /// Kept folds waiting for the regions, to be found among them: the text changed since they were kept.
    private var pending: [SavedFold]?
    /// True once the folds shown are the file's own: restored, or none were kept. Until then nothing is kept, so a
    /// tab left before its folds came back still has them.
    private var foldsKnown = false
    /// The file shown has folds in the store: unfolding its last one lets them go.
    private var kept = false
    private var keepQueued = false
    /// The text is hidden while kept folds are found again, so the unfolded text does not flash first.
    private var holding = false
    /// What the last restore did, for the fold report: with the same text, how long it took on the main thread.
    private(set) var lastRestore: (kept: Int, restored: Int, sameText: Bool, took: TimeInterval)?
    private var widths: [String: CGFloat] = [:]
    /// The code's font, for a placeholder at the very end of the text, which has no character to ask.
    private var codeFont = NSFont.monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
    /// While the pointer is over the gutter every chevron shows; the one on the pointer's line is lit.
    var gutterHovered = false
    var hoveredLine: Int?
    /// True while the layout manager takes in an edit (`FoldingLayoutManager`), before the folds have moved with it.
    var isTakingEdit = false

    private static let queue = DispatchQueue(label: "initd.folding", qos: .userInitiated)
    /// How long after typing stops the regions are found again.
    private static let settle: TimeInterval = 0.25
    /// The longest the text stays hidden while kept folds are found: past this it shows, and they fold when found.
    private static let holdLimit: TimeInterval = 0.25

    func attach(to textView: CodeTextView, zones: TextZones, ruler: LineNumberRuler) {
        _ = Self.store // read off the main thread now, before the first file is shown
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

    /// Another document is about to be shown: the folds of the one leaving are kept as they are now.
    func documentWillChange() {
        work?.cancel()
        keep()
        version += 1
        shown += 1
        release()
        let opened = state.folded.map(\.hidden)
        state = FoldState()
        hasRegions = false
        pending = nil
        foldsKnown = false
        kept = false
        lastRestore = nil
        relayout(opened) // the same storage may stay (a reload of the same buffer)
    }

    /// A document is shown: folding is on for code, and a file gets back the folds it had.
    func documentShown(code: Bool, buffer: EditBuffer?, language: SyntaxLanguage?) {
        self.buffer = buffer
        self.language = language
        isEnabled = code && FoldRegions.strategy(for: language) != .none
        ruler?.folding = isEnabled ? self : nil
        guard isEnabled else { return }
        if let storage = textView?.textStorage, storage.length > 0, let font = storage.attribute(.font, at: 0, effectiveRange: nil) as? NSFont { codeFont = font }
        restoreKept()
        findRegions(after: 0)
    }

    /// The file's kept folds. With the same text they come back as they were, now, so the first drawing has them
    /// (the regions they are in suffice until the rest are found). With a text that changed they wait for the
    /// regions, found among them (`FoldMemory.restore`), the text hidden meanwhile.
    private func restoreKept() {
        foldsKnown = true
        let start = CACurrentMediaTime()
        guard let buffer, let storage = textView?.textStorage, buffer.storage === storage,
              let saved = Self.store.folds(for: buffer.path), !saved.folds.isEmpty else { return }
        kept = true
        let text = storage.string as NSString
        // The length first: a fingerprint reads the whole text.
        if saved.length == text.length, saved.fingerprint == FoldMemory.fingerprint(text) {
            let regions = saved.folds.map(\.region)
            state = FoldState(regions: regions, folded: regions)
            keepCaretInView()
            relayout(regions.map(\.hidden))
            lastRestore = (saved.folds.count, saved.folds.count, true, CACurrentMediaTime() - start)
        } else {
            foldsKnown = false
            pending = saved.folds
            hold()
        }
    }

    // MARK: Keeping the folds

    /// Hands the folds and a copy of the text to the store, which works out what to keep on its own queue. Only
    /// once the regions of this text are known: what makes copies of a block tell apart is among them.
    private func keep() {
        keepQueued = false
        guard isEnabled, foldsKnown, hasRegions, let buffer, let storage = textView?.textStorage, buffer.storage === storage else { return }
        if state.isEmpty {
            guard kept else { return }
            kept = false
            Self.store.update(buffer.path) { nil }
            return
        }
        kept = true
        let text = Unchecked((storage.string as NSString).copy() as! NSString)
        let folded = state.folded, regions = state.regions
        Self.store.update(buffer.path) { FoldMemory.save(folded: folded, regions: regions, in: text.value) }
    }

    /// Once per turn of the main loop at most: Fold All and a burst of commands copy the text once.
    private func scheduleKeep() {
        guard foldsKnown, !keepQueued, kept || !state.isEmpty else { return }
        keepQueued = true
        let document = shown
        DispatchQueue.main.async { [weak self] in
            guard let self, self.shown == document, self.keepQueued else { return }
            self.keep()
        }
    }

    /// The app is quitting: the folds as they are now.
    func keepNow() { keep() }

    private func hold() {
        guard !holding, let scrollView = textView?.enclosingScrollView else { return }
        holding = true
        scrollView.alphaValue = 0
        let document = shown
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.holdLimit) { [weak self] in
            guard let self, self.shown == document else { return }
            self.release()
        }
    }

    private func release() {
        guard holding else { return }
        holding = false
        textView?.enclosingScrollView?.alphaValue = 1
    }

    /// The first character at the top of the view, or nil at the very top.
    private func topCharacter() -> Int? {
        guard let textView, let manager = textView.layoutManager, let container = textView.textContainer,
              let clip = textView.enclosingScrollView?.contentView, (textView.textStorage?.length ?? 0) > 0 else { return nil }
        let y = clip.bounds.minY - textView.textContainerOrigin.y + 1
        guard y > 1 else { return nil }
        return manager.characterIndexForGlyph(at: manager.glyphIndex(for: NSPoint(x: 0, y: y), in: container))
    }

    /// Folds that came back after the text was scrolled to its place: the line that was at the top stays there (the
    /// fold's first line, if that line folded away).
    private func keepAtTop(_ character: Int?) {
        guard let character, let textView, let manager = textView.layoutManager, let scrollView = textView.enclosingScrollView,
              character < (textView.textStorage?.length ?? 0) else { return }
        let glyph = manager.glyphIndexForCharacter(at: state.fold(hiding: character)?.hidden.location ?? character)
        manager.ensureLayout(forGlyphRange: NSRange(location: 0, length: glyph + 1))
        let y = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil).minY + textView.textContainerOrigin.y
        let clip = scrollView.contentView
        clip.scroll(to: clip.constrainBoundsRect(NSRect(origin: NSPoint(x: clip.bounds.minX, y: y), size: clip.bounds.size)).origin)
        scrollView.reflectScrolledClipView(clip)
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

    /// Off the main thread, with the edit buffer's tokens when they are those of the text now; kept folds waiting
    /// for the regions are found among them there too.
    private func search() {
        guard isEnabled, let storage = textView?.textStorage else { return }
        let snapshot = Unchecked((storage.string as NSString).copy() as! NSString)
        let tokens = buffer.flatMap { $0.storage === storage ? $0.currentTokens : nil }
        let expected = version, language = language, waiting = pending
        Self.queue.async { [weak self] in
            let start = Date()
            let regions = FoldRegions.find(in: snapshot.value, language: language, tokens: tokens)
            let took = Date().timeIntervalSince(start)
            let found = Unchecked((regions, waiting.map { FoldMemory.restore($0, regions: regions, in: snapshot.value) }))
            DispatchQueue.main.async {
                guard let self, self.version == expected, self.isEnabled else { return }
                self.lastSearch = took
                self.found(found.value.0, restoring: found.value.1)
            }
        }
    }

    /// For launch actions: the regions now, found on the main thread if the search has not finished.
    func ensureRegions() {
        guard isEnabled, !hasRegions, let storage = textView?.textStorage else { return }
        work?.cancel()
        let text = storage.string as NSString
        let start = Date()
        let found = FoldRegions.find(in: text, language: language)
        lastSearch = Date().timeIntervalSince(start)
        version += 1 // a search already under way is for this same text, but must not apply twice
        self.found(found, restoring: pending.map { FoldMemory.restore($0, regions: found, in: text) })
    }

    /// `chosen`: which of `regions` the kept folds waiting for them are.
    private func found(_ regions: [FoldRegion], restoring chosen: [Int]? = nil) {
        let opened = state.replaceRegions(regions)
        hasRegions = true
        if let waiting = pending {
            pending = nil
            let picked = (chosen ?? []).filter(regions.indices.contains).map { regions[$0] }
            let top = topCharacter()
            let restored = state.restore(picked)
            lastRestore = (waiting.count, picked.count, false, 0)
            foldsKnown = true
            keepCaretInView()
            relayout(opened + restored)
            keepAtTop(top)
            release()
        } else {
            relayout(opened)
        }
        scheduleKeep() // the lines and the text's fingerprint as they are now, after edits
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

    /// The fold whose placeholder is under a point of the text view: among the folds on the line under it, as a
    /// placeholder hanging past the wrap edge has no glyph under the point.
    func placeholder(at point: NSPoint) -> FoldRegion? {
        guard isEnabled, !state.isEmpty, let textView, let manager = textView.layoutManager, let container = textView.textContainer else { return nil }
        let origin = textView.textContainerOrigin
        let glyph = manager.glyphIndex(for: NSPoint(x: point.x - origin.x, y: point.y - origin.y), in: container)
        var glyphs = NSRange()
        _ = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: &glyphs)
        let characters = manager.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        var index = state.firstOutermost(endingAfter: characters.location)
        while index < state.outermost.count, state.outermost[index].hidden.location < NSMaxRange(characters) {
            let fold = state.outermost[index]
            index += 1
            if fold.hidden.location >= characters.location, placeholderRect(fold)?.contains(point) == true { return fold }
        }
        return nil
    }

    /// Where a fold's placeholder is drawn, in the text view, with the gap before it.
    func placeholderRect(_ fold: FoldRegion) -> NSRect? {
        guard let textView, let manager = textView.layoutManager, let shape = placeholderShape(fold, in: manager, origin: textView.textContainerOrigin) else { return nil }
        return NSRect(x: shape.fill.minX - gap(before: fold), y: shape.fill.minY - Stroke.hairline, width: shape.fill.width + gap(before: fold) + Space.xxs,
                      height: shape.fill.height + Stroke.hairline * 2)
    }

    /// A placeholder as drawn: its fill (in the text view, given the text container's `origin` in it), the text in
    /// it, where that sits, and whether it hangs past the wrap edge.
    struct PlaceholderShape {
        let fill: NSRect
        let text: String
        let baseline: CGFloat
        let font: NSFont
        let hangs: Bool
    }

    /// Wrapped code with too little room left on a line for a placeholder keeps it on that line
    /// (`boundingBoxForControlGlyphAt` gives it only the room there is), rather than on a line of its own: it hangs
    /// into the margin as trailing spaces do, as `…` alone when the whole one would not fit there, and is pulled back
    /// over the line's end before it would be cut off at the view's edge.
    func placeholderShape(_ fold: FoldRegion, in manager: NSLayoutManager, origin: NSPoint) -> PlaceholderShape? {
        // Not `numberOfGlyphs`: that would make the glyphs of the whole file.
        guard fold.hidden.location < (manager.textStorage?.length ?? 0) else { return nil }
        let glyph = manager.glyphIndexForCharacter(at: fold.hidden.location)
        guard let container = manager.textContainer(forGlyphAt: glyph, effectiveRange: nil) else { return nil }
        let box = manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container)
        let line = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        let used = manager.lineFragmentUsedRect(forGlyphAt: glyph, effectiveRange: nil)
        let font = font(at: fold.hidden.location, in: manager)
        let gap = gap(before: fold)
        var text = fold.placeholder
        var fill = NSRect(x: box.minX + gap, y: used.minY + Stroke.hairline, width: box.width - gap - Space.xxs, height: used.height - Stroke.hairline * 2)
        let hangs = box.width < width(of: fold, font: font) - 1
        if hangs {
            let edge = (textView?.bounds.maxX ?? container.size.width + origin.x) - origin.x
            if fill.minX + textWidth(text, font: font) + Space.xxs * 2 > edge { text = "…" }
            fill.size.width = textWidth(text, font: font) + Space.xxs * 2
            fill.origin.x = min(fill.minX, edge - fill.width)
        }
        return PlaceholderShape(fill: fill.offsetBy(dx: origin.x, dy: origin.y), text: text,
                                baseline: line.minY + manager.location(forGlyphAt: glyph).y + origin.y, font: font, hangs: hangs)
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
        gap(before: fold) + textWidth(fold.placeholder, font: font) + Space.xxs * 3
    }

    private func textWidth(_ text: String, font: NSFont) -> CGFloat {
        let key = "\(font.pointSize) \(text)"
        if let width = widths[key] { return width }
        let width = ceil((text as NSString).size(withAttributes: [.font: font]).width)
        widths[key] = width
        return width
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
        guard isEnabled, !state.outermost.isEmpty, let context = NSGraphicsContext.current else { return }
        let characters = manager.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        let selection = textView?.selectedRanges.map(\.rangeValue) ?? []
        var index = state.firstOutermost(endingAfter: characters.location)
        while index < state.outermost.count, state.outermost[index].hidden.location < NSMaxRange(characters) {
            let fold = state.outermost[index]
            index += 1
            guard fold.hidden.location >= characters.location, let shape = placeholderShape(fold, in: manager, origin: origin) else { continue }
            context.saveGraphicsState()
            if shape.hangs, let textView {
                // NSTextView clips this drawing to the text container, which would cut off a placeholder hanging past
                // it: the clip is widened to the view's width for it alone, as `BlockLayoutManager` does for its bands.
                let clip = context.cgContext.boundingBoxOfClipPath
                NSBezierPath(rect: NSRect(x: textView.bounds.minX, y: clip.minY, width: textView.bounds.width, height: clip.height)).setClip()
            }
            // Inside a selection the selection's own colour shows through (grey while the editor is not focused); past
            // the wrap edge there is no selection.
            let selected = selection.contains { $0.length > 0 && NSIntersectionRange($0, fold.hidden).length == fold.hidden.length }
            if !selected || shape.hangs {
                Theme.foldPlaceholder.setFill()
                NSBezierPath(roundedRect: shape.fill, xRadius: Radius.xs, yRadius: Radius.xs).fill()
            }
            (shape.text as NSString).draw(at: NSPoint(x: shape.fill.minX + Space.xxs, y: shape.baseline - shape.font.ascender),
                                          withAttributes: [.font: shape.font, .foregroundColor: Theme.muted])
            context.restoreGraphicsState()
        }
    }

    // MARK: Laying out again

    /// After folds open or close: their text gets new glyphs and layout, the view its new height, the gutter its marks,
    /// and the store the folds.
    private func relayout(_ ranges: [NSRange]) {
        guard let textView, let manager = textView.layoutManager, let length = textView.textStorage?.length else { return }
        if !ranges.isEmpty { scheduleKeep() }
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
        var width = width(of: fold, font: font(at: charIndex, in: layoutManager))
        // Wrapped code: only the room left on the line, so the placeholder stays on its line (`placeholderShape`
        // draws it hanging into the margin). The line fragment starts at the container's left edge in code.
        let room = proposedRect.maxX - textContainer.lineFragmentPadding - glyphPosition.x
        if room < width { width = max(0, room) }
        return NSRect(x: glyphPosition.x, y: 0, width: width, height: proposedRect.height)
    }

    /// Wrapped code never starts a line with a placeholder. When a fold's first line, with the space before its
    /// brace, fills the line exactly, the word before the placeholder goes to the next line with it rather than
    /// leaving it alone there; with any room left, the placeholder stays and hangs (`boundingBoxForControlGlyphAt`).
    func layoutManager(_ layoutManager: NSLayoutManager, shouldBreakLineByWordBeforeCharacterAt charIndex: Int) -> Bool {
        state.outermost.isEmpty || state.fold(holding: charIndex) == nil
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
