import AppKit

extension Metric {
    /// The gutter's blame column (View ▸ Git Blame): the widest an author's name runs before it is cut, and the
    /// gaps either side of the date and before the line numbers.
    static let blameAuthorMax: CGFloat = 96
}

/// The blame column's words and width for one blame, measured once: each block's short date and author.
struct BlameColumn: Equatable {
    struct Label: Equatable {
        let date: String
        let author: String
    }

    let labels: [Label]
    let dateWidth: CGFloat
    let authorWidth: CGFloat

    /// From the column's left edge: padding, the date, a gap, the author, a gap before the line numbers.
    var width: CGFloat { Space.m + dateWidth + Space.m + authorWidth + Space.l }

    init(_ blame: FileBlame) {
        let font = Self.font
        labels = blame.blocks.map { block in
            let label = FileBlame.label(block.commit)
            return Label(date: label.date, author: label.author)
        }
        // Each distinct word once: a long file has thousands of blocks but only a few dates and authors.
        func widest(_ words: Set<String>) -> CGFloat {
            words.map { ceil(($0 as NSString).size(withAttributes: [.font: font]).width) }.max() ?? 0
        }
        dateWidth = widest(Set(labels.map(\.date)))
        authorWidth = min(Metric.blameAuthorMax, widest(Set(labels.map(\.author))))
    }

    /// The line numbers' font: the code font's size, a step smaller, with even digits.
    static var font: NSFont { NSFont.monospacedDigitSystemFont(ofSize: max(10, Theme.codeFont().pointSize - 1.5), weight: .regular) }
}

/// The blame column in the gutter, JetBrains' Annotate with Git Blame: each block of lines from one commit has its
/// date and author on its first line (and on the first line in view); the block under the pointer lights up and its
/// popover gives the commit's summary, hash and time; a click opens that commit's diff of the file. Uncommitted
/// lines say so. Right-click in the gutter turns it on or off.
extension LineNumberRuler {
    /// The text the gutter numbers (the ruler's client).
    private var client: NSTextView? { clientView as? NSTextView }

    func drawBlame(_ number: Int, first: Bool, blame column: BlameColumn, of file: FileBlame, fragment: NSRect, origin: NSPoint, y: CGFloat, font: NSFont) {
        guard diff == nil, let textView = client, let index = file.blockIndex(containing: number), index < column.labels.count else { return }
        if index == hoveredBlock {
            let top = convert(NSPoint(x: 0, y: fragment.minY + origin.y), from: textView).y
            let bottom = convert(NSPoint(x: 0, y: fragment.maxY + origin.y), from: textView).y
            Theme.hover.setFill()
            NSRect(x: 0, y: min(top, bottom), width: column.width - Space.s, height: abs(bottom - top)).fill()
        }
        guard number == file.blocks[index].lines.lowerBound || first else { return }
        let label = column.labels[index]
        let committed = file.blocks[index].commit != nil
        let dateColour = committed ? Theme.lineNumber : Theme.modified
        (label.date as NSString).draw(at: NSPoint(x: Space.m, y: y), withAttributes: [.font: font, .foregroundColor: dateColour])
        guard !label.author.isEmpty else { return }
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = .byTruncatingTail
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: index == hoveredBlock ? Theme.text : Theme.muted, .paragraphStyle: style]
        let box = NSRect(x: Space.m + column.dateWidth + Space.m, y: y, width: column.authorWidth, height: font.ascender - font.descender + font.leading)
        (label.author as NSString).draw(with: box, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: attributes)
    }

    // MARK: The pointer

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.filter { $0.owner === self }.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self))
    }

    override func mouseMoved(with event: NSEvent) {
        hoverBlame(at: convert(event.locationInWindow, from: nil))
    }

    override func mouseExited(with event: NSEvent) {
        hoveredBlock = nil
        Tooltips.shared.hovering(false, view: self, content: TipContent(detail: TipDetail("")))
    }

    override func mouseDown(with event: NSEvent) {
        guard let (index, _) = blameBlock(at: convert(event.locationInWindow, from: nil)), let blame else {
            super.mouseDown(with: event)
            return
        }
        Tooltips.shared.hide()
        onBlameClick?(blame.blocks[index])
    }

    override func resetCursorRects() {
        super.resetCursorRects()
        if let blameColumn, blame != nil, diff == nil {
            addCursorRect(NSRect(x: 0, y: 0, width: blameColumn.width, height: bounds.height), cursor: .pointingHand)
        }
    }

    /// The pointer at a point of the gutter: the block there lights up and its popover waits to show.
    func hoverBlame(at point: NSPoint) {
        guard let blame, let (index, rect) = blameBlock(at: point) else {
            if hoveredBlock != nil { hoveredBlock = nil }
            Tooltips.shared.hovering(false, view: self, content: TipContent(detail: TipDetail("")))
            return
        }
        hoveredBlock = index
        Tooltips.shared.hovering(true, view: self, content: TipContent(detail: TipText.blame(blame.blocks[index]), part: "blame\(index)", rect: rect))
    }

    /// The blame block at a point of the gutter's blame column, and the part of the gutter it covers on screen.
    func blameBlock(at point: NSPoint) -> (Int, NSRect)? {
        guard diff == nil, let blame, let blameColumn, point.x >= 0, point.x < blameColumn.width,
              let line = line(at: point), let index = blame.blockIndex(containing: line) else { return nil }
        return (index, rect(of: blame.blocks[index].lines, width: blameColumn.width) ?? .zero)
    }

    /// The point's line (1-based), from the text's layout; nil below the last line.
    private func line(at point: NSPoint) -> Int? {
        guard let textView = client, let manager = textView.layoutManager, let container = textView.textContainer,
              let storage = textView.textStorage, storage.length > 0 else { return nil }
        let inText = convert(point, to: textView)
        let inContainer = NSPoint(x: 0, y: inText.y - textView.textContainerOrigin.y)
        let glyph = manager.glyphIndex(for: inContainer, in: container)
        let fragment = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        guard inContainer.y >= fragment.minY, inContainer.y < fragment.maxY else { return nil }
        let index = currentLines ?? LineIndex(storage.string)
        return index.line(containing: manager.characterIndexForGlyph(at: glyph)) + 1
    }

    /// The lines (1-based) in view.
    private func visibleLines() -> ClosedRange<Int>? {
        guard let textView = client, let manager = textView.layoutManager, let container = textView.textContainer,
              let storage = textView.textStorage, storage.length > 0 else { return nil }
        let origin = textView.textContainerOrigin
        let glyphs = manager.glyphRange(forBoundingRect: textView.visibleRect.offsetBy(dx: -origin.x, dy: -origin.y), in: container)
        let characters = manager.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        let index = currentLines ?? LineIndex(storage.string)
        let first = index.line(containing: characters.location) + 1
        let last = index.line(containing: max(characters.location, NSMaxRange(characters) - 1)) + 1
        return first...max(first, last)
    }

    /// Where lines (1-based) are in the gutter, within what shows.
    func rect(of lines: ClosedRange<Int>, width: CGFloat) -> NSRect? {
        guard let textView = client, let manager = textView.layoutManager, let storage = textView.textStorage, storage.length > 0 else { return nil }
        let index = currentLines ?? LineIndex(storage.string)
        let starts = index.starts
        guard lines.lowerBound - 1 < starts.count else { return nil }
        let first = min(starts[lines.lowerBound - 1], storage.length - 1)
        let last = min(starts[min(lines.upperBound, starts.count) - 1], storage.length - 1)
        let origin = textView.textContainerOrigin
        let top = manager.lineFragmentRect(forGlyphAt: manager.glyphIndexForCharacter(at: first), effectiveRange: nil)
        let bottom = manager.lineFragmentRect(forGlyphAt: manager.glyphIndexForCharacter(at: last), effectiveRange: nil)
        let a = convert(NSPoint(x: 0, y: top.minY + origin.y), from: textView).y
        let b = convert(NSPoint(x: 0, y: bottom.maxY + origin.y), from: textView).y
        let rect = NSRect(x: 0, y: min(a, b), width: width, height: abs(b - a)).intersection(visibleRect)
        return rect.isEmpty ? nil : rect
    }

    // MARK: The gutter's menu

    override func menu(for event: NSEvent) -> NSMenu? {
        guard diff == nil, onToggleBlame != nil else { return super.menu(for: event) }
        let menu = NSMenu()
        let item = NSMenuItem(title: "Git Blame", action: #selector(toggleBlameFromGutter(_:)), keyEquivalent: "")
        item.target = self
        item.state = blameIsOn() ? .on : .off
        menu.addItem(item)
        return menu
    }

    @objc private func toggleBlameFromGutter(_ sender: Any?) {
        onToggleBlame?()
    }

    // MARK: Accessibility

    /// Each block in view is a button: who changed it, when, and a press opens the commit's diff.
    override func accessibilityChildren() -> [Any]? {
        guard let blame, let blameColumn, diff == nil, let shown = visibleLines(),
              let first = blame.blockIndex(containing: shown.lowerBound) else { return super.accessibilityChildren() }
        var children: [Any] = []
        for index in first..<blame.blocks.count {
            let block = blame.blocks[index]
            if block.lines.lowerBound > shown.upperBound { break }
            guard let rect = rect(of: block.lines, width: blameColumn.width) else { continue }
            let element = BlameElement(parent: self, frame: rect) { [weak self] in self?.onBlameClick?(block) }
            let label = blameColumn.labels[index]
            element.setAccessibilityLabel(block.commit.map { "Blame, lines \(block.lines.lowerBound) to \(block.lines.upperBound): \($0.author), \(label.date), \($0.summary)" }
                ?? "Blame, lines \(block.lines.lowerBound) to \(block.lines.upperBound): not committed yet")
            children.append(element)
        }
        return (super.accessibilityChildren() ?? []) + children
    }
}

/// One blame block for VoiceOver and `scripts/press.swift`: a button over its part of the gutter.
private final class BlameElement: NSAccessibilityElement {
    private let press: () -> Void

    init(parent: NSView, frame: NSRect, press: @escaping () -> Void) {
        self.press = press
        super.init()
        setAccessibilityParent(parent)
        setAccessibilityRole(.button)
        setAccessibilityFrameInParentSpace(frame)
    }

    override func accessibilityPerformPress() -> Bool {
        press()
        return true
    }
}
