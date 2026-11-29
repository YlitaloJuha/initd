import AppKit

/// Selection, Copy and Find across the conversation's rows. Each row is its own small text view, so the selection
/// lives here (`TranscriptSelection`, in row and offset) and every row in view shows its part of it. A drag that
/// starts in a row is tracked here rather than by that row's text view, so it can run on into the rows above and
/// below, scrolling as it goes. Find is an `NSTextFinder` whose client is this object: it searches every row's text
/// as shown, joined into one string (`TranscriptCorpus`). Folded steps are searched as their one line; what is
/// inside them is skipped until they are opened.
final class TranscriptSelector: NSObject, NSTextFinderClient {
    private weak var table: NSTableView?
    private weak var scrollView: NSScrollView?

    /// How many rows there are, and a row's text as its text view shows it ("" for a row of pictures).
    var rowCount: () -> Int = { 0 }
    var shownText: (Int) -> NSString = { _ in "" }
    /// Lays out the rows around the view after a scroll, so the ones in view have their real heights.
    var settle: () -> Void = {}
    /// A key pressed with focus in the conversation (a row's text, or the table): true when it was used, for
    /// a waiting question's number keys and Return.
    var onKey: (NSEvent) -> Bool = { _ in false }

    private(set) var selection: TranscriptSelection?
    let finder = NSTextFinder()
    /// True while this object sets a row's selection, so the row does not report it back.
    private var applying = false
    /// The text find searches. Built on the main thread (rendering a row is AppKit work), but the finder's
    /// incremental search reads it from a background thread, so it is only ever replaced whole, under the lock.
    private var corpus: TranscriptCorpus?
    private let corpusLock = NSLock()

    func attach(table: NSTableView, scrollView: NSScrollView) {
        self.table = table
        self.scrollView = scrollView
        finder.client = self
        finder.findBarContainer = scrollView
        finder.isIncrementalSearchingEnabled = true
        finder.incrementalSearchingShouldDimContentView = true
    }

    // MARK: Changes

    /// The rows' text changed (a row added, redrawn, streamed into). While the find bar is open its search goes on
    /// in the background, so the new text is built now; otherwise when find next needs it.
    func rowsChanged() {
        guard let old = snapshot else { return }
        guard findBarOpen else {
            finder.noteClientStringWillChange()
            store(nil)
            return
        }
        // A row drawn again with the same text (a footer's state, a card's buttons) must not restart the search:
        // that would clear its count and highlights.
        let made = build()
        guard !made.string.isEqual(to: old.string as String) else { return }
        finder.noteClientStringWillChange()
        store(made)
    }

    /// The find bar's state as text, for a launch option (`findreport:`): a find bar in a window in the background
    /// cannot be judged from a picture alone.
    var report: String {
        let selected = selection.map { "\($0.start.row):\($0.start.offset)–\($0.end.row):\($0.end.offset) “\(selectedText)”" } ?? "none"
        return "find bar open: \(findBarOpen)\nmatches: \(finder.incrementalMatchRanges.count)\nselection: \(selected)\n"
    }

    /// Another conversation came forward.
    func reset() {
        selection = nil
        finder.noteClientStringWillChange()
        store(findBarOpen ? build() : nil)
        finder.cancelFindIndicator()
    }

    private var findBarOpen: Bool { scrollView?.isFindBarVisible ?? false }

    private var snapshot: TranscriptCorpus? {
        corpusLock.lock()
        defer { corpusLock.unlock() }
        return corpus
    }

    private func store(_ made: TranscriptCorpus?) {
        corpusLock.lock()
        corpus = made
        corpusLock.unlock()
    }

    private func build() -> TranscriptCorpus {
        TranscriptCorpus(rows: (0..<rowCount()).map(shownText))
    }

    /// The text as find sees it: on the main thread built when missing; on the search's own thread the last one built.
    private var current: TranscriptCorpus {
        if let made = snapshot { return made }
        guard Thread.isMainThread else { return TranscriptCorpus(rows: []) }
        let made = build()
        store(made)
        return made
    }

    // MARK: Selection

    func select(_ selection: TranscriptSelection?) {
        self.selection = selection
        applyToRowsInView()
    }

    /// Shows the selection's part in a row's text view: when the row is set up, and whenever the selection moves.
    func apply(to textView: NSTextView, row: Int) {
        let length = (textView.string as NSString).length
        let range = selection?.range(inRow: row, length: length) ?? NSRange(location: 0, length: 0)
        guard textView.selectedRange() != range else { return }
        applying = true
        textView.setSelectedRange(range)
        applying = false
    }

    private func applyToRowsInView() {
        table?.enumerateAvailableRowViews { rowView, row in
            guard let cell = rowView.view(atColumn: 0) as? TranscriptTextCell else { return }
            apply(to: cell.textView, row: row)
        }
    }

    /// A row's own text view changed its selection (a double-click on a word, the keyboard): that is the selection now.
    func rowSelected(_ range: NSRange, in row: Int) {
        guard !applying else { return }
        selection = TranscriptSelection(row: row, range: range)
        applyToRowsInView()
    }

    var selectedText: String {
        guard let selection, !selection.isEmpty else { return "" }
        return selection.plainText { self.shownText($0) as String }
    }

    func selectAll() {
        let count = rowCount()
        guard count > 0 else { return }
        select(TranscriptSelection(anchor: TranscriptPoint(row: 0, offset: 0), focus: TranscriptPoint(row: count - 1, offset: shownText(count - 1).length)))
    }

    @discardableResult
    func copySelection() -> Bool {
        let text = selectedText
        guard !text.isEmpty else { return false }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        return true
    }

    // MARK: Dragging

    /// Follows a press from its start until the button comes up. A press that does not move clears the selection
    /// (and leaves an insertion point where it was); a drag selects from there to the pointer, across rows,
    /// scrolling when the pointer leaves the view. Shift extends the selection there is.
    func track(_ event: NSEvent) {
        guard let table, let window = table.window else { return }
        let pressed = point(at: event.locationInWindow)
        let extending = event.modifierFlags.contains(.shift) && selection != nil
        let anchor = extending ? selection!.anchor : pressed
        select(TranscriptSelection(anchor: anchor, focus: pressed))
        window.makeFirstResponder(table)
        var last = event
        var dragging = extending
        NSEvent.startPeriodicEvents(afterDelay: 0.1, withPeriod: 0.05)
        defer { NSEvent.stopPeriodicEvents() }
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp, .periodic]) {
            if next.type == .leftMouseUp { break }
            if next.type == .leftMouseDragged { last = next }
            if !dragging {
                let moved = hypot(last.locationInWindow.x - event.locationInWindow.x, last.locationInWindow.y - event.locationInWindow.y)
                guard moved >= 3 else { continue }
                dragging = true
            }
            // Past the top or bottom of the view, the view scrolls; periodic events keep it scrolling while the
            // pointer stays there.
            if table.autoscroll(with: last) { settle() }
            select(TranscriptSelection(anchor: anchor, focus: point(at: last.locationInWindow)))
        }
    }

    /// The place in the conversation under a point in the window: above everything is the start, below
    /// everything the end, a picture row its start.
    private func point(at location: NSPoint) -> TranscriptPoint {
        guard let table else { return TranscriptPoint(row: 0, offset: 0) }
        let count = rowCount()
        guard count > 0 else { return TranscriptPoint(row: 0, offset: 0) }
        let inTable = table.convert(location, from: nil)
        if inTable.y < 0 { return TranscriptPoint(row: 0, offset: 0) }
        if inTable.y >= table.bounds.height { return TranscriptPoint(row: count - 1, offset: shownText(count - 1).length) }
        var row = table.row(at: NSPoint(x: table.bounds.midX, y: inTable.y))
        if row < 0 { row = count - 1 }
        guard let textView = textView(row) else { return TranscriptPoint(row: row, offset: 0) }
        return TranscriptPoint(row: row, offset: textView.characterIndexForInsertion(at: textView.convert(location, from: nil)))
    }

    private func textView(_ row: Int) -> NSTextView? {
        guard let table, row >= 0, row < table.numberOfRows else { return nil }
        return (table.view(atColumn: 0, row: row, makeIfNecessary: false) as? TranscriptTextCell)?.textView
    }

    // MARK: Menu actions

    /// Copy, Select All and the find actions, for the rows' text views and the table alike.
    func handles(_ action: Selector?) -> Bool {
        [#selector(NSText.copy(_:)), #selector(NSText.selectAll(_:)), #selector(NSTextView.performFindPanelAction(_:)),
         #selector(NSResponder.performTextFinderAction(_:))].contains(action)
    }

    func validate(_ item: NSValidatedUserInterfaceItem) -> Bool {
        switch item.action {
        case #selector(NSText.copy(_:)): return !(selection?.isEmpty ?? true)
        case #selector(NSText.selectAll(_:)): return rowCount() > 0
        default: return NSTextFinder.Action(rawValue: item.tag).map(finder.validateAction) ?? false
        }
    }

    /// Find…, Find Next and the rest: the menu item's tag is the `NSTextFinder.Action`.
    func performFind(_ sender: Any?) {
        guard let tag = (sender as? NSValidatedUserInterfaceItem)?.tag, let action = NSTextFinder.Action(rawValue: tag) else { return }
        perform(action)
    }

    func perform(_ action: NSTextFinder.Action) {
        guard finder.validateAction(action) else { return }
        _ = current // the search that follows may run in the background, where it cannot be built
        finder.performAction(action)
    }

    // MARK: NSTextFinderClient

    override var isSelectable: Bool { true }
    var allowsMultipleSelection: Bool { false }
    var isEditable: Bool { false }

    /// The text row by row, each a search boundary. (With only `string`, the finder's incremental search found
    /// nothing; given row by row it searches in the background and counts and highlights every match.)
    func string(at characterIndex: Int, effectiveRange outRange: NSRangePointer, endsWithSearchBoundary outFlag: UnsafeMutablePointer<ObjCBool>) -> String {
        let corpus = current
        let range = corpus.range(ofRow: corpus.row(at: characterIndex), withNewline: true)
        outRange.pointee = range
        outFlag.pointee = true
        return corpus.string.substring(with: range)
    }

    func stringLength() -> Int { current.string.length }

    var firstSelectedRange: NSRange {
        selection.map { current.range(of: $0) } ?? NSRange(location: 0, length: 0)
    }

    var selectedRanges: [NSValue] {
        get { [NSValue(range: firstSelectedRange)] }
        set {
            guard let range = newValue.first?.rangeValue else { return }
            select(current.selection(of: range))
        }
    }

    /// The finder calls this for each match it moves to. The match becomes the selection, so it stays highlighted
    /// after the find indicator fades, ⌘G goes on from there, and Copy takes it.
    func scrollRangeToVisible(_ range: NSRange) {
        select(current.selection(of: range))
        reveal(range)
    }

    /// Brings a range into view: its row first (laid out on arrival), then the range itself, with room around it.
    func reveal(_ range: NSRange) {
        guard let table else { return }
        let point = current.point(at: range.location)
        table.scrollRowToVisible(point.row)
        settle()
        table.superview?.layoutSubtreeIfNeeded()
        guard let textView = textView(point.row), let rect = rects(in: textView, local: NSRange(location: point.offset, length: range.length)).first else { return }
        let inTable = table.convert(rect, from: textView)
        table.scrollToVisible(inTable.insetBy(dx: 0, dy: -Space.x3))
        settle()
    }

    var visibleCharacterRanges: [NSValue] {
        guard let table else { return [] }
        let corpus = current
        let rows = table.rows(in: table.visibleRect)
        guard rows.length > 0 else { return [] }
        return (rows.location..<NSMaxRange(rows)).map { NSValue(range: corpus.range(ofRow: $0)) }
    }

    func rects(forCharacterRange range: NSRange) -> [NSValue]? {
        let point = current.point(at: range.location)
        guard let textView = textView(point.row) else { return nil }
        return rects(in: textView, local: NSRange(location: point.offset, length: range.length)).map { NSValue(rect: $0) }
    }

    func contentView(at index: Int, effectiveCharacterRange outRange: NSRangePointer) -> NSView {
        let row = current.row(at: index)
        outRange.pointee = current.range(ofRow: row, withNewline: true)
        return textView(row) ?? table ?? NSView()
    }

    func drawCharacters(in range: NSRange, forContentView view: NSView) {
        guard let textView = view as? NSTextView, let layout = textView.layoutManager else { return }
        let local = NSRange(location: current.point(at: range.location).offset, length: range.length)
        let glyphs = layout.glyphRange(forCharacterRange: local, actualCharacterRange: nil)
        layout.drawGlyphs(forGlyphRange: glyphs, at: textView.textContainerOrigin)
    }

    /// Where a range of a row's text is drawn, in its text view.
    private func rects(in textView: NSTextView, local: NSRange) -> [NSRect] {
        guard let layout = textView.layoutManager, let container = textView.textContainer,
              NSMaxRange(local) <= (textView.string as NSString).length else { return [] }
        let glyphs = layout.glyphRange(forCharacterRange: local, actualCharacterRange: nil)
        var rects: [NSRect] = []
        layout.enumerateEnclosingRects(forGlyphRange: glyphs, withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0), in: container) { rect, _ in
            rects.append(rect.offsetBy(dx: textView.textContainerOrigin.x, dy: textView.textContainerOrigin.y))
        }
        return rects
    }
}
