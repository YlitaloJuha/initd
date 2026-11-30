import AppKit

/// The conversation as rows: one per transcript entry, in a view-based table, so only the rows in view are laid
/// out and a long conversation scrolls as lightly as a short one. Text entries (prompt, steps, reply, notes, the
/// changed-files card) are each a small text view showing `TranscriptRenderer`'s text; a turn's pictures are a row
/// of thumbnails. The data source is `ChatViewController+Transcript.swift`.

/// What the rows keep per conversation, so switching back and scrolling never render or measure an entry twice.
///
/// Opening a long conversation must not lay out every row, so rows far from view start with an estimated height
/// (`TranscriptRowEstimate`) and are measured when they come near it (`settleRowHeights`). Rows added or changed
/// while the conversation is open are measured at once: they are where the reader is looking.
final class TranscriptRowCache {
    var rendered: [Int: NSMutableAttributedString] = [:]
    /// Measured row heights for `width`, the text column's width.
    private(set) var heights: [Int: CGFloat] = [:]
    private(set) var width: CGFloat = 0
    var pictures: [Int: [NSImage?]] = [:]
    /// Rows whose height may be estimated until they come near the view.
    private(set) var lazy = IndexSet()

    func forget(_ index: Int) {
        rendered[index] = nil
        heights[index] = nil
        pictures[index] = nil
        lazy.remove(index)
    }

    /// Everything again, for `count` rows: on opening, or when the look changed.
    func forgetAll(rows count: Int) {
        rendered = [:]
        heights = [:]
        pictures = [:]
        lazy = IndexSet(integersIn: 0..<max(0, count))
    }

    func forgetHeight(_ index: Int) { heights[index] = nil }

    /// The measured height, if known for this width. Heights depend on the column's width only, so a pane wider
    /// than the reading width never measures again; a new width forgets them, and every row may be estimated again.
    func knownHeight(_ index: Int, width: CGFloat, rows count: Int) -> CGFloat? {
        if width != self.width {
            heights = [:]
            self.width = width
            lazy = IndexSet(integersIn: 0..<max(0, count))
        }
        return heights[index]
    }

    func isLazy(_ index: Int) -> Bool { lazy.contains(index) }

    func setHeight(_ height: CGFloat, of index: Int) {
        heights[index] = height
        lazy.remove(index)
    }
}

/// A row's height guessed from its entry, without rendering or laying it out: for rows far from view. It need not be
/// exact (the real height replaces it before the row is seen, and what is in view stays put), only near enough that
/// the scroller does not jump much.
enum TranscriptRowEstimate {
    static func height(_ entry: TranscriptEntry, width: CGFloat, gap: CGFloat, expanded: Bool) -> CGFloat {
        let body: CGFloat = switch entry {
        case .prompt(let text, _): wrapped(text, width: width, spec: TextStyle.prompt) + 2 * Metric.blockPadV
        case .reply(let markdown), .command(let markdown): self.markdown(markdown, width: width)
        case .steps(let group): TextStyle.mono.lineHeight * CGFloat(expanded ? group.steps.count + 1 : 1) + (expanded ? Space.xs : 0)
        case .note(_, let text), .error(let text): wrapped(text, width: width - Space.xl, spec: TextStyle.callout)
        case .output(let text): wrapped(text, width: width, spec: TextStyle.code, charWidth: 0.6) + 2 * Metric.blockPadV
        case .turnEnd: TextStyle.caption.lineHeight
        case .review(let record): TextStyle.body.lineHeight * CGFloat(record.files.count + record.commands.count + 3) + 2 * Space.m
        case .images: Metric.turnImage + Space.xs + TextStyle.caption.lineHeight + Space.xs
        case .ask(let ask) where ask.isAnswered && !expanded: TextStyle.callout.lineHeight
        case .ask(let ask): TextStyle.mono.lineHeight * CGFloat(ask.preview.lines.count + 1) + TextStyle.body.lineHeight * 3 + Metric.button + 2 * Metric.blockPadV
        case .query(let query) where query.isAnswered && !expanded: TextStyle.callout.lineHeight
        case .query(let query):
            if case .plan(let markdown) = query.kind { self.markdown(markdown ?? "", width: width) + TextStyle.body.lineHeight * 2 + Metric.button }
            else { query.questions.reduce(TextStyle.body.lineHeight + Metric.button) { $0 + TextStyle.body.lineHeight * CGFloat(2 + 2 * $1.options.count) + Metric.button } }
        case .legacy: 600
        }
        return ceil(gap + body)
    }

    /// Lines of text at a rough average character width (a share of the font's size), each wrapped to the column.
    static func wrapped(_ text: String, width: CGFloat, spec: TextSpec, charWidth: CGFloat = 0.5) -> CGFloat {
        let perLine = max(1, Int(width / (spec.size * charWidth)))
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false).reduce(0) { count, line in
            count + max(1, (line.count + perLine - 1) / perLine)
        }
        return CGFloat(lines) * spec.lineHeight
    }

    /// Markdown by its lines: code in the code font, headings taller, a blank line a paragraph's spacing.
    static func markdown(_ source: String, width: CGFloat) -> CGFloat {
        var height: CGFloat = 0
        var inCode = false
        let perLine = max(1, Int(width / (TextStyle.reading.size * 0.5)))
        for line in source.split(separator: "\n", omittingEmptySubsequences: false) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                inCode.toggle()
                height += Metric.blockPadV
            } else if inCode {
                height += TextStyle.code.lineHeight
            } else if trimmed.isEmpty {
                height += Space.s
            } else if trimmed.hasPrefix("#") {
                height += TextStyle.title2.lineHeight + Space.m
            } else {
                height += CGFloat(max(1, (trimmed.count + perLine - 1) / perLine)) * TextStyle.reading.lineHeight
            }
        }
        return height
    }
}

/// The text column, centred in the pane: how far it sits from each side, and how wide it is. In a narrow tool
/// window (360 pt) the side is just enough for a prompt's fill, which reaches `blockPadH` past the column, plus a gap.
enum TranscriptColumn {
    static func inset(for width: CGFloat) -> CGFloat {
        max(Space.l + Metric.blockPadH, floor((width - Metric.readingWidth) / 2))
    }

    static func textWidth(for width: CGFloat) -> CGFloat {
        max(1, width - 2 * inset(for: width))
    }
}

/// The conversation's scroll view. The find bar goes below the top inset, where it would leave a strip of the
/// conversation showing above it; while the bar is open there is no inset, so it sits at the top.
final class TranscriptScrollView: NSScrollView {
    /// The room above the first row when the find bar is closed.
    var roomAbove: CGFloat = 0

    override var isFindBarVisible: Bool {
        didSet {
            guard isFindBarVisible != oldValue else { return }
            contentInsets.top = isFindBarVisible ? 0 : roomAbove
        }
    }
}

/// The table itself: no header, no row selection, the editor's background, and text views inside may take focus.
/// Text selection, Copy and Find belong to the conversation as a whole (`TranscriptSelector`), so the table takes
/// them when it has focus, as each row's text view does.
final class TranscriptTableView: NSTableView, NSMenuItemValidation {
    static let column = NSUserInterfaceItemIdentifier("entry")
    weak var selector: TranscriptSelector?

    init() {
        super.init(frame: .zero)
        let column = NSTableColumn(identifier: Self.column)
        column.resizingMask = .autoresizingMask
        addTableColumn(column)
        headerView = nil
        columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        intercellSpacing = .zero
        selectionHighlightStyle = .none
        gridStyleMask = []
        backgroundColor = Theme.background
        usesAutomaticRowHeights = false
        style = .plain
        allowsEmptySelection = true
        focusRingType = .none
        setAccessibilityLabel("Conversation")
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    /// A click in a row's text selects text, follows a link or opens a step: never a row selection.
    override func validateProposedFirstResponder(_ responder: NSResponder, for event: NSEvent?) -> Bool { true }

    /// The text views ask for the menu; the table's own menu would hide the transcript's items.
    override func menu(for event: NSEvent) -> NSMenu? { nil }

    /// A press below the last row, or on a picture row's background, starts a selection too.
    override func mouseDown(with event: NSEvent) {
        if let selector { selector.track(event) } else { super.mouseDown(with: event) }
    }

    override var acceptsFirstResponder: Bool { true }

    override func keyDown(with event: NSEvent) {
        if selector?.onKey(event) == true { return }
        super.keyDown(with: event)
    }

    @objc func copy(_ sender: Any?) { selector?.copySelection() }
    override func selectAll(_ sender: Any?) { selector?.selectAll() }
    @objc func performFindPanelAction(_ sender: Any?) { selector?.performFind(sender) }
    override func performTextFinderAction(_ sender: Any?) { selector?.performFind(sender) }

    override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        if let selector, selector.handles(item.action) { return selector.validate(item) }
        return super.validateUserInterfaceItem(item)
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        validateUserInterfaceItem(item)
    }
}

/// A row's text view. A plain press or drag is handed to `TranscriptSelector`, so a selection can run across rows;
/// double-clicks, links and the like stay the text view's own. Copy, Select All and Find act on the conversation.
final class TranscriptRowTextView: NSTextView {
    weak var selector: TranscriptSelector?
    /// The row this view shows now (views are reused as the table scrolls).
    var row = -1
    /// True while the user changes this view's selection itself (a double-click, the keyboard): only those changes
    /// become the conversation's selection, not the ones that come from new text.
    private var userSelecting = false

    override func mouseDown(with event: NSEvent) {
        guard let selector, event.clickCount == 1, !event.modifierFlags.contains(.command), !isOnLink(event) else {
            userSelecting = true
            super.mouseDown(with: event)
            userSelecting = false
            return
        }
        selector.track(event)
    }

    // Detail popovers on runs of text (a turn's cost, a file's letter, its counts): ours, not AppKit's tooltips.
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if !trackingAreas.contains(where: { $0.userInfo?["tips"] != nil }) {
            addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect],
                                           owner: self, userInfo: ["tips": true]))
        }
    }

    override func mouseMoved(with event: NSEvent) {
        super.mouseMoved(with: event)
        TextTips.moved(event, in: self)
    }

    override func mouseExited(with event: NSEvent) {
        super.mouseExited(with: event)
        TextTips.exited(self)
    }

    override func keyDown(with event: NSEvent) {
        if selector?.onKey(event) == true { return }
        userSelecting = true
        super.keyDown(with: event)
        userSelecting = false
    }

    /// True on a link or an attachment: a steps line, a file, a Copy button.
    private func isOnLink(_ event: NSEvent) -> Bool {
        guard let layout = layoutManager, let container = textContainer, let storage = textStorage, storage.length > 0 else { return false }
        let point = convert(event.locationInWindow, from: nil)
        let inContainer = NSPoint(x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y)
        let glyph = layout.glyphIndex(for: inContainer, in: container)
        guard layout.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).contains(inContainer) else { return false }
        let character = layout.characterIndexForGlyph(at: glyph)
        guard character < storage.length else { return false }
        return storage.attribute(.link, at: character, effectiveRange: nil) != nil || storage.attribute(.attachment, at: character, effectiveRange: nil) != nil
    }

    override func setSelectedRanges(_ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        if userSelecting, row >= 0, let range = ranges.first?.rangeValue { selector?.rowSelected(range, in: row) }
    }

    override func copy(_ sender: Any?) {
        if let selector { selector.copySelection() } else { super.copy(sender) }
    }

    override func selectAll(_ sender: Any?) {
        if let selector { selector.selectAll() } else { super.selectAll(sender) }
    }

    override func performFindPanelAction(_ sender: Any?) {
        if let selector { selector.performFind(sender) } else { super.performFindPanelAction(sender) }
    }

    override func performTextFinderAction(_ sender: Any?) {
        if let selector { selector.performFind(sender) } else { super.performTextFinderAction(sender) }
    }

    override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        if let selector, selector.handles(item.action) { return selector.validate(item) }
        return super.validateUserInterfaceItem(item)
    }

    override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if let selector, selector.handles(item.action) { return selector.validate(item) }
        return super.validateMenuItem(item)
    }
}

/// One text entry. The text view spans the row; its inset puts the text in the column, so a prompt's fill can
/// reach past the column (`BlockLayoutManager`).
final class TranscriptTextCell: NSTableCellView {
    static let identifier = NSUserInterfaceItemIdentifier("text")
    let textView: TranscriptRowTextView

    init(delegate: NSTextViewDelegate) {
        let storage = NSTextStorage()
        let layout = BlockLayoutManager() // prompt and code fills, heading rules
        layout.allowsNonContiguousLayout = true
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 100, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        container.lineFragmentPadding = 0 // one text edge: the column's
        layout.addTextContainer(container)
        layout.keepsSelectionColour = true // the selection spans rows; only one of them can have focus
        textView = TranscriptRowTextView(frame: .zero, textContainer: container)
        super.init(frame: .zero)
        identifier = Self.identifier
        textView.isEditable = false
        textView.isSelectable = true
        textView.isRichText = true
        textView.drawsBackground = false
        textView.isVerticallyResizable = false
        textView.isHorizontallyResizable = false
        textView.autoresizingMask = [.width, .height]
        Theme.style(textView)
        textView.linkTextAttributes = [.cursor: NSCursor.pointingHand] // links keep the colours the renderer gave them
        textView.delegate = delegate
        addSubview(textView)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private var top: CGFloat = 0
    /// Views laid over the lines the text keeps for them (`.transcriptButtons`), by the line's key: a waiting
    /// permission's answers, a question's "Other" fields and its buttons.
    private var kept: [String: NSView] = [:]

    /// `text` is the entry as `TranscriptRenderer` made it, ending in a newline. `views` go on the lines kept for
    /// them, by key. A view already shown here stays where it is in the view tree, so a field keeps its focus when
    /// the row is drawn again.
    func show(_ text: NSAttributedString, views: [String: NSView] = [:]) {
        let parts = Self.parts(text)
        top = parts.top
        textView.textStorage?.setAttributedString(parts.shown)
        textView.setAccessibilityLabel(parts.shown.string.trimmingCharacters(in: .whitespacesAndNewlines).prefix(120).description)
        for (key, view) in kept where views[key] !== view { view.removeFromSuperview() }
        for (_, view) in views where view.superview !== self { addSubview(view) }
        kept = views
        needsLayout = true
    }

    override func layout() {
        super.layout()
        textView.frame = bounds
        let inset = NSSize(width: TranscriptColumn.inset(for: bounds.width), height: top)
        if textView.textContainerInset != inset { textView.textContainerInset = inset }
        placeViews()
    }

    /// Puts each view on the line kept for it, across the text column.
    private func placeViews() {
        guard !kept.isEmpty, let storage = textView.textStorage, let layout = textView.layoutManager, let container = textView.textContainer else { return }
        var lines: [String: NSRange] = [:]
        storage.enumerateAttribute(.transcriptButtons, in: NSRange(location: 0, length: storage.length)) { value, range, _ in
            if let key = value as? String, lines[key] == nil { lines[key] = range }
        }
        layout.ensureLayout(for: container)
        let origin = textView.textContainerOrigin
        for (key, view) in kept {
            guard let range = lines[key] else {
                view.isHidden = true
                continue
            }
            let glyph = layout.glyphIndexForCharacter(at: range.location)
            let line = layout.lineFragmentUsedRect(forGlyphAt: glyph, effectiveRange: nil)
            // The line is as tall as its view (its paragraph's line height); its spacing above stays room.
            let style = storage.attribute(.paragraphStyle, at: range.location, effectiveRange: nil) as? NSParagraphStyle
            let height = style.map { $0.maximumLineHeight > 0 ? $0.maximumLineHeight : line.height } ?? line.height
            let inText = NSRect(x: origin.x, y: line.maxY - height + origin.y, width: TranscriptColumn.textWidth(for: bounds.width), height: height)
            view.frame = convert(inText, from: textView)
            view.isHidden = false
        }
    }

    /// TextKit leaves out the spacing above a container's first line and below its last, and a final newline would
    /// add an empty line of its own. So a row shows its text without that newline, and the spacing the renderer
    /// put above the first paragraph and below the last becomes the row's own room above and below.
    static func parts(_ text: NSAttributedString) -> (shown: NSAttributedString, top: CGFloat, bottom: CGFloat) {
        guard text.length > 0 else { return (text, 0, 0) }
        let shown = text.string.hasSuffix("\n") ? text.attributedSubstring(from: NSRange(location: 0, length: text.length - 1)) : text
        let first = text.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
        let last = shown.length > 0 ? shown.attribute(.paragraphStyle, at: shown.length - 1, effectiveRange: nil) as? NSParagraphStyle : nil
        return (shown, first?.paragraphSpacingBefore ?? 0, last?.paragraphSpacing ?? 0)
    }

    /// The height a text needs in a column `width` wide: its room above, its lines, its room below.
    static func height(of text: NSAttributedString, width: CGFloat) -> CGFloat {
        let parts = parts(text)
        guard parts.shown.length > 0 else { return parts.top + parts.bottom }
        Measure.container.size = NSSize(width: width, height: .greatestFiniteMagnitude)
        Measure.storage.setAttributedString(parts.shown)
        Measure.layout.ensureLayout(for: Measure.container)
        let used = Measure.layout.usedRect(for: Measure.container)
        return ceil(parts.top + used.maxY + parts.bottom)
    }

    private enum Measure {
        static let storage = NSTextStorage()
        static let layout: NSLayoutManager = {
            let layout = NSLayoutManager()
            storage.addLayoutManager(layout)
            layout.addTextContainer(container)
            return layout
        }()
        static let container: NSTextContainer = {
            let container = NSTextContainer()
            container.lineFragmentPadding = 0
            return container
        }()
    }
}

/// A turn's pictures: thumbnails in a row, each with its name under it. A click opens the picture in the reader.
final class TranscriptImagesCell: NSTableCellView {
    static let identifier = NSUserInterfaceItemIdentifier("images")
    var onOpen: ((Int) -> Void)?
    private var tiles: [Tile] = []
    private var sizes: [NSSize] = []
    private var gap: CGFloat = 0

    init() {
        super.init(frame: .zero)
        identifier = Self.identifier
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func show(_ images: [TranscriptImage], pictures: [NSImage?], gap: CGFloat) {
        tiles.forEach { $0.removeFromSuperview() }
        self.gap = gap
        tiles = images.enumerated().map { position, image in
            let tile = Tile(caption: image.caption, picture: pictures.indices.contains(position) ? pictures[position] : nil)
            tile.onPress = { [weak self] in self?.onOpen?(position) }
            addSubview(tile)
            return tile
        }
        sizes = pictures.map { $0?.size ?? .zero }
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let frames = Self.frames(sizes, width: bounds.width, gap: gap)
        for (tile, frame) in zip(tiles, frames) { tile.frame = frame }
    }

    /// Thumbnails at most `Metric.turnImage` tall, side by side, scaled down together when they would not fit the
    /// column. Each frame includes its caption below the picture.
    static func frames(_ sizes: [NSSize], width: CGFloat, gap: CGFloat) -> [NSRect] {
        let column = TranscriptColumn.textWidth(for: width)
        let left = TranscriptColumn.inset(for: width)
        let missing = NSSize(width: Metric.turnImage * 1.5, height: Metric.turnImage / 2)
        var scaled = sizes.map { size -> NSSize in
            let size = size.width > 0 && size.height > 0 ? size : missing
            // Small pictures (an icon, a 1 px test image) are drawn at least a little bigger, never blurred huge.
            let height = min(Metric.turnImage, max(size.height, Metric.row * 2))
            return NSSize(width: max(Metric.row * 2, size.width * height / size.height), height: height)
        }
        let total = scaled.map(\.width).reduce(0, +) + Space.m * CGFloat(max(0, scaled.count - 1))
        if total > column {
            let factor = column / total
            scaled = scaled.map { NSSize(width: floor($0.width * factor), height: floor($0.height * factor)) }
        }
        let caption = Theme.font(TextStyle.caption).boundingRectForFont.height
        var x = left
        return scaled.map { size in
            defer { x += size.width + Space.m }
            return NSRect(x: x, y: gap, width: size.width, height: size.height + Space.xs + ceil(caption))
        }
    }

    static func height(_ sizes: [NSSize], width: CGFloat, gap: CGFloat) -> CGFloat {
        (frames(sizes, width: width, gap: gap).map(\.maxY).max() ?? gap) + Space.xs
    }

    override var isFlipped: Bool { true }

    /// One picture and its caption. A button to VoiceOver and to `scripts/press.swift`.
    private final class Tile: NSView {
        var onPress: (() -> Void)?
        private let picture = NSImageView()
        private let frameView = NSView()
        private let caption: NSTextField

        init(caption text: String, picture image: NSImage?) {
            caption = NSTextField(labelWithString: text)
            super.init(frame: .zero)
            frameView.wantsLayer = true
            frameView.layer?.cornerRadius = Radius.l
            frameView.layer?.masksToBounds = true
            frameView.layer?.borderWidth = Stroke.hairline
            frameView.layer?.borderColor = Theme.border.cgColor
            frameView.layer?.backgroundColor = Theme.codeBackground.cgColor
            picture.image = image ?? NSImage(systemSymbolName: "photo", accessibilityDescription: nil)
            picture.imageScaling = image == nil ? .scaleNone : .scaleProportionallyUpOrDown
            picture.contentTintColor = Theme.faint
            caption.font = Theme.font(TextStyle.caption)
            caption.textColor = Theme.muted
            caption.lineBreakMode = .byTruncatingMiddle
            frameView.addSubview(picture)
            addSubview(frameView)
            addSubview(caption)
            setAccessibilityElement(true)
            setAccessibilityRole(.button)
            setAccessibilityLabel("Open \(text)")
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError("not used") }

        override var isFlipped: Bool { true }

        override func layout() {
            super.layout()
            let captionHeight = ceil(Theme.font(TextStyle.caption).boundingRectForFont.height)
            frameView.frame = NSRect(x: 0, y: 0, width: bounds.width, height: bounds.height - captionHeight - Space.xs)
            picture.frame = frameView.bounds
            caption.frame = NSRect(x: 0, y: frameView.frame.maxY + Space.xs, width: bounds.width, height: captionHeight)
        }

        override func resetCursorRects() { addCursorRect(bounds, cursor: .pointingHand) }
        override func mouseDown(with event: NSEvent) {}
        override func mouseUp(with event: NSEvent) {
            if bounds.contains(convert(event.locationInWindow, from: nil)) { onPress?() }
        }

        override func accessibilityPerformPress() -> Bool {
            onPress?()
            return true
        }
    }
}
