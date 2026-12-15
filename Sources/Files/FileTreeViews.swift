import AppKit
import Quartz

// The file tree's views: the outline itself, its rows and cells. They draw from tokens only and hold no logic:
// clicks, keys and menus go to `FileTreeController`.

/// The icon in front of a row.
private func icon(for url: URL, isDirectory: Bool, isExpanded: Bool) -> NSImage {
    FileIcon.image(for: url, isDirectory: isDirectory, isExpanded: isExpanded)
}

private enum FileTreeSymbols {
    static let folder = symbol("folder.fill", IconSize.glyph, .regular)
    static let file = symbol("doc", IconSize.glyph, .regular)
    static let chevron = symbol("chevron.right", IconSize.small, .semibold)
    static let run = symbol("play.fill", IconSize.small, .regular)
    static let parameters = symbol("slider.horizontal.3", IconSize.small, .regular)

    static func symbol(_ name: String, _ size: CGFloat, _ weight: NSFont.Weight) -> NSImage {
        let image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: size, weight: weight)) ?? NSImage()
        image.isTemplate = true
        return image
    }
}

/// Draws an image centred in `box`: a template symbol in `tint`, anything else (a coloured file icon) as it is.
private func drawIcon(_ image: NSImage, centredIn box: NSRect, tint: NSColor) {
    let size = image.size
    let rect = NSRect(x: (box.midX - size.width / 2).rounded(), y: (box.midY - size.height / 2).rounded(), width: size.width, height: size.height)
    guard image.isTemplate, let context = NSGraphicsContext.current?.cgContext else {
        image.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        return
    }
    context.saveGState()
    context.beginTransparencyLayer(in: rect, auxiliaryInfo: nil)
    image.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
    tint.set()
    rect.fill(using: .sourceAtop)
    context.endTransparencyLayer()
    context.restoreGState()
}

// MARK: - Outline

final class FileOutlineView: NSOutlineView {
    weak var tree: FileTreeController?

    /// A click acts at once even when the window is behind another app's, as the rest of the sidebar does.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    /// No system disclosure triangle: each cell draws its own chevron, and a click anywhere on a folder row opens it.
    override func frameOfOutlineCell(atRow row: Int) -> NSRect { .zero }

    /// Cells start at their indentation and run to the right edge, so the git letters line up in one column.
    override func frameOfCell(atColumn column: Int, row: Int) -> NSRect {
        let frame = super.frameOfCell(atColumn: column, row: row)
        let indent = CGFloat(max(0, level(forRow: row))) * indentationPerLevel
        return NSRect(x: indent, y: frame.minY, width: max(0, bounds.width - indent), height: frame.height)
    }

    override func keyDown(with event: NSEvent) {
        if tree?.handleKey(event) != true { super.keyDown(with: event) }
    }

    override func becomeFirstResponder() -> Bool {
        let became = super.becomeFirstResponder()
        if became { tree?.focusChanged() }
        return became
    }

    override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned { tree?.focusChanged() }
        return resigned
    }

    var hasFocus: Bool { window?.firstResponder === self }

    // The pointer: hover fills, row actions and indent guides.
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for area in trackingAreas where area.owner === self { removeTrackingArea(area) }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseMoved(with event: NSEvent) {
        super.mouseMoved(with: event)
        let point = convert(event.locationInWindow, from: nil)
        tree?.pointerMoved(to: point)
        rowTip(at: point)
    }

    /// A row's popover. On the git letter: what the letter means ("Modified, not staged", its lines). Elsewhere on
    /// the row: the file's or folder's history (last change, commits, authors), which git fills in once it shows.
    private func rowTip(at point: NSPoint?) {
        let none = TipContent(detail: TipDetail(""))
        guard let point, case let row = self.row(at: point), row >= 0,
              let cell = view(atColumn: 0, row: row, makeIfNecessary: false) as? FileTreeCell else {
            Tooltips.shared.hovering(false, view: self, content: none)
            return
        }
        let url = cell.state.url
        let repo = tree?.repoForPath(url.path)?.url
        let path = repo.map { url.path.hasPrefix($0.path + "/") ? String(url.path.dropFirst($0.path.count + 1)) : url.lastPathComponent }
            ?? url.lastPathComponent
        if let letter = cell.state.status?.letter {
            let rect = convert(cell.letterColumn, from: cell)
            if rect.insetBy(dx: -Space.xs, dy: 0).contains(point) {
                let load = repo.map { TipLoads.fileStatus(repo: $0, path: path, letter: letter) }
                Tooltips.shared.hovering(true, view: self, content: TipContent(detail: TipText.fileStatus(letter), load: load, part: "row:\(url.path)", rect: rect))
                return
            }
        }
        let folder = (path as NSString).deletingLastPathComponent
        let base = TipDetail(url.lastPathComponent, lines: [folder.isEmpty ? "" : "In " + folder])
        Tooltips.shared.hovering(true, view: self, content: TipContent(detail: base, load: TipLoads.history(of: url, base: base),
                                                                       part: "name:\(url.path)", rect: rect(ofRow: row)))
    }

    override func mouseEntered(with event: NSEvent) {
        super.mouseEntered(with: event)
        tree?.pointerMoved(to: convert(event.locationInWindow, from: nil))
    }

    override func mouseExited(with event: NSEvent) {
        super.mouseExited(with: event)
        tree?.pointerMoved(to: nil)
        rowTip(at: nil)
    }

    /// The tree's own menu, without the system's accent-coloured ring round the clicked row.
    override func menu(for event: NSEvent) -> NSMenu? {
        let row = self.row(at: convert(event.locationInWindow, from: nil))
        return row >= 0 ? tree?.menu(forRow: row) : nil
    }

    // Quick Look follows the selection while its panel is open.
    override func acceptsPreviewPanelControl(_ panel: QLPreviewPanel!) -> Bool { true }

    override func beginPreviewPanelControl(_ panel: QLPreviewPanel!) {
        panel.dataSource = tree
        panel.delegate = tree
    }

    override func endPreviewPanelControl(_ panel: QLPreviewPanel!) {
        panel.dataSource = nil
        panel.delegate = nil
    }
}

// MARK: - Rows

/// A row's fill: `hover` under the pointer, `selection` when selected, plus a one-point `focusRing` while the tree has
/// keyboard focus. Indent guides sit on top of the fill, under the cell. Fills never animate; guides and row actions
/// fade in over `Motion.reveal`.
final class FileTreeRowView: NSTableRowView {
    let guides = GuideView()

    var isHovered = false {
        didSet {
            guard isHovered != oldValue else { return }
            needsDisplay = true
            cell?.rowStateChanged(fade: true)
        }
    }

    override var isSelected: Bool {
        didSet { if isSelected != oldValue { cell?.rowStateChanged() } }
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        guides.frame = bounds
        guides.autoresizingMask = [.width, .height]
        addSubview(guides)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    var cell: FileTreeCell? { subviews.lazy.compactMap { $0 as? FileTreeCell }.first }

    /// The fill the row shows now; row actions paint it behind themselves so they sit cleanly over a long name.
    var fill: NSColor? { isSelected ? Theme.selection : isHovered ? Theme.hover : nil }

    override var isEmphasized: Bool {
        get { false }
        set {} // never the system's accent selection
    }

    override var interiorBackgroundStyle: NSView.BackgroundStyle { .normal }

    /// The row's fill: rounded, and in from the pane's edges, as every sidebar row.
    private var fillShape: NSBezierPath {
        NSBezierPath(roundedRect: bounds.insetBy(dx: Metric.rowFillInset, dy: 0), xRadius: Radius.m, yRadius: Radius.m)
    }

    override func drawBackground(in dirtyRect: NSRect) {
        guard isHovered, !isSelected else { return }
        Theme.hover.setFill()
        fillShape.fill()
    }

    override func drawSelection(in dirtyRect: NSRect) {
        Theme.selection.setFill()
        fillShape.fill()
        guard (superview as? FileOutlineView)?.hasFocus == true else { return }
        let inset = Stroke.hairline / 2
        let ring = NSBezierPath(roundedRect: bounds.insetBy(dx: Metric.rowFillInset + inset, dy: inset), xRadius: Radius.m, yRadius: Radius.m)
        ring.lineWidth = Stroke.hairline
        Theme.focusRing.setStroke()
        ring.stroke()
    }
}

/// One-point vertical lines, one per ancestor level, at the centre of that ancestor's chevron.
final class GuideView: NSView {
    struct Guide: Equatable {
        let x: CGFloat
        let active: Bool
    }

    /// VS Code draws the guides outside the active subtree at 40 % of the guide colour.
    private static let inactiveOpacity: CGFloat = 0.4

    var lines: [Guide] = [] {
        didSet { if lines != oldValue { needsDisplay = true } }
    }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        Theme.indentGuide.setFill()
        for line in lines {
            context.setAlpha(line.active ? 1 : Self.inactiveOpacity)
            NSRect(x: line.x - Stroke.hairline / 2, y: 0, width: Stroke.hairline, height: bounds.height).fill()
        }
    }
}

// MARK: - Cells

/// What a cell shows. Built by the controller from the model and the git status.
struct FileTreeCellState {
    var name = ""
    var isFolder = false
    var isNote = false
    var isExpanded = false
    var isSkipped = false
    var url = URL(fileURLWithPath: "/")
    /// Git status letter and its colour.
    var status: (letter: String, color: NSColor)?
    var folderChanged = false
    var canRun = false
    var takesParameters = false
}

/// A tree row's content, drawn rather than built from text fields so thousands of rows stay cheap:
/// chevron column, icon, name (middle truncation, git colour), then one trailing column for the git letter or the
/// folder's change dot, its right edge `sidebarInset` from the edge. Run actions overlay the end of the name while
/// the row is hovered or selected, so nothing shifts.
final class FileTreeCell: NSTableCellView {
    private(set) var state = FileTreeCellState()
    private let chevron = ChevronView()
    private let actions = RowActionsView()
    weak var item: FileItem?

    var onPress: (() -> Void)?
    var onRun: (() -> Void)? {
        get { actions.onRun }
        set { actions.onRun = newValue }
    }
    var onParameters: (() -> Void)? {
        get { actions.onParameters }
        set { actions.onParameters = newValue }
    }
    var customActions: [NSAccessibilityCustomAction] = []

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        addSubview(chevron)
        addSubview(actions)
        setAccessibilityElement(true)
        setAccessibilityRole(.cell)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    func configure(_ new: FileTreeCellState) {
        state = new
        chevron.isHidden = !new.isFolder
        chevron.set(expanded: new.isExpanded, animated: false)
        actions.configure(name: new.name, run: new.canRun, parameters: new.takesParameters)
        rowStateChanged()
        needsLayout = true
        needsDisplay = true
    }

    /// The chevron turns as a folder opens or closes.
    func setExpanded(_ expanded: Bool, animated: Bool) {
        state.isExpanded = expanded
        chevron.set(expanded: expanded, animated: animated)
        needsDisplay = true
    }

    private var rowView: FileTreeRowView? { superview as? FileTreeRowView }

    /// Cells are configured before they join a row, so take the row's hover and selection once they do.
    override func viewDidMoveToSuperview() {
        super.viewDidMoveToSuperview()
        rowStateChanged()
    }

    /// Hover or selection changed: row actions show on the hovered and the selected row only, and the selected
    /// name steps up to `strong`. Under the pointer the actions fade in; on selection (keys) they appear at once.
    func rowStateChanged(fade: Bool = false) {
        let row = rowView
        actions.fill = row?.fill
        let shown: CGFloat = (row?.isHovered == true || row?.isSelected == true) ? 1 : 0
        // Through the animator either way, so hiding also replaces a fade that is still running.
        NSAnimationContext.runAnimationGroup { context in
            context.duration = fade && shown > 0 && window != nil ? Motion.reveal : 0
            context.timingFunction = CAMediaTimingFunction(name: .linear)
            actions.animator().alphaValue = shown
        }
        needsDisplay = true
    }

    // MARK: Layout and drawing

    private var trailing: CGFloat { bounds.width - Metric.sidebarInset }
    /// Where the git letter is drawn, for its popover.
    var letterColumn: NSRect { NSRect(x: trailing - IconSize.box, y: 0, width: IconSize.box, height: bounds.height) }
    private var hasDecoration: Bool { state.status != nil || state.folderChanged }
    /// Where the name may run to: the trailing column, less a gap when the column holds something.
    private var nameEnd: CGFloat { hasDecoration ? trailing - IconSize.box - Space.xs : trailing }
    private var iconBox: NSRect { NSRect(x: Metric.treeLeading + Metric.twistie, y: (bounds.height - IconSize.box) / 2, width: IconSize.box, height: IconSize.box) }

    override func layout() {
        super.layout()
        chevron.frame = NSRect(x: Metric.treeLeading, y: 0, width: Metric.twistie, height: bounds.height)
        let width = actions.fittingWidth
        actions.frame = NSRect(x: nameEnd - width, y: (bounds.height - Metric.headerAction) / 2, width: width, height: Metric.headerAction)
    }

    override func draw(_ dirtyRect: NSRect) {
        let selected = rowView?.isSelected == true
        if state.isNote {
            let attributes = Self.attributes(TextStyle.caption, color: Theme.faint)
            let x = Metric.treeLeading + Metric.twistie
            Self.drawLine(state.name, attributes, in: NSRect(x: x, y: 0, width: trailing - x, height: bounds.height))
            return
        }
        let quiet = state.isSkipped
        drawIcon(icon(for: state.url, isDirectory: state.isFolder, isExpanded: state.isExpanded), centredIn: iconBox, tint: quiet ? Theme.faint : Theme.iconNeutral)

        let nameColor = state.status?.color ?? (quiet ? Theme.faint : selected ? Theme.strong : Theme.text)
        let x = iconBox.maxX + Metric.iconGap
        Self.drawLine(state.name, Self.attributes(TextStyle.body, color: nameColor), in: NSRect(x: x, y: 0, width: max(0, nameEnd - x), height: bounds.height))

        if let status = state.status {
            let attributes = Self.attributes(TextStyle.monoStrong, color: status.color, alignment: .right)
            Self.drawLine(status.letter, attributes, in: NSRect(x: trailing - IconSize.box, y: 0, width: IconSize.box, height: bounds.height))
        } else if state.folderChanged {
            Theme.modified.setFill()
            NSBezierPath(ovalIn: NSRect(x: trailing - IconSize.dot, y: (bounds.height - IconSize.dot) / 2, width: IconSize.dot, height: IconSize.dot)).fill()
        }
    }

    private static func attributes(_ spec: TextSpec, color: NSColor, alignment: NSTextAlignment = .left) -> [NSAttributedString.Key: Any] {
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = .byTruncatingMiddle
        paragraph.alignment = alignment
        return [.font: Theme.font(spec), .foregroundColor: color, .paragraphStyle: paragraph]
    }

    /// One line of text, centred vertically in `rect`.
    private static func drawLine(_ text: String, _ attributes: [NSAttributedString.Key: Any], in rect: NSRect) {
        guard rect.width > 0, let font = attributes[.font] as? NSFont else { return }
        let height = (font.ascender - font.descender).rounded(.up)
        let line = NSRect(x: rect.minX, y: rect.minY + ((rect.height - height) / 2).rounded(), width: rect.width, height: height)
        (text as NSString).draw(with: line, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: attributes, context: nil)
    }

    // MARK: Accessibility: every row has a label and a press action (VoiceOver and scripts/press.swift use them).

    override func accessibilityLabel() -> String? { state.name }

    override func accessibilityHelp() -> String? {
        if state.isNote { return nil }
        return state.isFolder ? (state.isExpanded ? "Closes the folder" : "Opens the folder") : "Opens the file"
    }

    override func accessibilityValue() -> Any? {
        guard let letter = state.status?.letter else { return state.folderChanged ? "Contains changes" : nil }
        switch letter {
        case "U": return "Untracked"
        case "A": return "Added"
        case "D": return "Deleted"
        case "R": return "Renamed"
        default: return "Modified"
        }
    }

    override func accessibilityPerformPress() -> Bool {
        guard let onPress, !state.isNote else { return false }
        onPress()
        return true
    }

    override func accessibilityCustomActions() -> [NSAccessibilityCustomAction]? { customActions.isEmpty ? nil : customActions }
}

/// The chevron in a folder's first column. It turns 90° as the folder opens, over `Motion.disclosure` (instant with
/// Reduce Motion).
final class ChevronView: NSView {
    /// Degrees clockwise from pointing right.
    @objc dynamic var angle: CGFloat = 0 {
        didSet { needsDisplay = true }
    }

    override class func defaultAnimation(forKey key: NSAnimatablePropertyKey) -> Any? {
        key == "angle" ? CABasicAnimation() : super.defaultAnimation(forKey: key)
    }

    func set(expanded: Bool, animated: Bool) {
        let target: CGFloat = expanded ? 90 : 0
        guard angle != target else { return }
        guard animated, !Theme.reduceMotion, window != nil else {
            angle = target
            return
        }
        NSAnimationContext.runAnimationGroup { context in
            context.duration = Motion.disclosure
            context.timingFunction = Theme.timing(Motion.easeOut)
            animator().angle = target
        }
    }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        context.saveGState()
        context.translateBy(x: bounds.midX, y: bounds.midY)
        context.rotate(by: -angle * .pi / 180)
        context.translateBy(x: -bounds.midX, y: -bounds.midY)
        drawIcon(FileTreeSymbols.chevron, centredIn: bounds, tint: Theme.muted)
        context.restoreGState()
    }
}

/// Run and Run with parameters, at the end of a runnable file's row. They stay in the accessibility tree while
/// transparent, so VoiceOver and scripts reach them on any row.
final class RowActionsView: NSView {
    private let run = RowActionButton(symbol: FileTreeSymbols.run)
    private let parameters = RowActionButton(symbol: FileTreeSymbols.parameters)
    var onRun: (() -> Void)?
    var onParameters: (() -> Void)?
    var fill: NSColor? { didSet { needsDisplay = true } }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        run.target = self
        run.action = #selector(runPressed)
        parameters.target = self
        parameters.action = #selector(parametersPressed)
        run.addTip(TipDetail("Run", lines: ["With the last values"]))
        parameters.addTip(TipDetail("Run with parameters…", lines: ["Asks for the values first"]))
        addSubview(run)
        addSubview(parameters)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func configure(name: String, run canRun: Bool, parameters takesParameters: Bool) {
        run.isHidden = !canRun
        parameters.isHidden = !takesParameters
        isHidden = !canRun && !takesParameters
        run.setAccessibilityLabel("Run \(name)")
        parameters.setAccessibilityLabel("Run \(name) with parameters")
        needsLayout = true
    }

    var fittingWidth: CGFloat {
        let buttons = [run, parameters].filter { !$0.isHidden }.count
        return buttons == 0 ? 0 : CGFloat(buttons) * Metric.headerAction + Space.xs
    }

    override func layout() {
        super.layout()
        var x = Space.xs
        for button in [run, parameters] where !button.isHidden {
            button.frame = NSRect(x: x, y: 0, width: Metric.headerAction, height: Metric.headerAction)
            x += Metric.headerAction
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let fill else { return }
        fill.setFill()
        bounds.fill()
    }

    @objc private func runPressed() {
        IntentAnimator.play(.run, on: run) // ▶ nudges forward
        onRun?()
    }
    @objc private func parametersPressed() { onParameters?() }
}

/// A ghost icon button for a row: a 10 pt glyph in `muted`, `text` under the pointer, `selection` while pressed.
final class RowActionButton: NSButton {
    private let symbol: NSImage
    private var hovering = false { didSet { if hovering != oldValue { needsDisplay = true } } }

    init(symbol: NSImage) {
        self.symbol = symbol
        super.init(frame: .zero)
        title = ""
        isBordered = false
        setButtonType(.momentaryPushIn)
        focusRingType = .none
        refusesFirstResponder = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for area in trackingAreas where area.owner === self { removeTrackingArea(area) }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        if isHighlighted {
            Theme.selection.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: Radius.s, yRadius: Radius.s).fill()
        }
        drawIcon(symbol, centredIn: bounds, tint: hovering || isHighlighted ? Theme.text : Theme.muted)
    }
}
