import AppKit

/// The folders pinned at the top of the file tree while you scroll inside them (VS Code's sticky scroll). Which rows
/// show is `StickyFolders.layout`'s call; this only draws them over the tree and hands clicks back. Each row is the
/// tree's own cell at its own indentation, on the sidebar's fill, so a pinned row looks like the row it stands for.
final class StickyFoldersView: NSView {
    /// A pinned row was clicked or pressed: its slot, outermost first.
    var onPress: ((Int) -> Void)?
    private(set) var rows: [StickyFolderRow] = []
    private let rule = StickyRuleView()

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        clipsToBounds = true
        isHidden = true
        addSubview(rule)
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel("Pinned folders")
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    /// Shows `count` pinned rows, the last pushed up by `push` rows. `configure` fills each row's cell.
    func update(count: Int, push: CGFloat, configure: (Int, StickyFolderRow) -> Void) {
        while rows.count < count {
            let row = StickyFolderRow()
            let slot = rows.count
            row.onPress = { [weak self] in self?.onPress?(slot) }
            rows.append(row)
            // Outer rows lie over inner ones, so a pushed-up row slides out under the row above it.
            addSubview(row, positioned: .below, relativeTo: rows.count > 1 ? rows[rows.count - 2] : rule)
        }
        for (slot, row) in rows.enumerated() {
            row.isHidden = slot >= count
            if slot < count { configure(slot, row) }
        }
        isHidden = count == 0
        let height = Metric.rowDense
        for slot in 0..<count {
            let y = CGFloat(slot) * height - (slot == count - 1 ? push * height : 0)
            rows[slot].frame = NSRect(x: 0, y: y, width: bounds.width, height: height)
        }
        rule.frame = NSRect(x: 0, y: (CGFloat(count) - push) * height - Stroke.hairline, width: bounds.width, height: Stroke.hairline)
    }

    override func accessibilityChildren() -> [Any]? { rows.filter { !$0.isHidden } }
}

/// The line under the pinned rows, so they read as lifted off the tree without a shadow.
private final class StickyRuleView: NSView {
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    override func draw(_ dirtyRect: NSRect) {
        Theme.border.setFill()
        bounds.fill()
    }
}

/// One pinned folder: the tree's cell for it, indented to its level. A click scrolls the tree to the folder.
final class StickyFolderRow: NSView {
    let cell = FileTreeCell()
    var onPress: (() -> Void)?
    var level = 0 { didSet { if level != oldValue { needsLayout = true } } }
    private var hovering = false { didSet { if hovering != oldValue { needsDisplay = true } } }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        cell.setAccessibilityElement(false)
        addSubview(cell)
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    override func layout() {
        super.layout()
        let indent = CGFloat(level) * Metric.indent
        cell.frame = NSRect(x: indent, y: 0, width: max(0, bounds.width - indent), height: bounds.height)
    }

    override func draw(_ dirtyRect: NSRect) {
        (hovering ? Theme.hover : Theme.side).setFill()
        bounds.fill()
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        // The whole row is one target; the cell inside never takes the click.
        let local = convert(point, from: superview)
        return bounds.contains(local) ? self : nil
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func mouseUp(with event: NSEvent) {
        if bounds.contains(convert(event.locationInWindow, from: nil)) { onPress?() }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for area in trackingAreas where area.owner === self { removeTrackingArea(area) }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    override func viewDidHide() {
        super.viewDidHide()
        hovering = false
    }

    // Accessibility: "Pinned folder src", and a press that scrolls to it.
    override func accessibilityLabel() -> String? { "Pinned folder " + cell.state.name }
    override func accessibilityHelp() -> String? { "Scrolls to the folder" }
    override func accessibilityValue() -> Any? { cell.state.folderChanged ? "Contains changes" : nil }

    override func accessibilityPerformPress() -> Bool {
        guard let onPress else { return false }
        onPress()
        return true
    }

    override func accessibilityCustomActions() -> [NSAccessibilityCustomAction]? { cell.accessibilityCustomActions() }
}
