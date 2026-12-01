import AppKit

/// Room between lines of a text view for views that are not text: Edit with Claude's prompt bar and the lines it
/// proposes, and the change peek. The text itself is never touched (it may be a file's unsaved buffer): the layout
/// manager's delegate adds space after a line, or above the first one, and the views sit in that space and move with
/// the text, as an editor's view zones do.
final class TextZones: NSObject, NSLayoutManagerDelegate {
    struct Zone {
        let id: String
        /// The line (0-based) the zone follows; -1 puts it above the first line.
        var afterLine: Int
        let view: NSView
        var height: CGFloat
        /// Across what is visible, staying put while code scrolls sideways (a bar); otherwise across the whole text,
        /// moving with it (lines of code).
        var pinned: Bool
    }

    private weak var textView: NSTextView?
    private(set) var zones: [Zone] = []
    /// The paragraph each zone follows, by id, as it was when the zone was put in.
    private var anchors: [String: NSRange] = [:]
    private var observers: [NSObjectProtocol] = []
    private var placing = false

    func attach(to textView: NSTextView) {
        self.textView = textView
        textView.layoutManager?.delegate = self
        let center = NotificationCenter.default
        if let clip = textView.enclosingScrollView?.contentView {
            observers.append(center.addObserver(forName: NSView.boundsDidChangeNotification, object: clip, queue: .main) { [weak self] _ in
                self?.placePinned()
            })
        }
        observers.append(center.addObserver(forName: NSView.frameDidChangeNotification, object: textView, queue: .main) { [weak self] _ in
            self?.resize()
        })
    }

    /// The text view changed width (the window, Word Wrap): views that size themselves may need another height.
    private func resize() {
        var changed: [NSRange] = []
        for index in zones.indices {
            guard let sizing = zones[index].view as? ZoneSizing else { continue }
            let height = sizing.zoneHeight(forWidth: width(of: zones[index]))
            if abs(height - zones[index].height) >= 1, let anchor = anchors[zones[index].id] {
                zones[index].height = height
                changed.append(anchor)
            }
        }
        if changed.isEmpty { place() } else { relayout(changed) }
    }

    /// How wide a zone's view is: what is visible of the text for a bar, the whole text for lines of code.
    private func width(of zone: Zone) -> CGFloat {
        guard let textView else { return 0 }
        let visible = textView.visibleRect
        return zone.pinned ? visible.maxX - max(visible.minX, 0) : textView.bounds.width
    }

    deinit { observers.forEach(NotificationCenter.default.removeObserver) }

    var isEmpty: Bool { zones.isEmpty }

    func zone(_ id: String) -> Zone? { zones.first { $0.id == id } }

    /// Puts a zone in, or moves and resizes the one with the same id. Zones after the same line stack in the order
    /// they were first put in. A view that sizes itself (`ZoneSizing`) gets the height it asks for at the zone's width.
    func set(_ zone: Zone) {
        guard let textView else { return }
        var zone = zone
        if let sizing = zone.view as? ZoneSizing { zone.height = sizing.zoneHeight(forWidth: width(of: zone)) }
        let old = anchors[zone.id]
        if let index = zones.firstIndex(where: { $0.id == zone.id }) {
            if zones[index].view !== zone.view { zones[index].view.removeFromSuperview() }
            zones[index] = zone
        } else {
            zones.append(zone)
        }
        if zone.view.superview !== textView { textView.addSubview(zone.view) }
        let anchor = paragraph(after: zone.afterLine)
        anchors[zone.id] = anchor
        relayout([old, anchor].compactMap { $0 })
    }

    func remove(_ id: String) {
        guard let index = zones.firstIndex(where: { $0.id == id }) else { return }
        zones[index].view.removeFromSuperview()
        zones.remove(at: index)
        let anchor = anchors.removeValue(forKey: id)
        relayout(anchor.map { [$0] } ?? [])
    }

    /// Every zone goes (another document is shown, or the edit ended).
    func removeAll() {
        guard !zones.isEmpty else { return }
        zones.forEach { $0.view.removeFromSuperview() }
        zones = []
        let old = Array(anchors.values)
        anchors = [:]
        relayout(old)
    }

    /// The top of a zone in the text view, once laid out: where to scroll to show it.
    func frame(of id: String) -> NSRect? { zone(id)?.view.frame }

    // MARK: Layout

    /// The paragraph a zone after `line` follows; -1 (above the first line) has none. The empty line after a final
    /// line break has no text to hang space on, so the line before it stands in.
    private func paragraph(after line: Int) -> NSRange {
        guard let text = textView?.textStorage?.string as NSString?, line >= 0, text.length > 0 else { return NSRange(location: NSNotFound, length: 0) }
        var start = FileViewController.start(ofLine: line + 1, in: text)
        if start >= text.length, line > 0 { start = FileViewController.start(ofLine: line, in: text) }
        return text.paragraphRange(for: NSRange(location: min(start, text.length - 1), length: 0))
    }

    private func relayout(_ ranges: [NSRange]) {
        guard let textView, let manager = textView.layoutManager, let length = textView.textStorage?.length, length > 0 else { return }
        var laidOut: [NSRange] = []
        for range in ranges {
            // Above the first line: the first paragraph lays out again.
            let range = range.location == NSNotFound ? (textView.string as NSString).paragraphRange(for: NSRange(location: 0, length: 0)) : range
            let clamped = NSIntersectionRange(range, NSRange(location: 0, length: length))
            let target = clamped.length > 0 ? clamped : range
            manager.invalidateLayout(forCharacterRange: target, actualCharacterRange: nil)
            laidOut.append(target)
        }
        // Only the zones' own lines, so the views can be placed; the rest of a long file stays lazy (the layout is
        // not contiguous), and `didCompleteLayout` places the views again as more of it is laid out.
        for range in laidOut where NSMaxRange(range) <= length { manager.ensureLayout(forCharacterRange: range) }
        textView.sizeToFit()
        textView.needsDisplay = true
        textView.enclosingScrollView?.verticalRulerView?.needsDisplay = true
        place()
    }

    func layoutManager(_ layoutManager: NSLayoutManager, paragraphSpacingAfterGlyphAt glyphIndex: Int, withProposedLineFragmentRect rect: NSRect) -> CGFloat {
        guard !zones.isEmpty else { return 0 }
        let character = layoutManager.characterIndexForGlyph(at: glyphIndex)
        return zones.reduce(0) { sum, zone in
            guard let anchor = anchors[zone.id], anchor.location != NSNotFound,
                  character >= anchor.location, character < max(NSMaxRange(anchor), anchor.location + 1) else { return sum }
            return sum + zone.height
        }
    }

    func layoutManager(_ layoutManager: NSLayoutManager, paragraphSpacingBeforeGlyphAt glyphIndex: Int, withProposedLineFragmentRect rect: NSRect) -> CGFloat {
        guard !zones.isEmpty, layoutManager.characterIndexForGlyph(at: glyphIndex) == 0 else { return 0 }
        return zones.filter { $0.afterLine < 0 }.reduce(0) { $0 + $1.height }
    }

    func layoutManager(_ layoutManager: NSLayoutManager, didCompleteLayoutFor textContainer: NSTextContainer?, atEnd layoutFinishedFlag: Bool) {
        guard !zones.isEmpty, !placing else { return }
        // Outside the layout pass: placing asks for line rects, which must not start another pass inside this one.
        DispatchQueue.main.async { [weak self] in self?.place() }
    }

    /// Puts every view in its room: below the last line of the paragraph it follows, or above the first line.
    func place() {
        guard let textView, let manager = textView.layoutManager, !zones.isEmpty, let storage = textView.textStorage, storage.length > 0 else { return }
        placing = true
        defer { placing = false }
        let origin = textView.textContainerOrigin
        var stacked: [String: CGFloat] = [:]
        for zone in zones {
            guard let anchor = anchors[zone.id] else { continue }
            let key = anchor.location == NSNotFound ? "top" : "\(anchor.location)"
            let total = zones.filter { anchors[$0.id] == anchor }.reduce(0) { $0 + $1.height }
            let offset = stacked[key, default: 0]
            stacked[key] = offset + zone.height
            let top: CGFloat
            if anchor.location == NSNotFound {
                let first = manager.lineFragmentRect(forGlyphAt: 0, effectiveRange: nil)
                top = first.minY + offset
            } else {
                let glyphs = manager.glyphRange(forCharacterRange: NSIntersectionRange(anchor, NSRange(location: 0, length: storage.length)), actualCharacterRange: nil)
                guard glyphs.length > 0 else { continue }
                let last = manager.lineFragmentRect(forGlyphAt: NSMaxRange(glyphs) - 1, effectiveRange: nil)
                top = last.maxY - total + offset
            }
            // At rest the visible rect starts left of the text, under the line numbers (the clip view's inset).
            let x = zone.pinned ? max(textView.visibleRect.minX, 0) : 0
            let frame = NSRect(x: x, y: top + origin.y, width: width(of: zone), height: zone.height).integral
            if zone.view.frame != frame { zone.view.frame = frame }
        }
    }

    private func placePinned() {
        guard zones.contains(where: \.pinned) else { return }
        place()
    }
}

extension NSTextView {
    /// Runs `body` and puts the text back where it was sideways: focusing a field inside the text, or showing a
    /// zone, must not scroll the code under the line numbers.
    func keepingSidewaysPlace(_ body: () -> Void) {
        guard let scrollView = enclosingScrollView else { return body() }
        let clip = scrollView.contentView
        let x = clip.bounds.origin.x
        body()
        guard clip.bounds.origin.x != x else { return }
        clip.scroll(to: NSPoint(x: x, y: clip.bounds.origin.y))
        scrollView.reflectScrolledClipView(clip)
    }
}

/// A zone's view that knows how tall it is at a width (its lines wrap, as the code around it does).
protocol ZoneSizing: AnyObject {
    func zoneHeight(forWidth width: CGFloat) -> CGFloat
}

/// Lines shown in a zone, as code: the file's font and colours, on a band (green for proposed lines, red for the
/// last commit's), with the same inset as the text above and below them so they line up, wrapping when it wraps.
final class ZoneCodeView: NSView, ZoneSizing {
    private let textView: NSTextView
    private let inset: CGFloat
    private let wraps: Bool
    let lineCount: Int

    /// `inset`: the text's left inset in the view it sits in; `wraps`: whether that text wraps at its width.
    init(lines: [String], fileName: String, band: NSColor, inset: CGFloat, wraps: Bool) {
        lineCount = lines.count
        self.inset = inset
        self.wraps = wraps
        let storage = NSTextStorage()
        let manager = BlockLayoutManager()
        storage.addLayoutManager(manager)
        let container = NSTextContainer(size: NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude))
        container.lineFragmentPadding = 0
        container.widthTracksTextView = false
        manager.addTextContainer(container)
        textView = NSTextView(frame: .zero, textContainer: container)
        super.init(frame: .zero)
        let text = NSMutableAttributedString(string: lines.map { $0.hasSuffix("\r") ? String($0.dropLast()) : $0 }.joined(separator: "\n"),
                                             attributes: ReaderDocument.codeAttributes)
        Highlighter.highlight(text, fileName: fileName)
        text.addAttribute(.lineBand, value: band, range: NSRange(location: 0, length: text.length))
        storage.setAttributedString(text)
        textView.isEditable = false
        textView.isSelectable = true
        textView.drawsBackground = false
        textView.textContainerInset = NSSize(width: inset, height: 0)
        textView.isHorizontallyResizable = true
        textView.isVerticallyResizable = false
        Theme.style(textView)
        textView.autoresizingMask = [.width, .height]
        addSubview(textView)
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    /// The height of the lines when the view is `width` wide.
    func zoneHeight(forWidth width: CGFloat) -> CGFloat {
        guard let manager = textView.layoutManager, let container = textView.textContainer else { return 0 }
        let wrapAt = wraps ? max(width - inset * 2, Space.xl) : CGFloat.greatestFiniteMagnitude
        if container.size.width != wrapAt { container.size = NSSize(width: wrapAt, height: .greatestFiniteMagnitude) }
        manager.ensureLayout(for: container)
        return ceil(manager.usedRect(for: container).height)
    }

    override func layout() {
        super.layout()
        _ = zoneHeight(forWidth: bounds.width)
        textView.frame = bounds
    }
}
