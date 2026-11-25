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
}

/// What the chip at the end of the strip says while the conversation is out of view.
enum ConversationChip: Equatable {
    case idle, working, waiting
}

/// The reader's tab strip, VS Code style: 32 pt on the pane colour, tabs that connect to the document below
/// (the active tab has the document's fill and no line under it), italic preview tabs, close buttons on hover,
/// and at the end the actions for the open file. Overflowing tabs scroll sideways.
final class TabStripView: NSView {
    var onSelect: ((Int) -> Void)?
    var onClose: ((Int) -> Void)?
    var onKeep: ((Int) -> Void)?
    var onMenu: ((Int) -> NSMenu?)?
    var onAsk: (() -> Void)?
    var onPin: (() -> Void)?
    var onShowConversation: (() -> Void)?

    private let scroll = NSScrollView()
    private let row = NSStackView()
    private let actions = NSStackView()
    private let chipButton = ConversationChipButton()
    private var tabs: [TabItemView] = []

    var chip: ConversationChip? {
        didSet {
            guard chip != oldValue else { return }
            chipButton.chipState = chip ?? .idle
            chipButton.isHidden = chip == nil
        }
    }

    init() {
        super.init(frame: .zero)
        row.orientation = .horizontal
        row.spacing = 0
        row.alignment = .top
        row.translatesAutoresizingMaskIntoConstraints = false
        let document = FlippedView()
        document.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(row)
        scroll.documentView = document
        scroll.drawsBackground = false
        scroll.hasHorizontalScroller = true
        scroll.hasVerticalScroller = false
        scroll.scrollerStyle = .overlay
        scroll.autohidesScrollers = true
        scroll.horizontalScrollElasticity = .none
        scroll.verticalScrollElasticity = .none
        scroll.contentView.drawsBackground = false

        let ask = FlatButton(title: "Ask Claude", claude: true, kind: .ghost, size: .compact, target: self, action: #selector(askPressed))
        ask.toolTip = "Start a message about this file"
        let pin = FlatButton(title: "Pin this file beside the conversation", symbol: "pin", kind: .ghost, size: .icon, target: self, action: #selector(pinPressed))
        chipButton.target = self
        chipButton.action = #selector(chipPressed)
        chipButton.isHidden = true
        actions.orientation = .horizontal
        actions.spacing = Space.xs
        actions.edgeInsets = NSEdgeInsets(top: 0, left: Space.s, bottom: 0, right: Space.s)
        actions.setViews([chipButton, ask, pin], in: .trailing)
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
                return tab
            }
            tabs.forEach { row.addArrangedSubview($0) }
        }
        for (index, tab) in tabs.enumerated() {
            tab.item = items[index]
            tab.isActive = index == active
        }
        layoutSubtreeIfNeeded()
        if let active, tabs.indices.contains(active) {
            let tab = tabs[active]
            tab.scrollToVisible(tab.bounds)
        }
    }

    /// Hands a tab's action on with its current index, after the click that caused it has finished.
    private func forward(_ tab: TabItemView?, _ action: @escaping (Int) -> Void) {
        guard let tab, let index = tabs.firstIndex(where: { $0 === tab }) else { return }
        DispatchQueue.main.async { action(index) }
    }

    @objc private func askPressed() { onAsk?() }
    @objc private func pinPressed() { onPin?() }
    @objc private func chipPressed() { onShowConversation?() }
}

private final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

// MARK: - A tab

/// One tab: leading 10, a 16 pt icon, 6, the name, and a 28 pt slot for the close button. A single click shows
/// it, a double click keeps it (a preview tab becomes an ordinary one), a middle click closes it.
private final class TabItemView: NSView {
    var onSelect: (() -> Void)?
    var onClose: (() -> Void)?
    var onKeep: (() -> Void)?
    var onMenu: (() -> NSMenu?)?

    var item: TabStripItem { didSet { if item != oldValue { refresh() } } }
    var isActive = false { didSet { if isActive != oldValue { refresh() } } }
    private var hovering = false { didSet { if hovering != oldValue { close.tabHovered = hovering } } }

    private let icon = NSImageView()
    private let label = NSTextField(labelWithString: "")
    private let close = TabCloseButton()
    private var width: NSLayoutConstraint!

    init(item: TabStripItem) {
        self.item = item
        super.init(frame: .zero)
        icon.imageScaling = .scaleProportionallyDown
        label.lineBreakMode = .byTruncatingMiddle
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        close.target = self
        close.action = #selector(closePressed)
        for v in [icon, label, close] as [NSView] {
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
        let colour = item.deleted ? Theme.removed : isActive ? Theme.strong : Theme.muted
        var font = Theme.font(TextStyle.body)
        if item.isPreview { font = NSFontManager.shared.convert(font, toHaveTrait: .italicFontMask) }
        let title = NSMutableAttributedString(string: item.title, attributes: [.font: font, .foregroundColor: colour])
        if let suffix = item.suffix {
            title.append(NSAttributedString(string: " " + suffix, attributes: [.font: Theme.font(TextStyle.caption), .foregroundColor: Theme.muted]))
        }
        label.attributedStringValue = title
        icon.image = NSImage(systemSymbolName: item.symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: IconSize.glyph, weight: .regular))
        icon.contentTintColor = isActive ? Theme.text : Theme.muted
        toolTip = item.tooltip
        close.tabActive = isActive
        close.showsDot = item.changed
        close.setAccessibilityLabel("Close tab \(item.title)")
        setAccessibilityLabel("Tab \(item.title)")
        setAccessibilityValue(item.isPreview ? "Preview" : nil)
        setAccessibilitySelected(isActive)
        let natural = Space.s + Space.xs + IconSize.box + Metric.iconGap + ceil(title.size().width) + Metric.tabCloseSlot
        width.constant = min(Metric.tabMaxWidth, max(Metric.tabMinWidth, natural))
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        if isActive {
            Theme.background.setFill()
            bounds.fill()
        }
        Theme.border.setFill()
        NSRect(x: bounds.maxX - Stroke.hairline, y: 0, width: Stroke.hairline, height: bounds.height).fill()
    }

    override func mouseDown(with event: NSEvent) {
        if event.clickCount >= 2 { onKeep?() } else { onSelect?() }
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

/// The close slot of a tab: an `xmark` on the active tab and on hover, a `modified` dot when the file changed
/// since you looked (the dot turns back into the `xmark` under the pointer), nothing otherwise. It stays in the
/// accessibility tree even when it draws nothing.
private final class TabCloseButton: NSButton {
    var tabActive = false { didSet { needsDisplay = true } }
    var tabHovered = false { didSet { needsDisplay = true } }
    var showsDot = false { didSet { needsDisplay = true } }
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
            Theme.modified.setFill()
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
        toolTip = "Show the conversation (⌘L)"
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
