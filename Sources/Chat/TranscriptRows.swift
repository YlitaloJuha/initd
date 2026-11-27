import AppKit

/// The conversation as rows: one per transcript entry, in a view-based table, so only the rows in view are laid
/// out and a long conversation scrolls as lightly as a short one. Text entries (prompt, steps, reply, notes, the
/// changed-files card) are each a small text view showing `TranscriptRenderer`'s text; a turn's pictures are a row
/// of thumbnails. The data source is `ChatViewController+Transcript.swift`.

/// What the rows keep per conversation, so switching back and scrolling never render or measure an entry twice.
final class TranscriptRowCache {
    var rendered: [Int: NSMutableAttributedString] = [:]
    /// Row heights for `width`, the text column's width.
    private(set) var heights: [Int: CGFloat] = [:]
    private(set) var width: CGFloat = 0
    var pictures: [Int: [NSImage?]] = [:]

    func forget(_ index: Int) {
        rendered[index] = nil
        heights[index] = nil
        pictures[index] = nil
    }

    func forgetAll() {
        rendered = [:]
        heights = [:]
        pictures = [:]
    }

    func forgetHeight(_ index: Int) { heights[index] = nil }

    /// Heights depend on the column's width only, so a pane wider than the reading width never measures again.
    func height(_ index: Int, width: CGFloat, measure: () -> CGFloat) -> CGFloat {
        if width != self.width {
            heights = [:]
            self.width = width
        }
        if let known = heights[index] { return known }
        let height = measure()
        heights[index] = height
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

/// The table itself: no header, no selection, the editor's background, and text views inside may take focus.
final class TranscriptTableView: NSTableView {
    static let column = NSUserInterfaceItemIdentifier("entry")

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

    /// The text views ask for the menu; the table's own menu would hide "Remember…".
    override func menu(for event: NSEvent) -> NSMenu? { nil }
}

/// One text entry. The text view spans the row; its inset puts the text in the column, so a prompt's fill can
/// reach past the column (`BlockLayoutManager`).
final class TranscriptTextCell: NSTableCellView {
    static let identifier = NSUserInterfaceItemIdentifier("text")
    let textView: NSTextView

    init(delegate: NSTextViewDelegate) {
        let storage = NSTextStorage()
        let layout = BlockLayoutManager() // prompt and code fills, heading rules
        layout.allowsNonContiguousLayout = true
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 100, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        container.lineFragmentPadding = 0 // one text edge: the column's
        layout.addTextContainer(container)
        textView = NSTextView(frame: .zero, textContainer: container)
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

    /// `text` is the entry as `TranscriptRenderer` made it, ending in a newline.
    func show(_ text: NSAttributedString) {
        let parts = Self.parts(text)
        top = parts.top
        textView.textStorage?.setAttributedString(parts.shown)
        textView.setAccessibilityLabel(parts.shown.string.trimmingCharacters(in: .whitespacesAndNewlines).prefix(120).description)
        needsLayout = true
    }

    override func layout() {
        super.layout()
        textView.frame = bounds
        let inset = NSSize(width: TranscriptColumn.inset(for: bounds.width), height: top)
        if textView.textContainerInset != inset { textView.textContainerInset = inset }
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
