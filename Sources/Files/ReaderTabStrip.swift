import AppKit

/// One tab as the strip draws it.
struct TabStripItem: Equatable {
    let id: String
    let title: String
    /// A quiet word after the title: "diff".
    var suffix: String?
    let tooltip: String
    let symbol: String
    let isPreview: Bool
    /// The file changed on disk (or Claude changed it) since you last looked: a dot in the close slot.
    var changed = false
    /// The file is gone: the title turns `removed`.
    var deleted = false
    /// Edited and not saved: a dot in the text colour in the close slot (it wins over `changed`).
    var unsaved = false
    /// A session tab's state, drawn in place of the icon (`SessionStateMark`); quiet keeps the icon.
    var mark: Glim.State = .quiet
    /// What VoiceOver calls the tab and its close button, when not "Tab <title>" and "Close tab <title>".
    var accessibilityName: String?
    var closeName: String?
    /// A title that is a sentence (a session's first message) loses its end, not its middle as a file name does.
    var truncatesTail = false
    /// The tab's width when the strip decides it (session tabs shrinking to fit, `SessionTabs.fit`); else its own.
    var width: CGFloat?
    /// A file's tab: the file, whose history (last change, commits, authors) its popover adds once it shows.
    var historyURL: URL?
}

/// What the chip at the end of the strip says while the conversation is out of view.
enum ConversationChip: Equatable {
    case idle, working, waiting
}

/// The reader's tab strip, VS Code style: 32 pt on the pane colour, tabs that connect to the document below
/// (the active tab has the document's fill and no line under it), italic preview tabs, close buttons on hover,
/// and at the end the actions for the open file. Overflowing tabs scroll sideways. The session tabs above the
/// conversation are the same strip with their own actions at the end (`SessionTabStrip`).
final class TabStripView: NSView {
    var onSelect: ((Int) -> Void)?
    var onClose: ((Int) -> Void)?
    var onKeep: ((Int) -> Void)?
    var onMenu: ((Int) -> NSMenu?)?
    /// A tab was dragged (or moved from the accessibility menu): move it from the first index to the second.
    var onMove: ((Int, Int) -> Void)?
    var onAsk: (() -> Void)?
    var onPin: (() -> Void)?
    var onShowConversation: (() -> Void)?

    private let scroll = NSScrollView()
    private let row = NSStackView()
    private let actions = NSStackView()
    private let chipButton = ConversationChipButton()
    private var tabs: [TabItemView] = []
    /// The line that shows where a dragged tab will land. Drawn over the tabs; nothing moves until the drop.
    private let dropLine = DropLineView()
    /// The tab being dragged and the gap it would drop into (0 before the first tab, `tabs.count` after the last).
    private var drag: (source: Int, gap: Int?)?
    /// Whether tabs can be dragged (and moved from the accessibility menu) to a new place.
    private let reorderable: Bool

    var chip: ConversationChip? {
        didSet {
            guard chip != oldValue else { return }
            chipButton.chipState = chip ?? .idle
            chipButton.isHidden = chip == nil
        }
    }

    /// The reader's strip, or with `actions` another strip's own controls at the end in place of the reader's
    /// (Ask Claude, pin, the conversation chip). `reorderable: false` keeps the tabs in the order they are given.
    init(actions custom: [NSView]? = nil, reorderable: Bool = true) {
        self.reorderable = reorderable
        super.init(frame: .zero)
        row.orientation = .horizontal
        row.spacing = 0
        row.alignment = .top
        row.translatesAutoresizingMaskIntoConstraints = false
        let document = FlippedView()
        document.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(row)
        dropLine.isHidden = true
        document.addSubview(dropLine) // after the row, so it draws over the tabs
        scroll.documentView = document
        scroll.drawsBackground = false
        scroll.hasHorizontalScroller = true
        scroll.hasVerticalScroller = false
        scroll.scrollerStyle = .overlay
        scroll.autohidesScrollers = true
        scroll.horizontalScrollElasticity = .none
        scroll.verticalScrollElasticity = .none
        scroll.contentView.drawsBackground = false

        let ask = FlatButton(title: "Ask in Chat", claude: false, kind: .ghost, size: .compact, target: self, action: #selector(askPressed))
        ask.toolTip = "Start a message about this file"
        let pin = FlatButton(title: "Pin this file beside the conversation", symbol: "pin", kind: .ghost, size: .icon, target: self, action: #selector(pinPressed))
        chipButton.target = self
        chipButton.action = #selector(chipPressed)
        chipButton.isHidden = true
        actions.orientation = .horizontal
        actions.spacing = Space.xs
        actions.edgeInsets = NSEdgeInsets(top: 0, left: Space.s, bottom: 0, right: Space.s)
        actions.setViews(custom ?? [chipButton, ask, pin], in: .trailing)
        actions.detachesHiddenViews = true
        actions.setHuggingPriority(.required, for: .horizontal)
        actions.setContentCompressionResistancePriority(.required, for: .horizontal)

        for v in [scroll, actions] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            addSubview(v)
        }
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            scroll.topAnchor.constraint(equalTo: topAnchor),
            scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            scroll.trailingAnchor.constraint(equalTo: actions.leadingAnchor),
            actions.trailingAnchor.constraint(equalTo: trailingAnchor),
            actions.topAnchor.constraint(equalTo: topAnchor),
            actions.bottomAnchor.constraint(equalTo: bottomAnchor),
            document.topAnchor.constraint(equalTo: scroll.contentView.topAnchor),
            document.leadingAnchor.constraint(equalTo: scroll.contentView.leadingAnchor),
            document.heightAnchor.constraint(equalTo: scroll.contentView.heightAnchor),
            row.leadingAnchor.constraint(equalTo: document.leadingAnchor),
            row.topAnchor.constraint(equalTo: document.topAnchor),
            row.bottomAnchor.constraint(equalTo: document.bottomAnchor),
            row.trailingAnchor.constraint(equalTo: document.trailingAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var intrinsicContentSize: NSSize { NSSize(width: NSView.noIntrinsicMetric, height: Metric.tabStrip) }

    /// The pane fill, with the one-point line under the tabs; the active tab paints over its part of it.
    override func draw(_ dirtyRect: NSRect) {
        Theme.side.setFill()
        bounds.fill()
        Theme.border.setFill()
        NSRect(x: 0, y: isFlipped ? bounds.maxY - Stroke.hairline : 0, width: bounds.width, height: Stroke.hairline).fill()
    }

    func update(_ items: [TabStripItem], active: Int?) {
        if items.map(\.id) != tabs.map(\.item.id) {
            endDrag(dropping: false) // the tabs changed under the drag: its indexes mean nothing now
            tabs.forEach { $0.removeFromSuperview() }
            tabs = items.indices.map { index in
                let tab = TabItemView(item: items[index])
                tab.onSelect = { [weak self, weak tab] in self?.forward(tab) { self?.onSelect?($0) } }
                tab.onClose = { [weak self, weak tab] in self?.forward(tab) { self?.onClose?($0) } }
                tab.onKeep = { [weak self, weak tab] in self?.forward(tab) { self?.onKeep?($0) } }
                tab.onMenu = { [weak self, weak tab] in
                    guard let self, let tab, let index = self.tabs.firstIndex(where: { $0 === tab }) else { return nil }
                    return self.onMenu?(index)
                }
                guard reorderable else { return tab }
                tab.onDrag = { [weak self, weak tab] event in self?.dragged(tab, event) }
                tab.onDrop = { [weak self] in self?.endDrag(dropping: true) }
                tab.onStep = { [weak self, weak tab] step in
                    guard let self, let tab, let index = self.tabs.firstIndex(where: { $0 === tab }) else { return false }
                    let destination = index + step
                    guard self.tabs.indices.contains(destination) else { return false }
                    self.onMove?(index, destination)
                    return true
                }
                return tab
            }
            tabs.forEach { row.addArrangedSubview($0) }
        }
        for (index, tab) in tabs.enumerated() {
            tab.item = items[index]
            tab.isActive = index == active
        }
        activeIndex = active
        layoutSubtreeIfNeeded()
        revealActive()
    }

    /// The active tab at the last update, kept in view when the strip's width changes (a tool window opening beside it).
    private var activeIndex: Int?
    private var laidOutWidth: CGFloat = 0

    private func revealActive() {
        guard let activeIndex, tabs.indices.contains(activeIndex) else { return }
        let tab = tabs[activeIndex]
        tab.scrollToVisible(tab.bounds)
    }

    override func layout() {
        super.layout()
        guard bounds.width != laidOutWidth else { return }
        laidOutWidth = bounds.width
        // Once the scroll view inside has its new width too.
        DispatchQueue.main.async { [weak self] in self?.revealActive() }
    }

    /// Hands a tab's action on with its current index, after the click that caused it has finished.
    private func forward(_ tab: TabItemView?, _ action: @escaping (Int) -> Void) {
        guard let tab, let index = tabs.firstIndex(where: { $0 === tab }) else { return }
        DispatchQueue.main.async { action(index) }
    }

    // MARK: Dragging a tab

    /// The pointer moved with a tab held down (past the drag threshold). The line goes to the nearest gap; it
    /// hides when the drop would leave the tab where it is, or when the pointer leaves the strip (a drop there
    /// does nothing). The tabs themselves stay put until the drop: a list never reorders under the pointer.
    private func dragged(_ tab: TabItemView?, _ event: NSEvent) {
        guard let tab, let source = tabs.firstIndex(where: { $0 === tab }) else { return }
        if drag == nil { drag = (source, nil); tab.isDragged = true }
        row.superview?.autoscroll(with: event) // overflowing tabs scroll while the pointer is past an edge
        let inStrip = convert(event.locationInWindow, from: nil)
        let x = row.convert(event.locationInWindow, from: nil).x
        let gap = tabs.firstIndex { x < $0.frame.midX } ?? tabs.count
        let lands = bounds.insetBy(dx: 0, dy: -Metric.tabStrip / 2).contains(inStrip)
            ? ReaderState.destination(moving: source, toGap: gap, count: tabs.count) : nil
        drag = (source, lands == nil ? nil : gap)
        showDropLine(at: lands == nil ? nil : gap)
    }

    /// Shows a drag in progress without a mouse: the tab dimmed and the line at the gap, as mid-drag. For the
    /// `tabdrag` launch action, since a screenshot cannot hold a real drag. The next real press or update ends it.
    func previewDrag(source: Int, gap: Int) {
        guard tabs.indices.contains(source) else { return }
        endDrag(dropping: false)
        tabs[source].isDragged = true
        let lands = ReaderState.destination(moving: source, toGap: gap, count: tabs.count) != nil
        drag = (source, lands ? gap : nil)
        showDropLine(at: lands ? gap : nil)
    }

    private func showDropLine(at gap: Int?) {
        guard let gap, let document = dropLine.superview else { dropLine.isHidden = true; return }
        let edge = gap < tabs.count ? tabs[gap].frame.minX : tabs.last?.frame.maxX ?? 0
        let x = row.convert(NSPoint(x: edge, y: 0), to: document).x
        let width = Stroke.indicator
        dropLine.frame = NSRect(x: min(max(x - width / 2, 0), document.bounds.width - width), y: 0, width: width, height: Metric.tabStrip)
        dropLine.isHidden = false
    }

    private func endDrag(dropping: Bool) {
        guard let current = drag else { return }
        drag = nil
        dropLine.isHidden = true
        tabs.forEach { $0.isDragged = false }
        guard dropping, let gap = current.gap,
              let destination = ReaderState.destination(moving: current.source, toGap: gap, count: tabs.count) else { return }
        DispatchQueue.main.async { [weak self] in self?.onMove?(current.source, destination) }
    }

    /// A tab's own width for this item, for a strip that decides how its tabs fit (`SessionTabStrip`).
    static func naturalWidth(_ item: TabStripItem) -> CGFloat { TabItemView.naturalWidth(item) }

    /// The width the tabs have, between the strip's start and its actions, at the last layout.
    var roomForTabs: CGFloat { scroll.frame.width }

    @objc private func askPressed() { onAsk?() }
    @objc private func pinPressed() { onPin?() }
    @objc private func chipPressed() { onShowConversation?() }
}

private final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

/// Where a dragged tab will land: a 2 pt line, full height, in the focus colour (not the accent: a drop is
/// navigation, not Claude). It appears and moves without animation.
private final class DropLineView: NSView {
    override func draw(_ dirtyRect: NSRect) {
        Theme.focusRing.setFill()
        bounds.fill()
    }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

// MARK: - A tab

/// One tab: leading 10, a 16 pt icon, 6, the name, and a 28 pt slot for the close button. A single click shows
/// it, a double click keeps it (a preview tab becomes an ordinary one), a middle click closes it.
private final class TabItemView: NSView {
    var onSelect: (() -> Void)?
    var onClose: (() -> Void)?
    var onKeep: (() -> Void)?
    var onMenu: (() -> NSMenu?)?
    /// The pointer moved with this tab held down, past the drag threshold; then the button came up.
    var onDrag: ((NSEvent) -> Void)?
    var onDrop: (() -> Void)?
    /// Move one place left (-1) or right (1), from the accessibility actions. False at an end.
    var onStep: ((Int) -> Bool)?

    var item: TabStripItem { didSet { if item != oldValue { refresh() } } }
    var isActive = false { didSet { if isActive != oldValue { refresh() } } }
    /// Being dragged: the tab dims in its place, so you can see which one will move.
    var isDragged = false { didSet { if isDragged != oldValue { needsDisplay = true } } }
    private var pressedAt: NSPoint?
    private var dragging = false
    private var hovering = false { didSet { if hovering != oldValue { close.tabHovered = hovering } } }

    private let icon = NSImageView()
    /// A session's state in the icon's place (`TabStripItem.mark`).
    private let mark = SessionStateMark()
    private let label = NSTextField(labelWithString: "")
    private let close = TabCloseButton()
    /// The popover text last given, so it is set again only when it changes.
    private var lastTip: String?
    private var width: NSLayoutConstraint!

    init(item: TabStripItem) {
        self.item = item
        super.init(frame: .zero)
        icon.imageScaling = .scaleProportionallyDown
        label.lineBreakMode = .byTruncatingMiddle
        // One line whatever the title: a name with spaces would otherwise wrap inside the tab.
        label.maximumNumberOfLines = 1
        label.cell?.usesSingleLineMode = true
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        close.target = self
        close.action = #selector(closePressed)
        for v in [icon, mark, label, close] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            addSubview(v)
        }
        width = widthAnchor.constraint(equalToConstant: Metric.tabMinWidth)
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: Metric.tabStrip),
            width,
            icon.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Space.s + Space.xs),
            icon.centerYAnchor.constraint(equalTo: centerYAnchor),
            icon.widthAnchor.constraint(equalToConstant: IconSize.box),
            icon.heightAnchor.constraint(equalToConstant: IconSize.box),
            mark.centerXAnchor.constraint(equalTo: icon.centerXAnchor),
            mark.centerYAnchor.constraint(equalTo: icon.centerYAnchor),
            mark.widthAnchor.constraint(equalToConstant: IconSize.box),
            mark.heightAnchor.constraint(equalToConstant: IconSize.box),
            label.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: Metric.iconGap),
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
            label.trailingAnchor.constraint(equalTo: close.leadingAnchor),
            close.trailingAnchor.constraint(equalTo: trailingAnchor),
            close.centerYAnchor.constraint(equalTo: centerYAnchor),
            close.widthAnchor.constraint(equalToConstant: Metric.tabCloseSlot),
            close.heightAnchor.constraint(equalToConstant: Metric.tabStrip),
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private func refresh() {
        let title = Self.title(item, colour: item.deleted ? Theme.removed : isActive ? Theme.strong : Theme.muted)
        // The cut goes in the attributed text itself: the field's own line break mode does not reach it.
        let cut = NSMutableParagraphStyle()
        cut.lineBreakMode = item.truncatesTail ? .byTruncatingTail : .byTruncatingMiddle
        title.addAttribute(.paragraphStyle, value: cut, range: NSRange(location: 0, length: title.length))
        label.attributedStringValue = title
        icon.image = NSImage(systemSymbolName: item.symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: IconSize.glyph, weight: .regular))
        icon.contentTintColor = isActive ? Theme.text : Theme.muted
        icon.isHidden = item.mark != .quiet
        mark.state = item.mark
        // Our popover: a tab's first line is its title, the rest (branch, state, turns and cost) its detail.
        if item.tooltip != lastTip {
            lastTip = item.tooltip
            if let url = item.historyURL {
                let base = TipDetail(text: item.tooltip)
                addTip(base, load: TipLoads.history(of: url, base: base))
            } else {
                addTip(item.tooltip)
            }
        }
        close.tabActive = isActive
        close.showsDot = item.changed || item.unsaved
        close.dotColour = item.unsaved ? Theme.text : Theme.modified
        close.setAccessibilityLabel(item.closeName ?? "Close tab \(item.title)")
        setAccessibilityLabel(item.accessibilityName ?? "Tab \(item.title)")
        setAccessibilityValue(item.unsaved ? "Unsaved" : item.isPreview ? "Preview" : nil)
        setAccessibilitySelected(isActive)
        width.constant = item.width ?? Self.naturalWidth(item)
        needsDisplay = true
    }

    private static func title(_ item: TabStripItem, colour: NSColor) -> NSMutableAttributedString {
        var font = Theme.font(TextStyle.body)
        if item.isPreview { font = NSFontManager.shared.convert(font, toHaveTrait: .italicFontMask) }
        let title = NSMutableAttributedString(string: item.title, attributes: [.font: font, .foregroundColor: colour])
        if let suffix = item.suffix {
            title.append(NSAttributedString(string: " " + suffix, attributes: [.font: Theme.font(TextStyle.caption), .foregroundColor: Theme.muted]))
        }
        return title
    }

    /// The tab's own width: its whole title, between the narrowest and widest a tab gets.
    static func naturalWidth(_ item: TabStripItem) -> CGFloat {
        let natural = Space.s + Space.xs + IconSize.box + Metric.iconGap + ceil(title(item, colour: Theme.text).size().width) + Metric.tabCloseSlot
        return min(Metric.tabMaxWidth, max(Metric.tabMinWidth, natural))
    }

    override func draw(_ dirtyRect: NSRect) {
        if isDragged {
            Theme.selection.setFill()
            bounds.fill()
        } else if isActive {
            Theme.background.setFill()
            bounds.fill()
            Theme.accent.setFill()
            NSRect(x: 0, y: isFlipped ? 0 : bounds.maxY - Stroke.indicator, width: bounds.width, height: Stroke.indicator).fill()
        }
        Theme.border.setFill()
        NSRect(x: bounds.maxX - Stroke.hairline, y: 0, width: Stroke.hairline, height: bounds.height).fill()
    }

    override func mouseDown(with event: NSEvent) {
        pressedAt = event.locationInWindow
        dragging = false
        if event.clickCount >= 2 { onKeep?() } else { onSelect?() }
    }

    override func mouseDragged(with event: NSEvent) {
        guard let start = pressedAt else { return }
        if !dragging {
            let point = event.locationInWindow
            guard hypot(point.x - start.x, point.y - start.y) >= Metric.dragThreshold else { return }
            dragging = true
        }
        onDrag?(event)
    }

    override func mouseUp(with event: NSEvent) {
        pressedAt = nil
        if dragging { dragging = false; onDrop?() }
    }

    override func accessibilityCustomActions() -> [NSAccessibilityCustomAction]? {
        guard onStep != nil else { return nil } // a strip whose tabs keep their order
        return [
            NSAccessibilityCustomAction(name: "Move tab left") { [weak self] in self?.onStep?(-1) ?? false },
            NSAccessibilityCustomAction(name: "Move tab right") { [weak self] in self?.onStep?(1) ?? false },
        ]
    }

    override func otherMouseDown(with event: NSEvent) {
        if event.buttonNumber == 2 { onClose?() } else { super.otherMouseDown(with: event) }
    }

    override func menu(for event: NSEvent) -> NSMenu? { onMenu?() }

    override func accessibilityPerformPress() -> Bool {
        onSelect?()
        return true
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    @objc private func closePressed() { onClose?() }
}

/// The close slot of a tab: an `xmark` on the active tab and on hover, a dot when the file has unsaved edits
/// (text colour) or changed since you looked (`modified`); the dot turns back into the `xmark` under the pointer.
/// Nothing otherwise. It stays in the accessibility tree even when it draws nothing.
private final class TabCloseButton: NSButton {
    var tabActive = false { didSet { needsDisplay = true } }
    var tabHovered = false { didSet { needsDisplay = true } }
    var showsDot = false { didSet { needsDisplay = true } }
    var dotColour = Theme.modified { didSet { needsDisplay = true } }
    private var hovering = false { didSet { needsDisplay = true } }

    init() {
        super.init(frame: .zero)
        isBordered = false
        title = ""
        setButtonType(.momentaryChange)
        focusRingType = .none
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    override func draw(_ dirtyRect: NSRect) {
        let box = NSRect(x: (bounds.width - Metric.headerAction) / 2, y: (bounds.height - Metric.headerAction) / 2, width: Metric.headerAction, height: Metric.headerAction)
        if showsDot && !hovering {
            dotColour.setFill()
            let dot = IconSize.dot
            NSBezierPath(ovalIn: NSRect(x: box.midX - dot / 2, y: box.midY - dot / 2, width: dot, height: dot)).fill()
            return
        }
        guard tabActive || tabHovered || hovering else { return }
        if hovering {
            (isHighlighted ? Theme.selection : Theme.hover).setFill()
            NSBezierPath(roundedRect: box, xRadius: Radius.xs, yRadius: Radius.xs).fill()
        }
        guard let glyph = NSImage(systemSymbolName: "xmark", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .semibold)) else { return }
        let tint = hovering ? Theme.text : Theme.muted
        let tinted = NSImage(size: glyph.size, flipped: false) { frame in
            glyph.draw(in: frame)
            tint.set()
            frame.fill(using: .sourceAtop)
            return true
        }
        tinted.draw(in: NSRect(x: box.midX - glyph.size.width / 2, y: box.midY - glyph.size.height / 2, width: glyph.size.width, height: glyph.size.height))
    }
}

// MARK: - The chip

/// Stands in for the conversation while it is out of view: "Claude", "Claude is working", or "Waiting for you"
/// in the accent with a dot, the one place the strip uses the accent. A click brings the conversation back.
private final class ConversationChipButton: NSButton {
    var chipState: ConversationChip = .idle { didSet { refresh() } }
    private var hovering = false { didSet { needsDisplay = true } }

    init() {
        super.init(frame: .zero)
        isBordered = false
        setButtonType(.momentaryPushIn)
        focusRingType = .none
        setAccessibilityLabel("Show conversation")
        addTip("Show the conversation", action: #selector(MainWindowController.focusComposer(_:)))
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private var text: String {
        switch chipState {
        case .idle: return "Claude"
        case .working: return "Claude is working"
        case .waiting: return "Waiting for you"
        }
    }

    private var colour: NSColor { chipState == .waiting ? Theme.accent : hovering ? Theme.text : Theme.muted }

    private func refresh() {
        setAccessibilityValue(text)
        invalidateIntrinsicContentSize()
        needsDisplay = true
    }

    private var attributed: NSAttributedString {
        NSAttributedString(string: text, attributes: [.font: Theme.font(TextStyle.callout.weight(.medium)), .foregroundColor: colour])
    }

    /// A dot when waiting, the speech bubble otherwise.
    private var leadWidth: CGFloat { chipState == .waiting ? IconSize.dot : IconSize.status }

    override var intrinsicContentSize: NSSize {
        NSSize(width: ceil(Metric.buttonPadCompact * 2 + leadWidth + Space.s + attributed.size().width), height: Metric.buttonCompact)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    override func draw(_ dirtyRect: NSRect) {
        if hovering || isHighlighted {
            (isHighlighted ? Theme.selection : Theme.hover).setFill()
            NSBezierPath(roundedRect: bounds, xRadius: Radius.m, yRadius: Radius.m).fill()
        }
        var x = Metric.buttonPadCompact
        if chipState == .waiting {
            Theme.accent.setFill()
            NSBezierPath(ovalIn: NSRect(x: x, y: (bounds.height - IconSize.dot) / 2, width: IconSize.dot, height: IconSize.dot)).fill()
        } else if let glyph = NSImage(systemSymbolName: "bubble.left", accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: IconSize.status, weight: .regular)) {
            let tint = colour
            let tinted = NSImage(size: glyph.size, flipped: false) { frame in
                glyph.draw(in: frame)
                tint.set()
                frame.fill(using: .sourceAtop)
                return true
            }
            tinted.draw(in: NSRect(x: x, y: (bounds.height - glyph.size.height) / 2, width: glyph.size.width, height: glyph.size.height))
        }
        x += leadWidth + Space.s
        let text = attributed
        text.draw(at: NSPoint(x: x, y: (bounds.height - text.size().height) / 2))
    }
}
