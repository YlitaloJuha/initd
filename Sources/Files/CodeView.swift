import AppKit

extension NSAttributedString.Key {
    /// A background colour for the whole line, edge to edge, not just behind its text.
    static let lineBackground = NSAttributedString.Key("initd.lineBackground")
}

/// Paints `.lineBackground` across the full width of the view (diffs). Lays out only what is on screen, so a
/// 20,000-line file opens and scrolls without laying out everything above the visible part first.
final class LineBackgroundLayoutManager: NSLayoutManager {
    override init() {
        super.init()
        allowsNonContiguousLayout = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func drawBackground(forGlyphRange glyphsToShow: NSRange, at origin: NSPoint) {
        super.drawBackground(forGlyphRange: glyphsToShow, at: origin)
        guard let storage = textStorage else { return }
        let characters = characterRange(forGlyphRange: glyphsToShow, actualGlyphRange: nil)
        storage.enumerateAttribute(.lineBackground, in: characters) { value, range, _ in
            guard let color = value as? NSColor else { return }
            let glyphs = self.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
            self.enumerateLineFragments(forGlyphRange: glyphs) { rect, _, _, _, _ in
                color.setFill()
                NSRect(x: 0, y: rect.minY + origin.y, width: 20_000, height: rect.height).fill()
            }
        }
    }
}

/// Line numbers down the left edge of a text view, in VS Code's gutter grey. The line holding the selection is
/// brighter while the text view has focus. Line starts are indexed once per text change, so drawing is a binary
/// search, not a count from the top of the file.
final class LineNumberRuler: NSRulerView {
    private weak var textView: NSTextView?
    private var lines = LineIndex()
    private var linesAreCurrent = false
    private var refreshQueued = false
    private var observers: [NSObjectProtocol] = []
    /// Lines changed since the last commit: a 3 pt bar at the gutter's right edge (added green, modified amber) and
    /// a small red wedge where lines were deleted, as VS Code does.
    var marks: GutterMarks? { didSet { if marks != oldValue { needsDisplay = true } } }
    /// A click on a change mark: the line it is on (1-based). The reader shows that change's peek.
    var onMarkClick: ((Int) -> Void)?
    /// A diff's rows, one per line of the text: the old and new numbers drawn in two columns, and what changed as a
    /// bar at the gutter's edge. Nil draws ordinary line numbers.
    var diff: DiffLayout? {
        didSet {
            guard diff != oldValue else { return }
            updateThickness()
            needsDisplay = true
        }
    }
    /// View ▸ Git Blame: who last changed each block of lines, in a column left of the numbers (BlameGutter.swift).
    var blame: FileBlame? {
        didSet {
            guard blame != oldValue else { return }
            blameColumn = blame.map(BlameColumn.init) ?? nil
            hoveredBlock = nil
            updateThickness()
            window?.invalidateCursorRects(for: self)
            needsDisplay = true
        }
    }
    /// The blame column's labels and width, measured once per blame.
    var blameColumn: BlameColumn?
    /// The blame block under the pointer, drawn lit.
    var hoveredBlock: Int? { didSet { if hoveredBlock != oldValue { needsDisplay = true } } }
    /// A click on a blame block: its commit's diff of the file.
    var onBlameClick: ((FileBlame.Block) -> Void)?
    /// The gutter's menu item: Git Blame on or off.
    var onToggleBlame: (() -> Void)?
    /// Whether the gutter's menu shows Git Blame ticked.
    var blameIsOn: () -> Bool = { false }
    /// How many run problems are marked in the text (`.problem`, FileViewController+Problems.swift). While there are
    /// any, the gutter has a column on its left for their marks.
    var problemCount = 0 {
        didSet {
            guard problemCount != oldValue else { return }
            updateThickness()
            needsDisplay = true
        }
    }
    /// Folded code (CodeFolding.swift): while set, a column of fold chevrons at the gutter's right edge, and no numbers
    /// for the lines a fold hides.
    weak var folding: CodeFolding? {
        didSet {
            guard folding !== oldValue else { return }
            updateThickness()
            needsDisplay = true
        }
    }

    init(textView: NSTextView, scrollView: NSScrollView) {
        self.textView = textView
        super.init(scrollView: scrollView, orientation: .verticalRuler)
        clientView = textView
        // Without this the ruler can paint outside its frame, over the path bar above the text (a stray 1 pt line).
        clipsToBounds = true
        ruleThickness = 32
        // The pointer over a problem's wavy line shows its message, as over its mark here (`mouseMoved`).
        textView.addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect],
                                                owner: self, userInfo: nil))
        let center = NotificationCenter.default
        // Any storage: the reader swaps in each edited file's own storage (`EditBuffer`), so only the one shown counts.
        observers.append(center.addObserver(forName: NSTextStorage.didProcessEditingNotification, object: nil, queue: nil) { [weak self] note in
            guard let self, let storage = note.object as? NSTextStorage, storage === self.textView?.textStorage,
                  storage.editedMask.contains(.editedCharacters) else { return }
            // Typing moves the starts after the edit instead of reading the whole text again.
            if self.linesAreCurrent, storage.editedRange.length < Self.incrementalLimit {
                self.lines.update(edited: storage.editedRange, changeInLength: storage.changeInLength, in: storage.string as NSString)
                self.queueThickness()
            } else {
                self.textStorageChanged()
            }
        })
        observers.append(center.addObserver(forName: NSTextView.didChangeSelectionNotification, object: textView, queue: nil) { [weak self] _ in
            self?.needsDisplay = true
        })
    }

    @available(*, unavailable)
    required init(coder: NSCoder) { fatalError("not used") }

    deinit {
        observers.forEach(NotificationCenter.default.removeObserver)
    }

    override var requiredThickness: CGFloat { ruleThickness }

    /// A click on the change marks at the gutter's right edge shows that change (`onMarkClick`); on the blame column
    /// (BlameGutter.swift), that block's commit.
    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if let line = markedLine(at: point) {
            onMarkClick?(line)
        } else if let (index, _) = blameBlock(at: point), let blame {
            Tooltips.shared.hide()
            onBlameClick?(blame.blocks[index])
        } else if clickFold(at: point) {
            return
        } else {
            super.mouseDown(with: event)
        }
    }

    /// The width at the gutter's right edge that answers clicks on change marks.
    private static let markHitWidth = Space.l

    /// The marked line (1-based) under a point in the mark strip, if any.
    private func markedLine(at point: NSPoint) -> Int? {
        guard diff == nil, let marks, !marks.isEmpty, point.x >= ruleThickness - foldColumn - Self.markHitWidth, point.x < ruleThickness - foldColumn,
              let textView, let manager = textView.layoutManager, let container = textView.textContainer,
              let length = textView.textStorage?.length, length > 0 else { return nil }
        if !linesAreCurrent { refreshLines() }
        let inText = convert(point, to: textView)
        let origin = textView.textContainerOrigin
        let glyph = manager.glyphIndex(for: NSPoint(x: 0, y: inText.y - origin.y), in: container)
        let line = lines.line(containing: manager.characterIndexForGlyph(at: glyph)) + 1
        if marks.lines[line] != nil || marks.deletedAfter.contains(line) || (line == 1 && marks.deletedAfter.contains(0)) { return line }
        // A deletion's wedge sits on the boundary: the line below it answers too.
        if marks.deletedAfter.contains(line - 1) { return line - 1 }
        return nil
    }

    /// The text changed, or another storage was put in: the line starts are worked out again.
    func textStorageChanged() {
        linesAreCurrent = false
        queueRefresh()
    }

    /// Larger edits (a new document, Replace All) index the whole text again.
    private static let incrementalLimit = 100_000

    /// The line starts of the text shown, when they are up to date (for the status bar's line and column).
    var currentLines: LineIndex? { linesAreCurrent ? lines : nil }

    /// After an edit that kept the index: only the gutter's width may change, outside the text system's editing.
    private func queueThickness() {
        needsDisplay = true
        guard !refreshQueued else { return }
        refreshQueued = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.refreshQueued = false
            if self.linesAreCurrent { self.updateThickness() } else { self.refreshLines() }
            self.needsDisplay = true
        }
    }

    /// Only the gutter: no ruler border, nothing outside the bounds.
    override func draw(_ dirtyRect: NSRect) {
        Theme.background.setFill()
        bounds.fill()
        drawHashMarksAndLabels(in: dirtyRect)
    }

    // The pointer over a problem's mark here, or over its wavy line in the text, shows its message.
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for area in trackingAreas where area.owner === self { removeTrackingArea(area) }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self))
    }

    /// The blame column (BlameGutter.swift) and the run problems' marks share the pointer: blame on its column, the
    /// problems' popover elsewhere in the gutter and over their wavy lines.
    override func mouseMoved(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        hoverFolds(at: point)
        if let blameColumn, blame != nil, bounds.contains(point), point.x < blameColumn.width {
            hoverBlame(at: point)
            return
        }
        if hoveredBlock != nil { hoverBlame(at: point) }
        guard problemCount > 0 else { return }
        if bounds.contains(point) { hoverGutter(at: point) } else { hoverText(event) }
    }

    override func mouseExited(with event: NSEvent) {
        hoveredBlock = nil
        hoverFolds(at: nil)
        Tooltips.shared.hovering(false, view: self, content: TipContent(detail: TipDetail("")))
        if let textView { Tooltips.shared.hovering(false, view: textView, content: TipContent(detail: TipDetail(""))) }
    }

    /// Re-indexes after the text changes; deferred so the thickness never changes while the text system is editing.
    private func queueRefresh() {
        guard !refreshQueued else { return }
        refreshQueued = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.refreshQueued = false
            self.refreshLines()
            self.needsDisplay = true
        }
    }

    private func refreshLines() {
        guard let storage = textView?.textStorage else { return }
        let text = storage.string as NSString
        var units = [UInt16](repeating: 0, count: text.length)
        text.getCharacters(&units, range: NSRange(location: 0, length: text.length))
        lines = units.withUnsafeBufferPointer { LineIndex(utf16: $0) }
        linesAreCurrent = true
        updateThickness()
    }

    /// Wide enough for the last line's number.
    private func updateThickness() {
        guard let storage = textView?.textStorage else { return }
        let digits = String(lines.lineCount(length: storage.length)).count
        // From the left: the blame column, the problem marks' column, the numbers, then the fold chevrons.
        let thickness = diff.map { Self.diffColumns($0).total }
            ?? max(32, CGFloat(digits) * 7 + 16) + (blameColumn?.width ?? 0) + (problemCount > 0 ? Self.problemColumn : 0) + foldColumn
        if thickness != ruleThickness, let scrollView {
            // Re-tiling moves the clip view; keep the text where the reader left it. The ruler is the clip view's left
            // inset, so a wider ruler moves the bounds' origin by the change: kept as a scroll from the inset, the text
            // starts beside the gutter instead of under it (the blame column adds a lot at once).
            let clip = scrollView.contentView
            let top = clip.bounds.origin.y
            let scrolled = clip.bounds.origin.x + clip.contentInsets.left
            ruleThickness = thickness
            scrollView.tile()
            clip.scroll(to: NSPoint(x: scrolled - clip.contentInsets.left, y: top))
            scrollView.reflectScrolledClipView(scrollView.contentView)
        }
    }

    override func drawHashMarksAndLabels(in rect: NSRect) {
        guard let textView, let manager = textView.layoutManager, let container = textView.textContainer,
              let length = textView.textStorage?.length, length > 0 else { return }
        if !linesAreCurrent { refreshLines() }

        let origin = textView.textContainerOrigin
        // The layout manager works in container coordinates: the visible rect less the text's inset.
        let visible = textView.visibleRect.offsetBy(dx: -origin.x, dy: -origin.y)
        let glyphs = manager.glyphRange(forBoundingRect: visible, in: container)
        let characters = manager.characterRange(forGlyphRange: glyphs, actualGlyphRange: nil)
        let codeFont = textView.textStorage?.attribute(.font, at: 0, effectiveRange: nil) as? NSFont ?? NSFont.monospacedSystemFont(ofSize: 12.5, weight: .regular)
        // Every line shares the code font's baseline; an empty line has no glyph to ask.
        let baselineOffset = manager.defaultBaselineOffset(for: codeFont)
        let font = NSFont.monospacedDigitSystemFont(ofSize: max(10, codeFont.pointSize - 1.5), weight: .regular)
        let plain: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: Theme.lineNumber]
        let active: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: Theme.lineNumberActive]
        let focused = textView.window?.firstResponder === textView
        let selectedLine = focused ? lines.line(containing: textView.selectedRange().location) : -1
        let starts = lines.starts
        let end = NSMaxRange(characters)

        if let diff {
            drawDiffNumbers(diff, from: lines.line(containing: characters.location), to: end, font: font, baselineOffset: baselineOffset)
            return
        }
        var line = lines.line(containing: characters.location)
        let firstShown = line
        while line < starts.count {
            let start = starts[line]
            guard start < length, start <= end else { break }
            // Lines inside a fold are not shown: on to the first line after it.
            if let hidden = foldHiding(lineStart: start) {
                line = lines.line(containing: NSMaxRange(hidden) - 1) + 1
                continue
            }
            let glyph = manager.glyphIndexForCharacter(at: start)
            // The used rect: the line itself, without room made above or below it for other views (`TextZones`).
            let fragment = manager.lineFragmentUsedRect(forGlyphAt: glyph, effectiveRange: nil)
            let baseline = fragment.minY + baselineOffset + origin.y
            let y = convert(NSPoint(x: 0, y: baseline), from: textView).y - font.ascender
            let label = String(line + 1) as NSString
            let attributes = line == selectedLine ? active : plain
            let width = label.size(withAttributes: attributes).width
            if let blame, let blameColumn {
                drawBlame(line + 1, first: line == firstShown, blame: blameColumn, of: blame, fragment: fragment, origin: origin, y: y, font: font)
            }
            label.draw(at: NSPoint(x: ruleThickness - foldColumn - 8 - width, y: y), withAttributes: attributes)
            if let marks, !marks.isEmpty { drawMark(for: line + 1, marks: marks, fragment: fragment, origin: origin, textView: textView) }
            if problemCount > 0, let problem = problem(onLine: line) {
                drawProblem(problem, in: problemRect(fragment: fragment, origin: origin, textView: textView))
            }
            if foldColumn > 0 {
                let next = line + 1 < starts.count ? starts[line + 1] : length
                drawFoldChevron(line: NSRange(location: start, length: next - start), fragment: fragment, origin: origin, textView: textView)
            }
            line += 1
        }
    }

    /// Where a diff's two columns of numbers end, and the gutter's whole width: old numbers, a gap, new numbers.
    private static func diffColumns(_ diff: DiffLayout) -> (old: CGFloat, new: CGFloat, total: CGFloat) {
        let digit: CGFloat = 7
        let old = CGFloat(max(String(diff.maxOld).count, 2)) * digit + Space.s
        let new = old + Space.m + CGFloat(max(String(diff.maxNew).count, 2)) * digit
        return (old, new, new + Space.s + Stroke.ring * 2)
    }

    /// A diff's gutter: each row's old and new numbers, and a bar for what changed (green inserted, red deleted,
    /// amber a changed block), as JetBrains' unified diff has them.
    private func drawDiffNumbers(_ diff: DiffLayout, from first: Int, to end: Int, font: NSFont, baselineOffset: CGFloat) {
        guard let textView, let manager = textView.layoutManager, let length = textView.textStorage?.length else { return }
        let origin = textView.textContainerOrigin
        let columns = Self.diffColumns(diff)
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: Theme.lineNumber]
        let starts = lines.starts
        var line = first
        while line < starts.count, line < diff.rows.count {
            let start = starts[line]
            guard start < length, start <= end else { break }
            let fragment = manager.lineFragmentRect(forGlyphAt: manager.glyphIndexForCharacter(at: start), effectiveRange: nil)
            let y = convert(NSPoint(x: 0, y: fragment.minY + baselineOffset + origin.y), from: textView).y - font.ascender
            let row = diff.rows[line]
            for (number, right) in [(row.numbers.old, columns.old), (row.numbers.new, columns.new)] {
                guard let number else { continue }
                let label = String(number) as NSString
                label.draw(at: NSPoint(x: right - label.size(withAttributes: attributes).width, y: y), withAttributes: attributes)
            }
            let colour: NSColor? = switch row.change {
            case .inserted: Theme.added
            case .deleted: Theme.removed
            case .changedBefore, .changedAfter: Theme.modified
            case .unchanged: nil
            }
            if let colour {
                // The whole paragraph, wrapped or not.
                let paragraph = manager.glyphRange(forCharacterRange: NSRange(location: start, length: (line + 1 < starts.count ? starts[line + 1] : length) - start), actualCharacterRange: nil)
                let last = manager.lineFragmentRect(forGlyphAt: max(paragraph.location, NSMaxRange(paragraph) - 1), effectiveRange: nil)
                let top = convert(NSPoint(x: 0, y: fragment.minY + origin.y), from: textView).y
                let bottom = convert(NSPoint(x: 0, y: last.maxY + origin.y), from: textView).y
                colour.setFill()
                NSRect(x: ruleThickness - Stroke.ring * 2, y: min(top, bottom), width: Stroke.ring * 2, height: abs(bottom - top)).fill()
            }
            line += 1
        }
    }

    /// The change mark for one line (1-based), beside its number. `fragment` is the line's used rect.
    private func drawMark(for number: Int, marks: GutterMarks, fragment: NSRect, origin: NSPoint, textView: NSTextView) {
        let top = convert(NSPoint(x: 0, y: fragment.minY + origin.y), from: textView).y
        let bottom = convert(NSPoint(x: 0, y: fragment.maxY + origin.y), from: textView).y
        let x = ruleThickness - foldColumn - Stroke.ring * 2 - 1 // the fold chevrons, when there are any, are right of the marks
        if let kind = marks.lines[number] {
            (kind == .added ? Theme.added : Theme.modified).setFill()
            NSRect(x: x, y: min(top, bottom), width: Stroke.ring * 2, height: abs(bottom - top)).fill()
        }
        // Deleted after this line (or before the first): a wedge on the boundary below it.
        if marks.deletedAfter.contains(number) || (number == 1 && marks.deletedAfter.contains(0)) {
            let edge = number == 1 && marks.deletedAfter.contains(0) && !marks.deletedAfter.contains(1) ? min(top, bottom) : max(top, bottom)
            let wedge = NSBezierPath()
            let size = Space.s
            wedge.move(to: NSPoint(x: ruleThickness - foldColumn - size, y: edge))
            wedge.line(to: NSPoint(x: ruleThickness - foldColumn, y: edge - size / 2))
            wedge.line(to: NSPoint(x: ruleThickness - foldColumn, y: edge + size / 2))
            wedge.close()
            Theme.removed.setFill()
            wedge.fill()
        }
    }
}

// MARK: - Run problems in the gutter

extension LineNumberRuler {
    /// The column on the gutter's left that holds the problem marks.
    static let problemColumn: CGFloat = IconSize.stateDot + Space.m

    /// The most serious problem marked on a line (0-based), if any.
    fileprivate func problem(onLine line: Int) -> ProblemMark? {
        guard let manager = textView?.layoutManager, let length = textView?.textStorage?.length, line < lines.starts.count else { return nil }
        let start = lines.starts[line]
        let end = min(line + 1 < lines.starts.count ? lines.starts[line + 1] : length, length)
        guard start < end else { return nil }
        let range = NSRange(location: start, length: end - start)
        var worst: ProblemMark?
        var index = start
        while index < end {
            var effective = NSRange()
            if let mark = manager.temporaryAttribute(.problem, atCharacterIndex: index, longestEffectiveRange: &effective, in: range) as? ProblemMark,
               worst == nil || mark.severity == .error {
                worst = mark
            }
            index = max(NSMaxRange(effective), index + 1)
        }
        return worst
    }

    /// Where a line's mark goes, in the gutter's coordinates: centred on the line's first fragment.
    fileprivate func problemRect(fragment: NSRect, origin: NSPoint, textView: NSTextView) -> NSRect {
        let top = convert(NSPoint(x: 0, y: fragment.minY + origin.y), from: textView).y
        let bottom = convert(NSPoint(x: 0, y: fragment.maxY + origin.y), from: textView).y
        let size = IconSize.stateDot
        return NSRect(x: (blameColumn?.width ?? 0) + (Self.problemColumn - size) / 2, y: (top + bottom) / 2 - size / 2, width: size, height: size)
    }

    /// A red dot for an error, an amber triangle for a warning, as JetBrains marks them.
    fileprivate func drawProblem(_ mark: ProblemMark, in rect: NSRect) {
        mark.colour.setFill()
        if mark.severity == .error {
            NSBezierPath(ovalIn: rect).fill()
        } else {
            let triangle = NSBezierPath()
            triangle.move(to: NSPoint(x: rect.midX, y: isFlipped ? rect.minY : rect.maxY))
            triangle.line(to: NSPoint(x: rect.maxX, y: isFlipped ? rect.maxY : rect.minY))
            triangle.line(to: NSPoint(x: rect.minX, y: isFlipped ? rect.maxY : rect.minY))
            triangle.close()
            triangle.fill()
        }
    }

    /// The line (0-based) under a point of the gutter, and its first fragment.
    private func line(at point: NSPoint) -> (line: Int, fragment: NSRect)? {
        guard let textView, let manager = textView.layoutManager, let container = textView.textContainer, let length = textView.textStorage?.length, length > 0 else { return nil }
        let inText = textView.convert(point, from: self)
        let glyph = manager.glyphIndex(for: NSPoint(x: 0, y: inText.y - textView.textContainerOrigin.y), in: container)
        let line = lines.line(containing: manager.characterIndexForGlyph(at: glyph))
        guard line < lines.starts.count, lines.starts[line] < length else { return nil }
        return (line, manager.lineFragmentRect(forGlyphAt: manager.glyphIndexForCharacter(at: lines.starts[line]), effectiveRange: nil))
    }

    fileprivate func hoverGutter(at point: NSPoint) {
        guard let textView, let (line, fragment) = line(at: point), let mark = problem(onLine: line) else {
            Tooltips.shared.hovering(false, view: self, content: TipContent(detail: TipDetail("")))
            return
        }
        let rect = problemRect(fragment: fragment, origin: textView.textContainerOrigin, textView: textView)
        Tooltips.shared.hovering(true, view: self, content: TipContent(detail: mark.detail, part: "line \(line)", rect: rect))
    }

    fileprivate func hoverText(_ event: NSEvent) {
        guard let textView, let manager = textView.layoutManager, let container = textView.textContainer, let storage = textView.textStorage, storage.length > 0 else { return }
        let point = textView.convert(event.locationInWindow, from: nil)
        let inContainer = NSPoint(x: point.x - textView.textContainerOrigin.x, y: point.y - textView.textContainerOrigin.y)
        let glyph = manager.glyphIndex(for: inContainer, in: container)
        var range = NSRange()
        let character = manager.characterIndexForGlyph(at: glyph)
        guard manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).contains(inContainer), character < storage.length,
              let mark = manager.temporaryAttribute(.problem, atCharacterIndex: character, longestEffectiveRange: &range,
                                                    in: NSRange(location: 0, length: storage.length)) as? ProblemMark
        else {
            Tooltips.shared.hovering(false, view: textView, content: TipContent(detail: TipDetail("")))
            return
        }
        var rect = manager.boundingRect(forGlyphRange: manager.glyphRange(forCharacterRange: range, actualCharacterRange: nil), in: container)
        rect.origin.x += textView.textContainerOrigin.x
        rect.origin.y += textView.textContainerOrigin.y
        Tooltips.shared.hovering(true, view: textView, content: TipContent(detail: mark.detail, part: "problem \(range.location)", rect: rect))
    }

    /// The popover of the problem on a line (1-based), as the pointer resting on its mark would show it.
    func showTip(line: Int) {
        guard let textView, let manager = textView.layoutManager, let length = textView.textStorage?.length, line >= 1, line <= lines.starts.count,
              lines.starts[line - 1] < length, let mark = problem(onLine: line - 1) else { return }
        let fragment = manager.lineFragmentRect(forGlyphAt: manager.glyphIndexForCharacter(at: lines.starts[line - 1]), effectiveRange: nil)
        let rect = problemRect(fragment: fragment, origin: textView.textContainerOrigin, textView: textView)
        Tooltips.shared.hovering(true, view: self, content: TipContent(detail: mark.detail, part: "line \(line - 1)", rect: rect))
    }
}

/// Colours code with the tokeniser in `Sources/Core` (`Tokenizer`), in VS Code's Dark Modern / Light Modern colours.
enum Highlighter {
    /// The synchronous entry point colours text up to this length; longer text only through `highlighted`.
    static let mainThreadLimit = 400_000
    /// The off-main entry point colours text up to this length (the reader shows files up to 1.5 MB).
    static let backgroundLimit = 2_000_000

    /// Colours `text` in place on the calling thread. Kept for existing callers; files should use `highlighted`.
    static func highlight(_ text: NSMutableAttributedString, fileName: String) {
        guard text.length < mainThreadLimit else { return }
        let firstLine = text.mutableString.hasPrefix("#!") ? text.mutableString.substring(with: text.mutableString.lineRange(for: NSRange(location: 0, length: 0))) : nil
        guard let language = SyntaxLanguage.detect(fileName: fileName, firstLine: firstLine) else { return }
        apply(Tokenizer.tokens(in: text.mutableString, language: language), to: text)
    }

    /// Colours a code block in place, given a markdown fence's info string (```` ```swift ````). For chat and
    /// rendered markdown; returns false when the language is unknown.
    @discardableResult
    static func highlight(_ text: NSMutableAttributedString, fence: String) -> Bool {
        guard text.length < mainThreadLimit, let language = SyntaxLanguage.fromFence(fence) else { return false }
        apply(Tokenizer.tokens(in: text.mutableString, language: language), to: text)
        return true
    }

    /// Off the main thread: `text` with `attributes` everywhere and syntax colours on top, ready to put into a text
    /// view with `show(_:in:)`. Nil when the language is unknown, the text too long, or the calling task cancelled.
    static func highlighted(_ text: String, fileName: String, attributes: [NSAttributedString.Key: Any]) async -> NSAttributedString? {
        let input = Unchecked((text, attributes))
        let work = Task.detached(priority: .userInitiated) { () -> Unchecked<NSAttributedString?> in
            let (text, attributes) = input.value
            guard text.utf16.count < backgroundLimit, let language = language(fileName: fileName, text: text) else { return Unchecked(nil) }
            let tokens = Tokenizer.tokens(in: text, language: language)
            if Task.isCancelled { return Unchecked(nil) }
            let out = NSMutableAttributedString(string: text, attributes: attributes)
            apply(tokens, to: out)
            return Unchecked(Task.isCancelled ? nil : out)
        }
        return await withTaskCancellationHandler { await work.value.value } onCancel: { work.cancel() }
    }

    /// Puts a result of `highlighted` into the text view showing the same text, keeping the scroll position and
    /// selection. Does nothing if the text has changed in the meantime.
    @MainActor
    static func show(_ coloured: NSAttributedString, in textView: NSTextView) {
        guard let storage = textView.textStorage, storage.length == coloured.length, storage.string == coloured.string else { return }
        let selection = textView.selectedRanges
        let clip = textView.enclosingScrollView?.contentView
        let origin = clip?.bounds.origin
        storage.setAttributedString(coloured)
        textView.selectedRanges = selection
        if let clip, let origin {
            clip.scroll(to: origin)
            textView.enclosingScrollView?.reflectScrolledClipView(clip)
        }
    }

    /// The language of a file, using a shebang line for scripts without an extension.
    static func language(fileName: String, text: String) -> SyntaxLanguage? {
        let firstLine = text.hasPrefix("#!") ? String(text.prefix(while: { $0 != "\n" })) : nil
        return SyntaxLanguage.detect(fileName: fileName, firstLine: firstLine)
    }

    /// The theme colour for a kind of token.
    static func color(for kind: SyntaxKind) -> NSColor {
        switch kind {
        case .comment: return Theme.syntaxComment
        case .string: return Theme.syntaxString
        case .escape: return Theme.syntaxEscape
        case .regex: return Theme.syntaxRegex
        case .number: return Theme.syntaxNumber
        case .keyword, .emphasis: return Theme.syntaxKeyword
        case .storage, .interpolation, .strong: return Theme.syntaxStorage
        case .constant: return Theme.syntaxConstant
        case .function, .decorator: return Theme.syntaxFunction
        case .type: return Theme.syntaxType
        case .variable: return Theme.syntaxVariable
        case .key: return Theme.syntaxKey
        case .property: return Theme.syntaxProperty
        case .tag, .heading: return Theme.syntaxTag
        case .tagPunctuation: return Theme.syntaxTagPunctuation
        case .selector: return Theme.syntaxSelector
        case .value: return Theme.syntaxValue
        case .attributeValue: return Theme.syntaxAttributeValue
        case .listMarker: return Theme.syntaxListMarker
        }
    }

    /// Adds colours (and bold or italic for markdown) to `text`, whose base attributes are already set.
    static func apply(_ tokens: [SyntaxToken], to text: NSMutableAttributedString) {
        guard !tokens.isEmpty, text.length > 0 else { return }
        let base = text.attribute(.font, at: 0, effectiveRange: nil) as? NSFont
        var styles: [SyntaxKind: [NSAttributedString.Key: Any]] = [:]
        for kind in SyntaxKind.allCases {
            var style: [NSAttributedString.Key: Any] = [.foregroundColor: color(for: kind)]
            if let base, let font = styled(base, kind) { style[.font] = font }
            styles[kind] = style
        }
        let length = text.length
        text.beginEditing()
        for token in tokens where token.end <= length {
            text.addAttributes(styles[token.kind]!, range: token.range)
        }
        text.endEditing()
    }

    static func styled(_ font: NSFont, _ kind: SyntaxKind) -> NSFont? {
        let traits: NSFontDescriptor.SymbolicTraits
        switch kind {
        case .heading, .strong: traits = .bold
        case .emphasis: traits = .italic
        default: return nil
        }
        return NSFont(descriptor: font.fontDescriptor.withSymbolicTraits(traits), size: font.pointSize)
    }
}

/// A thin horizontal scroll bar along the bottom of unwrapped code that stays while the code is wider than the view.
/// macOS's own overlay scrollers fade until you scroll, so a long line gives no sign there is more to the right.
/// The knob shows how much is in view and where; dragging it or clicking the track scrolls.
final class HorizontalScrollBar: NSView {
    private weak var scrollView: NSScrollView?
    private var dragOffset: CGFloat?
    private var hovering = false { didSet { if hovering != oldValue { needsDisplay = true } } }

    init(scrollView: NSScrollView) {
        self.scrollView = scrollView
        super.init(frame: .zero)
        setAccessibilityElement(true)
        setAccessibilityRole(.scrollBar)
        setAccessibilityOrientation(.horizontal)
        setAccessibilityLabel("Scroll sideways")
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    /// How much of the code's width is in view (0…1), and where the view starts (0…1 of what is left to scroll).
    private var proportion: (visible: CGFloat, position: CGFloat)? {
        guard let scrollView, !scrollView.isHidden, let document = scrollView.documentView else { return nil }
        let total = document.frame.width
        let visible = scrollView.contentView.bounds.width
        guard total > visible + 1 else { return nil }
        let room = total - visible
        let x = scrollView.contentView.bounds.origin.x + scrollView.contentView.contentInsets.left
        return (visible / total, min(max(x / room, 0), 1))
    }

    /// Shows the bar only while there is something to scroll to; called when the code, its width or the view changes.
    func refresh() {
        isHidden = proportion == nil
        needsDisplay = true
        setAccessibilityValue(proportion.map { Int(($0.position * 100).rounded()) } ?? 0)
    }

    private var knob: NSRect {
        guard let proportion else { return .zero }
        let inset = Space.xxs
        let track = bounds.insetBy(dx: inset, dy: inset)
        let width = max(track.width * proportion.visible, Metric.scrollKnobMinimum)
        let x = track.minX + (track.width - width) * proportion.position
        return NSRect(x: x, y: track.minY, width: width, height: track.height)
    }

    override func draw(_ dirtyRect: NSRect) {
        guard proportion != nil else { return }
        (hovering || dragOffset != nil ? Theme.muted : Theme.faint).setFill()
        NSBezierPath(roundedRect: knob, xRadius: knob.height / 2, yRadius: knob.height / 2).fill()
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let knob = self.knob
        // On the knob: drag it from where it was taken. On the track: centre the knob there, then drag.
        dragOffset = knob.contains(point) ? point.x - knob.minX : knob.width / 2
        scroll(toKnobAt: point.x - (dragOffset ?? 0))
    }

    override func mouseDragged(with event: NSEvent) {
        guard let dragOffset else { return }
        scroll(toKnobAt: convert(event.locationInWindow, from: nil).x - dragOffset)
    }

    override func mouseUp(with event: NSEvent) {
        dragOffset = nil
        needsDisplay = true
    }

    private func scroll(toKnobAt knobX: CGFloat) {
        guard let scrollView, let document = scrollView.documentView else { return }
        let track = bounds.insetBy(dx: Space.xxs, dy: Space.xxs)
        let room = track.width - knob.width
        guard room > 0 else { return }
        let position = min(max((knobX - track.minX) / room, 0), 1)
        let clip = scrollView.contentView
        let x = position * (document.frame.width - clip.bounds.width) - clip.contentInsets.left
        clip.scroll(to: NSPoint(x: x, y: clip.bounds.origin.y))
        scrollView.reflectScrolledClipView(clip)
    }

    override func accessibilityPerformIncrement() -> Bool { step(0.1) }
    override func accessibilityPerformDecrement() -> Bool { step(-0.1) }

    private func step(_ by: CGFloat) -> Bool {
        guard let proportion else { return false }
        let track = bounds.insetBy(dx: Space.xxs, dy: Space.xxs)
        scroll(toKnobAt: track.minX + (track.width - knob.width) * min(max(proportion.position + by, 0), 1))
        return true
    }
}

/// Lets values the text system does not mark as Sendable cross into and out of background tasks.
struct Unchecked<Value>: @unchecked Sendable {
    let value: Value
    init(_ value: Value) { self.value = value }
}

extension Settings {
    /// Whether code wraps at the window edge (View ▸ Word Wrap). Off by default, as in VS Code.
    static let wrapCode = "wrapCode"
}

extension Notification.Name {
    /// Posted by `CodeLayout.toggleWrap()`.
    static let codeWrapChanged = Notification.Name("initd.codeWrapChanged")
}

/// Soft wrapping for a text view that shows code. Prose always wraps; code follows `Settings.wrapCode`.
enum CodeLayout {
    static var wrapsCode: Bool { UserDefaults.standard.bool(forKey: Settings.wrapCode) }

    /// Flips the setting and tells open views (View ▸ Word Wrap, ⌥Z).
    static func toggleWrap() {
        UserDefaults.standard.set(!wrapsCode, forKey: Settings.wrapCode)
        NotificationCenter.default.post(name: .codeWrapChanged, object: nil)
    }

    /// Wrapping on: lines break at the view's width. Off: lines run on and a horizontal scroller appears.
    @MainActor
    static func setWraps(_ wraps: Bool, textView: NSTextView, in scrollView: NSScrollView) {
        guard let container = textView.textContainer else { return }
        let width = scrollView.contentSize.width
        if wraps {
            scrollView.hasHorizontalScroller = false
            textView.isHorizontallyResizable = false
            // Follows the window's width again, so lines wrap at its edge.
            textView.autoresizingMask = [.width]
            container.widthTracksTextView = true
            container.containerSize = NSSize(width: width, height: .greatestFiniteMagnitude)
            textView.setFrameSize(NSSize(width: width, height: textView.frame.height))
            textView.sizeToFit()
        } else {
            scrollView.hasHorizontalScroller = true
            textView.isHorizontallyResizable = true
            // A scrollable text view stretches with its scroll view by default, which pinned it to the window's
            // width and left long lines cut off with nothing to scroll.
            textView.autoresizingMask = []
            textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
            textView.minSize = NSSize(width: width, height: textView.minSize.height)
            container.widthTracksTextView = false
            container.containerSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
            textView.sizeToFit()
            widen(textView, in: scrollView)
        }
    }

    /// With wrapping off: makes the text view as wide as its longest line (or `line`, after an edit), so it scrolls
    /// sideways to the end of every line. Measured in columns of the code font, since only the lines on screen are
    /// laid out (a big file stays fast) and code is monospaced; a tab counts as four.
    @MainActor
    static func widen(_ textView: NSTextView, in scrollView: NSScrollView, line: NSRange? = nil) {
        guard !textView.textContainer!.widthTracksTextView, let storage = textView.textStorage else { return }
        let text = storage.string as NSString
        var columns = 0
        let range = line.map { text.lineRange(for: $0) } ?? NSRange(location: 0, length: text.length)
        text.enumerateSubstrings(in: range, options: [.byLines, .substringNotRequired]) { _, lineRange, _, _ in
            var count = lineRange.length
            // A tab is up to four columns; only lines that could be the longest are looked into.
            if count * 4 > columns {
                for i in lineRange.location..<NSMaxRange(lineRange) where text.character(at: i) == 9 { count += 3 }
            }
            columns = max(columns, count)
        }
        let font = (storage.length > 0 ? storage.attribute(.font, at: 0, effectiveRange: nil) as? NSFont : nil)
            ?? textView.font ?? NSFont.monospacedSystemFont(ofSize: TextStyle.code.size, weight: .regular)
        let advance = (" " as NSString).size(withAttributes: [.font: font]).width
        let padding = (textView.textContainer?.lineFragmentPadding ?? 0) * 2 + textView.textContainerInset.width * 2
        let wanted = ceil(CGFloat(columns) * advance + padding + advance * 2)
        let least = scrollView.contentSize.width
        let width = max(least, line == nil ? wanted : max(wanted, textView.frame.width))
        if abs(width - textView.frame.width) > 0.5 { textView.setFrameSize(NSSize(width: width, height: textView.frame.height)) }
    }
}
