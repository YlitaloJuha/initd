import AppKit

extension NSAttributedString.Key {
    /// An `NSColor` painted across the whole width of the text view behind each line of the range: diff lines,
    /// the line a search landed on. Edge to edge, not just behind the glyphs.
    static let lineBand = NSAttributedString.Key("initd.lineBand")
    /// A `BlockStyle`: one rounded fill around all the lines of the range, as a single block. Code blocks, the
    /// user's prompt, the permission card. Give the paragraphs `Metric.blockPadV` of spacing before and after
    /// (and a head indent if the text should sit inside the fill), since the fill grows into that space.
    static let block = NSAttributedString.Key("initd.block")
    /// An `NSColor`: a one-point rule `Space.s` below the paragraph, across the column. Under H1 and H2.
    static let rule = NSAttributedString.Key("initd.rule")
    /// An `NSColor` painted behind each line of the range across the column, or across its block when it is inside
    /// one: diff lines in a preview inside the conversation, where a band from edge to edge would leave the block.
    static let columnBand = NSAttributedString.Key("initd.columnBand")
}

/// How a `.block` range is drawn.
final class BlockStyle: NSObject {
    let fill: NSColor
    let radius: CGFloat
    /// How far the fill reaches past the column on each side, so the text inside stays on the column edge.
    let outdent: CGFloat

    init(fill: NSColor, radius: CGFloat = Radius.m, outdent: CGFloat = Metric.blockPadH) {
        self.fill = fill
        self.radius = radius
        self.outdent = outdent
    }

    /// Equal styles let adjacent runs merge into one block.
    override func isEqual(_ object: Any?) -> Bool {
        guard let other = object as? BlockStyle else { return false }
        return other.fill == fill && other.radius == radius && other.outdent == outdent
    }

    override var hash: Int { radius.hashValue ^ outdent.hashValue }
}

/// A TextKit 1 layout manager that draws `.lineBand`, `.block` and `.rule` behind the text. Install it on the
/// chat, markdown and diff text views in place of the plain layout manager. These are drawing attributes only:
/// RTF does not save them, so a saved transcript must add them again when it is rendered. The file editor's is a
/// `FoldingLayoutManager`, which also folds code.
class BlockLayoutManager: NSLayoutManager {
    /// Draws the selection in the selection colour even when the text view does not have focus, instead of the grey
    /// AppKit uses then. For the conversation's rows: one selection runs across many text views, and only one of
    /// them can have focus.
    var keepsSelectionColour = false
    /// Bands drawn like `.lineBand` but kept out of the text, for text that must not change: an inline edit's
    /// removed lines over a file's unsaved buffer.
    var overlayBands: [(range: NSRange, color: NSColor)] = [] {
        didSet { textContainers.first?.textView?.needsDisplay = true }
    }

    override func fillBackgroundRectArray(_ rectArray: UnsafePointer<NSRect>, count rectCount: Int, forCharacterRange charRange: NSRange, color: NSColor) {
        let unemphasised: [NSColor] = [.unemphasizedSelectedContentBackgroundColor, .unemphasizedSelectedTextBackgroundColor, .secondarySelectedControlColor]
        guard keepsSelectionColour, unemphasised.contains(color) else {
            super.fillBackgroundRectArray(rectArray, count: rectCount, forCharacterRange: charRange, color: color)
            return
        }
        Theme.textSelection.setFill()
        super.fillBackgroundRectArray(rectArray, count: rectCount, forCharacterRange: charRange, color: Theme.textSelection)
    }

    override func drawBackground(forGlyphRange glyphsToShow: NSRange, at origin: NSPoint) {
        // Ours first, so the selection and `.backgroundColor` that `super` draws stay on top.
        if let storage = textStorage, storage.length > 0, let context = NSGraphicsContext.current {
            // NSTextView clips this drawing to the text container, which would cut bands short at the inset and
            // square off a block's outdented corners. Widen the clip to the view's width for our fills only, and up
            // into the top inset when the clip stops at the container's top. Vertically it otherwise stays the dirty
            // region, so a fill never paints over lines that are not being redrawn. The insets hold no glyphs.
            context.saveGraphicsState()
            if let textView = textContainers.first?.textView {
                let clip = context.cgContext.boundingBoxOfClipPath
                let top = clip.minY <= origin.y ? textView.bounds.minY : clip.minY
                NSBezierPath(rect: NSRect(x: textView.bounds.minX, y: top, width: textView.bounds.width, height: clip.maxY - top)).setClip()
            }
            let characters = characterRange(forGlyphRange: glyphsToShow, actualGlyphRange: nil)
            drawLineBands(in: characters, storage: storage, origin: origin)
            drawBlocks(in: characters, storage: storage, origin: origin)
            drawColumnBands(in: characters, storage: storage, origin: origin) // on top of their block's fill
            drawRules(in: characters, storage: storage, origin: origin)
            context.restoreGraphicsState()
        }
        super.drawBackground(forGlyphRange: glyphsToShow, at: origin)
    }

    private func drawLineBands(in characters: NSRange, storage: NSTextStorage, origin: NSPoint) {
        var bands: [(NSRange, NSColor, overlay: Bool)] = []
        storage.enumerateAttribute(.lineBand, in: characters) { value, range, _ in
            if let color = value as? NSColor { bands.append((range, color, false)) }
        }
        for band in overlayBands {
            let range = NSIntersectionRange(band.range, characters)
            if range.length > 0 { bands.append((range, band.color, true)) }
        }
        for (range, color, overlay) in bands {
            let glyphs = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            enumerateLineFragments(forGlyphRange: glyphs) { rect, used, container, _, _ in
                // From the text view's left edge to its right edge, whatever the container inset. An overlay band
                // covers the line only, not room made below it for other views (`TextZones`).
                let width = container.textView?.bounds.width ?? rect.maxX + origin.x
                let line = overlay ? NSRect(x: rect.minX, y: used.minY, width: rect.width, height: used.height) : rect
                color.setFill()
                NSRect(x: 0, y: line.minY + origin.y, width: width, height: line.height).fill()
            }
        }
    }

    private func drawColumnBands(in characters: NSRange, storage: NSTextStorage, origin: NSPoint) {
        storage.enumerateAttribute(.columnBand, in: characters) { value, range, _ in
            guard let color = value as? NSColor else { return }
            let outdent = (storage.attribute(.block, at: range.location, effectiveRange: nil) as? BlockStyle)?.outdent ?? 0
            let glyphs = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            // The used rect's height: the line itself, not the paragraph spacing its block keeps above and below.
            enumerateLineFragments(forGlyphRange: glyphs) { _, used, container, _, _ in
                color.setFill()
                NSRect(x: origin.x + container.lineFragmentPadding - outdent, y: used.minY + origin.y,
                       width: self.columnWidth(container) + 2 * outdent, height: used.height).fill()
            }
        }
    }

    private func drawBlocks(in characters: NSRange, storage: NSTextStorage, origin: NSPoint) {
        var drawn = Set<Int>()
        let all = NSRange(location: 0, length: storage.length)
        storage.enumerateAttribute(.block, in: characters) { value, range, _ in
            guard value is BlockStyle else { return }
            // Draw the whole block even when only part of it is being redrawn, or its corners would show at the seam.
            var whole = NSRange()
            guard let style = storage.attribute(.block, at: range.location, longestEffectiveRange: &whole, in: all) as? BlockStyle,
                  drawn.insert(whole.location).inserted
            else { return }
            var union = NSRect.null
            let glyphs = glyphRange(forCharacterRange: whole, actualCharacterRange: nil)
            enumerateLineFragments(forGlyphRange: glyphs) { _, used, _, _, _ in union = union.union(used) }
            guard !union.isNull, let container = textContainer(forGlyphAt: glyphs.location, effectiveRange: nil) else { return }
            // The block spans the column, not just the longest line, and grows into the paragraph spacing.
            let column = NSRect(x: container.lineFragmentPadding, y: union.minY, width: columnWidth(container), height: union.height)
            let rect = column.insetBy(dx: -style.outdent, dy: -Metric.blockPadV).offsetBy(dx: origin.x, dy: origin.y)
            style.fill.setFill()
            NSBezierPath(roundedRect: rect, xRadius: style.radius, yRadius: style.radius).fill()
        }
    }

    private func drawRules(in characters: NSRange, storage: NSTextStorage, origin: NSPoint) {
        storage.enumerateAttribute(.rule, in: characters) { value, range, _ in
            guard let color = value as? NSColor else { return }
            let glyphs = glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            var last = NSRect.null
            enumerateLineFragments(forGlyphRange: glyphs) { _, used, _, _, _ in last = used }
            guard !last.isNull, let container = textContainer(forGlyphAt: glyphs.location, effectiveRange: nil) else { return }
            color.setFill()
            NSRect(x: container.lineFragmentPadding + origin.x, y: last.maxY + Space.s + origin.y, width: columnWidth(container), height: Stroke.hairline).fill()
        }
    }

    override func drawGlyphs(forGlyphRange glyphsToShow: NSRange, at origin: NSPoint) {
        super.drawGlyphs(forGlyphRange: glyphsToShow, at: origin)
        drawProblemLines(in: glyphsToShow, at: origin)
    }

    /// A wavy line under the characters a run's error (red) or warning (amber) is about: `.problem`, a temporary
    /// attribute (FileViewController+Problems.swift), so each view of a shared text has its own.
    private func drawProblemLines(in glyphs: NSRange, at origin: NSPoint) {
        guard let storage = textStorage, storage.length > 0 else { return }
        let characters = characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        var index = characters.location
        while index < NSMaxRange(characters) {
            var effective = NSRange()
            let value = temporaryAttribute(.problem, atCharacterIndex: index, longestEffectiveRange: &effective, in: characters)
            if let mark = value as? ProblemMark {
                let marked = glyphRange(forCharacterRange: effective, actualCharacterRange: nil)
                enumerateLineFragments(forGlyphRange: marked) { rect, _, container, fragmentGlyphs, _ in
                    let part = NSIntersectionRange(fragmentGlyphs, marked)
                    guard part.length > 0 else { return }
                    let box = self.boundingRect(forGlyphRange: part, in: container)
                    let baseline = rect.minY + self.location(forGlyphAt: part.location).y
                    Self.wave(from: box.minX + origin.x, to: max(box.maxX, box.minX + Metric.squigglePeriod) + origin.x,
                              y: baseline + Metric.squiggleDrop + origin.y, colour: mark.colour)
                }
            }
            index = max(NSMaxRange(effective), index + 1)
        }
    }

    private static func wave(from start: CGFloat, to end: CGFloat, y: CGFloat, colour: NSColor) {
        let path = NSBezierPath()
        path.lineWidth = Stroke.hairline
        let half = Metric.squigglePeriod / 2
        var x = start
        var down = true
        path.move(to: NSPoint(x: x, y: y))
        while x < end {
            x = min(x + half, end)
            path.line(to: NSPoint(x: x, y: down ? y + Metric.squiggleDepth : y))
            down.toggle()
        }
        colour.setStroke()
        path.stroke()
    }

    /// The width text can use: the container's, or the visible width when the container is unbounded (code that does not wrap).
    private func columnWidth(_ container: NSTextContainer) -> CGFloat {
        let visible = container.textView.map { $0.bounds.width - $0.textContainerInset.width * 2 } ?? container.size.width
        return min(container.size.width, visible) - container.lineFragmentPadding * 2
    }
}
