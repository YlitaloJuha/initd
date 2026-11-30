import AppKit

/// The message box. Grows with its text up to a few lines; Return sends, Shift-Return adds a line.
///
/// Inside one box, top to bottom: messages queued while Claude works, the slash-command list while a command is being typed, the chips of what goes with
/// the next message (pins, files from the reader), the text, and one quiet row of controls (model, effort, Plan
/// first). The owner keeps every value per conversation and sets it here; the `on…` closures report the user's choices.
final class ComposerView: NSView, NSTextViewDelegate {
    var onSend: ((String) -> Void)?

    var placeholder: String {
        get { textView.placeholder }
        set { textView.placeholder = newValue; textView.needsDisplay = true }
    }

    var isEnabled: Bool = true {
        didSet { textView.isEditable = isEnabled; alphaValue = isEnabled ? 1 : 0.5 }
    }

    // MARK: Plan first

    /// Plan first: the next message starts in plan mode. `onPlanFirstChange` reports the user's toggle (the chip,
    /// or Shift-Tab in the text).
    var planFirst = false {
        didSet { planChip.isOn = planFirst }
    }
    var onPlanFirstChange: ((Bool) -> Void)?
    /// Hidden where there is nothing to plan (read-only conversations).
    var planFirstAvailable = true {
        didSet { planChip.isHidden = !planFirstAvailable }
    }

    // MARK: Model and effort

    /// The model chosen for the conversation (a full id), or nil for Claude Code's default; `modelTitle` is what the
    /// chip says, usually the model the CLI resolved.
    var model: String? { didSet { updateChips() } }
    var modelTitle = "Default model" { didSet { updateChips() } }
    var effort: String? { didSet { updateChips() } }
    var onModelChange: ((String?) -> Void)?
    var onEffortChange: ((String?) -> Void)?

    // MARK: Attachments

    struct Chip: Equatable {
        enum Kind: Equatable { case file, page, quote, unpinned }
        let kind: Kind
        let title: String
        /// Says what will be sent: "Pinned file, sent with the next message".
        let help: String
    }

    /// What goes with the next message, in the order it is sent.
    var chips: [Chip] = [] { didSet { if chips != oldValue { rebuildChips() } } }
    var onRemoveChip: ((Int) -> Void)?

    // MARK: Queue

    /// Messages typed while Claude works, shown at the top of the box (`QueueView`).
    let queueView = QueueView()
    /// ↑ in an empty box: the owner puts the last queued message back. Returns false when there is none.
    var onTakeBack: (() -> Bool)?
    /// Esc in an empty box (with no command list open): the owner stops Claude if it is working.
    var onEscape: (() -> Bool)?

    // MARK: Slash commands

    /// The session's commands and skills, from the latest `system/init`, for completion after `/`.
    var slashCommands: [String] = [] { didSet { updateCompletion() } }
    var skills: [String] = []

    // MARK: Views

    let textView = ComposerTextView(frame: .zero)
    private let scrollView = NSScrollView()
    private let commandList = CommandListView()
    private let chipRow = ChipFlow()
    private let controlRow = NSStackView()
    private lazy var modelChip = ControlChip(title: "Default model", menu: true, target: self, action: #selector(showModelMenu(_:)))
    private lazy var effortChip = ControlChip(title: "Effort", menu: true, target: self, action: #selector(showEffortMenu(_:)))
    private lazy var planChip = ControlChip(title: "Plan first", symbol: "list.bullet.clipboard", menu: false, target: self, action: #selector(togglePlanFirst(_:)))
    private var textHeight: NSLayoutConstraint!
    /// The text completion was closed for with Esc; it stays closed until the text changes.
    private var dismissedFor: String?

    private static let textFont = NSFont.systemFont(ofSize: TextStyle.reading.size)

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.cornerRadius = Radius.l
        layer?.borderWidth = Stroke.hairline

        textView.delegate = self
        textView.font = Self.textFont
        textView.isRichText = false
        textView.allowsUndo = true
        textView.drawsBackground = false
        textView.textColor = Theme.text
        textView.insertionPointColor = Theme.strong
        textView.textContainerInset = NSSize(width: Space.s, height: Space.m)
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = false
        textView.autoresizingMask = [.width]
        textView.textContainer?.widthTracksTextView = true
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false

        scrollView.documentView = textView
        scrollView.drawsBackground = false
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true

        commandList.isHidden = true
        commandList.onPick = { [weak self] index in self?.complete(index) }

        chipRow.isHidden = true
        chipRow.setAccessibilityLabel("Sent with the next message")

        modelChip.addTip(TipDetail("Model", lines: ["The model for this conversation"], note: "Click to choose another"))
        modelChip.setAccessibilityLabel("Model")
        effortChip.addTip(TipDetail("Effort", lines: ["How hard Claude thinks", "Higher is slower and costs more"], note: "Click to choose"))
        effortChip.setAccessibilityLabel("Effort")
        planChip.addTip(TipDetail("Plan first", lines: ["Claude plans first and asks before changing anything"], note: "Shift-Tab turns it on or off"))
        planChip.setAccessibilityLabel("Plan first")
        controlRow.orientation = .horizontal
        controlRow.spacing = Space.xs
        controlRow.edgeInsets = NSEdgeInsets(top: 0, left: Space.xs, bottom: Space.xs, right: Space.xs)
        controlRow.setViews([modelChip, effortChip, planChip], in: .leading)
        // Narrow panes truncate the model's name before anything is pushed out of the row.
        modelChip.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let stack = NSStackView(views: [queueView, commandList, chipRow, scrollView, controlRow])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 0
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)

        // The box takes the row's width beside the send button, whatever its controls measure.
        setContentHuggingPriority(NSLayoutConstraint.Priority(1), for: .horizontal)
        setContentCompressionResistancePriority(NSLayoutConstraint.Priority(1), for: .horizontal)
        for inner in [stack, controlRow] { inner.setHuggingPriority(NSLayoutConstraint.Priority(1), for: .horizontal) }
        textHeight = scrollView.heightAnchor.constraint(equalToConstant: Metric.composerMin)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrollView.widthAnchor.constraint(equalTo: stack.widthAnchor),
            commandList.widthAnchor.constraint(equalTo: stack.widthAnchor),
            queueView.widthAnchor.constraint(equalTo: stack.widthAnchor),
            chipRow.widthAnchor.constraint(equalTo: stack.widthAnchor),
            controlRow.widthAnchor.constraint(equalTo: stack.widthAnchor),
            textHeight,
        ])
        applyColors()
        updateChips()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    /// In the input row beside the send button, the box takes all the width the button leaves. A stack's default
    /// gravity areas would size it by its chips and controls instead, so it changed width as they changed.
    override func viewDidMoveToSuperview() {
        super.viewDidMoveToSuperview()
        (superview as? NSStackView)?.distribution = .fill
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    private func applyColors() {
        effectiveAppearance.performAsCurrentDrawingAppearance {
            layer?.backgroundColor = Theme.raised.cgColor
            // The quiet outline: the composer is always there, so it need not call out.
            layer?.borderColor = Theme.border.cgColor
        }
    }

    /// Setting the text goes through the same path as typing, so a launch action can open the command list.
    var text: String {
        get { textView.string }
        set {
            textView.string = newValue
            textView.setSelectedRange(NSRange(location: (newValue as NSString).length, length: 0))
            resize()
            updateCompletion()
        }
    }

    func focus() {
        window?.makeFirstResponder(textView)
    }

    func textDidChange(_ notification: Notification) {
        resize()
        textView.needsDisplay = true
        updateCompletion()
    }

    private func resize() {
        guard let manager = textView.layoutManager, let container = textView.textContainer else { return }
        manager.ensureLayout(for: container)
        let wanted = manager.usedRect(for: container).height + textView.textContainerInset.height * 2
        textHeight.constant = min(max(wanted, Metric.composerMin), Metric.composerMax)
    }

    @objc func togglePlanFirst(_ sender: Any?) {
        guard planFirstAvailable else { return }
        planFirst.toggle()
        onPlanFirstChange?(planFirst)
    }

    func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if !commandList.isHidden {
            switch selector {
            case #selector(NSResponder.moveDown(_:)): commandList.move(1); return true
            case #selector(NSResponder.moveUp(_:)): commandList.move(-1); return true
            case #selector(NSResponder.insertTab(_:)), #selector(NSResponder.insertNewline(_:)):
                complete(commandList.selected)
                return true
            case #selector(NSResponder.cancelOperation(_:)):
                dismissedFor = text
                hideCompletion()
                return true
            default: break
            }
        }
        if text.isEmpty {
            if selector == #selector(NSResponder.moveUp(_:)), onTakeBack?() == true { return true }
            if selector == #selector(NSResponder.cancelOperation(_:)), onEscape?() == true { return true }
        }
        if selector == #selector(NSResponder.insertBacktab(_:)) {
            togglePlanFirst(nil)
            return true
        }
        guard selector == #selector(NSResponder.insertNewline(_:)) else { return false }
        if NSApp.currentEvent?.modifierFlags.contains(.shift) == true {
            textView.insertNewlineIgnoringFieldEditor(nil)
            return true
        }
        let message = text
        text = ""
        onSend?(message)
        return true
    }

    // MARK: Model and effort menus

    private func updateChips() {
        modelChip.title = modelTitle
        modelChip.isChosen = model != nil
        effortChip.title = effort.flatMap(EffortLevel.init(rawValue:))?.rawValue ?? "Default effort"
        effortChip.isChosen = effort != nil
        modelChip.setAccessibilityValue(modelTitle)
        effortChip.setAccessibilityValue(effort ?? "Default")
    }

    @objc func showModelMenu(_ sender: Any?) {
        let menu = NSMenu()
        for choice in ModelCatalog.choices {
            let item = MenuChoice.add(to: menu, title: choice.name) { [weak self] in self?.onModelChange?(choice.id) }
            item.subtitle = choice.id
            item.state = model == choice.id ? .on : .off
        }
        menu.addItem(.separator())
        let standard = MenuChoice.add(to: menu, title: "Claude Code's default") { [weak self] in self?.onModelChange?(nil) }
        standard.state = model == nil ? .on : .off
        menu.popUp(above: modelChip)
    }

    @objc func showEffortMenu(_ sender: Any?) {
        let menu = NSMenu()
        for level in EffortLevel.allCases {
            let item = MenuChoice.add(to: menu, title: level.rawValue) { [weak self] in self?.onEffortChange?(level.rawValue) }
            item.subtitle = level.blurb
            item.state = effort == level.rawValue ? .on : .off
        }
        menu.addItem(.separator())
        let standard = MenuChoice.add(to: menu, title: "Claude Code's default") { [weak self] in self?.onEffortChange?(nil) }
        standard.state = effort == nil ? .on : .off
        menu.popUp(above: effortChip)
    }

    // MARK: Chips

    private func rebuildChips() {
        chipRow.chips = chips.enumerated().map { index, chip in
            AttachmentChip(chip) { [weak self] in self?.onRemoveChip?(index) }
        }
        chipRow.isHidden = chips.isEmpty
    }

    // MARK: Completion

    private func updateCompletion() {
        if let dismissed = dismissedFor, dismissed != text { dismissedFor = nil }
        guard dismissedFor == nil, let query = SlashCompletion.query(in: text) else { return hideCompletion() }
        let items = SlashCompletion.filter(slashCommands, skills: skills, query: query)
        guard !items.isEmpty else { return hideCompletion() }
        commandList.items = items
        commandList.isHidden = false
    }

    private func hideCompletion() {
        guard !commandList.isHidden else { return }
        commandList.isHidden = true
        commandList.items = []
    }

    private func complete(_ index: Int) {
        guard commandList.items.indices.contains(index) else { return }
        let name = commandList.items[index].name
        hideCompletion()
        text = "/" + name + " "
        dismissedFor = text
        focus()
    }

    /// True while the command list is showing (for tests and launch actions).
    var isCompleting: Bool { !commandList.isHidden }
}

final class ComposerTextView: NSTextView {
    var placeholder = ""

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard string.isEmpty, !placeholder.isEmpty else { return }
        let origin = NSPoint(x: textContainerInset.width + (textContainer?.lineFragmentPadding ?? Space.xs), y: textContainerInset.height)
        placeholder.draw(at: origin, withAttributes: [.font: font ?? NSFont.systemFont(ofSize: TextStyle.reading.size), .foregroundColor: Theme.hint])
    }
}

// MARK: - Pieces

/// A menu item that runs a closure.
private final class MenuChoice: NSObject {
    private let perform: () -> Void
    private init(_ perform: @escaping () -> Void) { self.perform = perform }
    @objc private func run(_ sender: Any?) { perform() }

    @discardableResult
    static func add(to menu: NSMenu, title: String, _ perform: @escaping () -> Void) -> NSMenuItem {
        let choice = MenuChoice(perform)
        let item = menu.addItem(withTitle: title, action: #selector(run(_:)), keyEquivalent: "")
        item.target = choice
        item.representedObject = choice
        return item
    }
}

/// One control in the row under the text: quiet muted text that lights up under the pointer, with a small chevron
/// when it opens a menu. `isOn` (Plan first) gives it the secondary fill; `isChosen` (a model picked for this
/// conversation rather than the default) the primary text colour.
final class ControlChip: NSButton {
    var isOn = false { didSet { setAccessibilityValue(isOn ? "On" : "Off"); needsDisplay = true } }
    var isChosen = false { didSet { needsDisplay = true } }
    override var title: String { didSet { invalidateIntrinsicContentSize(); needsDisplay = true } }
    private let symbol: NSImage?
    private let showsChevron: Bool
    private var hovering = false { didSet { if hovering != oldValue { needsDisplay = true } } }
    private static let font = Theme.font(TextStyle.callout, tabular: true)
    private static let chevron = NSImage(systemSymbolName: "chevron.down", accessibilityDescription: nil)?
        .withSymbolConfiguration(.init(pointSize: IconSize.small - 2, weight: .semibold))

    init(title: String, symbol: String? = nil, menu: Bool, target: AnyObject?, action: Selector?) {
        self.symbol = symbol.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil) }?
            .withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .regular))
        showsChevron = menu
        super.init(frame: .zero)
        self.title = title
        self.target = target
        self.action = action
        isBordered = false
        setButtonType(.momentaryPushIn)
        focusRingType = .none
        lineBreakMode = .byTruncatingTail
        if !menu { setAccessibilityValue("Off") }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private var textWidth: CGFloat { (title as NSString).size(withAttributes: [.font: Self.font]).width.rounded(.up) }
    private var leading: CGFloat { symbol.map { $0.size.width + Space.xs } ?? 0 }
    private var trailing: CGFloat { showsChevron ? (Self.chevron?.size.width ?? 0) + Space.xs : 0 }

    override var intrinsicContentSize: NSSize {
        NSSize(width: leading + textWidth + trailing + Space.s * 2, height: Metric.rowDense)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    override func draw(_ dirtyRect: NSRect) {
        if isOn || isHighlighted {
            (isHighlighted ? Theme.selection : Theme.control).setFill()
            NSBezierPath(roundedRect: bounds, xRadius: Radius.s, yRadius: Radius.s).fill()
        } else if hovering {
            Theme.hover.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: Radius.s, yRadius: Radius.s).fill()
        }
        let colour = isOn ? Theme.strong : (hovering || isChosen) ? Theme.text : Theme.muted
        var x = Space.s
        if let symbol {
            tinted(symbol, colour).draw(in: NSRect(x: x, y: (bounds.height - symbol.size.height) / 2, width: symbol.size.width, height: symbol.size.height))
            x += symbol.size.width + Space.xs
        }
        let room = bounds.width - x - trailing - Space.s
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = .byTruncatingTail
        let text = NSAttributedString(string: title, attributes: [.font: Self.font, .foregroundColor: colour, .paragraphStyle: paragraph])
        let height = text.size().height
        text.draw(with: NSRect(x: x, y: (bounds.height - height) / 2, width: max(room, 0), height: height), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        if showsChevron, let chevron = Self.chevron {
            let rect = NSRect(x: bounds.width - Space.s - chevron.size.width, y: (bounds.height - chevron.size.height) / 2, width: chevron.size.width, height: chevron.size.height)
            tinted(chevron, colour).draw(in: rect)
        }
    }

    private func tinted(_ image: NSImage, _ colour: NSColor) -> NSImage {
        NSImage(size: image.size, flipped: false) { frame in
            image.draw(in: frame)
            colour.set()
            frame.fill(using: .sourceAtop)
            return true
        }
    }
}

/// The chips, left to right, wrapping onto more lines when the box is narrow, so every chip stays readable: what is
/// sent is never hidden.
private final class ChipFlow: NSView {
    var chips: [NSView] = [] {
        didSet {
            oldValue.forEach { $0.removeFromSuperview() }
            chips.forEach(addSubview)
            invalidateIntrinsicContentSize()
            needsLayout = true
        }
    }
    private static let inset = Space.s
    private static let gap = Space.xs

    override var isFlipped: Bool { true }

    /// Where each chip goes at `width`, and the height that takes.
    private func arrange(width: CGFloat) -> (frames: [NSRect], height: CGFloat) {
        let room = max(width - Self.inset * 2, 0)
        var frames: [NSRect] = []
        var x = Self.inset, y = Self.inset
        for chip in chips {
            let size = NSSize(width: min(chip.fittingSize.width, room), height: Metric.rowDense)
            if x > Self.inset, x + size.width > Self.inset + room {
                x = Self.inset
                y += size.height + Self.gap
            }
            frames.append(NSRect(origin: NSPoint(x: x, y: y), size: size))
            x += size.width + Self.gap
        }
        return (frames, chips.isEmpty ? 0 : (frames.last?.maxY ?? 0))
    }

    override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: arrange(width: bounds.width).height)
    }

    override func layout() {
        super.layout()
        let layout = arrange(width: bounds.width)
        zip(chips, layout.frames).forEach { $0.frame = $1 }
        if frame.height != layout.height { invalidateIntrinsicContentSize() }
    }

    override func setFrameSize(_ newSize: NSSize) {
        let widthChanged = newSize.width != frame.width
        super.setFrameSize(newSize)
        if widthChanged { invalidateIntrinsicContentSize() }
    }
}

/// A chip above the text for something sent with the next message: a glyph, a short name and a remove button.
private final class AttachmentChip: NSView {
    private let remove: () -> Void

    init(_ chip: ComposerView.Chip, remove: @escaping () -> Void) {
        self.remove = remove
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = Radius.s
        layer?.backgroundColor = Theme.control.cgColor
        addTip(chip.help)

        let symbol: String
        switch chip.kind {
        case .file: symbol = "doc.text"
        case .page: symbol = "globe"
        case .quote: symbol = "text.quote"
        case .unpinned: symbol = "pin.slash"
        }
        let icon = NSImageView(image: NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .regular)) ?? NSImage())
        icon.contentTintColor = Theme.muted
        let label = NSTextField(labelWithString: chip.title)
        label.font = Theme.font(chip.kind == .file ? TextStyle.mono : TextStyle.callout)
        label.textColor = chip.kind == .unpinned ? Theme.muted : Theme.text
        // A path keeps its file name; a quote or a title keeps its start.
        label.lineBreakMode = chip.kind == .file || chip.kind == .unpinned ? .byTruncatingMiddle : .byTruncatingTail
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let close = NSButton(image: NSImage(systemSymbolName: "xmark", accessibilityDescription: "Remove")?
            .withSymbolConfiguration(.init(pointSize: IconSize.small - 2, weight: .semibold)) ?? NSImage(), target: self, action: #selector(removeChip(_:)))
        close.isBordered = false
        close.contentTintColor = Theme.muted
        close.setAccessibilityLabel("Remove \(chip.title)")
        close.toolTip = chip.kind == .unpinned ? "Don't mention it" : "Don't send this"

        let stack = NSStackView(views: [icon, label, close])
        stack.spacing = Space.xs
        stack.edgeInsets = NSEdgeInsets(top: 0, left: Space.s, bottom: 0, right: Space.xs)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            heightAnchor.constraint(equalToConstant: Metric.rowDense),
            label.widthAnchor.constraint(lessThanOrEqualToConstant: Metric.nameColumn),
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel(chip.help)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    @objc private func removeChip(_ sender: Any?) { remove() }
}

/// The list of slash commands under the cursor's line: name in the code font, a short description muted, the
/// selected row filled. Arrow keys move, Tab or Return completes, a click picks.
private final class CommandListView: NSView {
    var items: [SlashCompletion.Item] = [] {
        didSet {
            selected = 0
            rebuild()
        }
    }
    private(set) var selected = 0
    var onPick: ((Int) -> Void)?
    private let stack = NSStackView()
    private var rows: [CommandRow] = []

    override init(frame: NSRect) {
        super.init(frame: frame)
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 0
        stack.edgeInsets = NSEdgeInsets(top: Space.xs, left: Space.xs, bottom: Space.xs, right: Space.xs)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        let rule = FlatView(Theme.border)
        rule.translatesAutoresizingMaskIntoConstraints = false
        addSubview(rule)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            stack.bottomAnchor.constraint(equalTo: rule.topAnchor),
            rule.leadingAnchor.constraint(equalTo: leadingAnchor),
            rule.trailingAnchor.constraint(equalTo: trailingAnchor),
            rule.bottomAnchor.constraint(equalTo: bottomAnchor),
            rule.heightAnchor.constraint(equalToConstant: Stroke.hairline),
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.list)
        setAccessibilityLabel("Commands")
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func move(_ by: Int) {
        guard !items.isEmpty else { return }
        selected = (selected + by + items.count) % items.count
        rows.enumerated().forEach { $0.element.isSelected = $0.offset == selected }
    }

    private func rebuild() {
        rows = items.enumerated().map { index, item in
            let row = CommandRow(item) { [weak self] in self?.onPick?(index) }
            row.isSelected = index == selected
            return row
        }
        stack.setViews(rows, in: .top)
        for row in rows { row.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -Space.xs * 2).isActive = true }
    }
}

private final class CommandRow: NSView {
    var isSelected = false { didSet { layer?.backgroundColor = (isSelected ? Theme.selection : NSColor.clear).cgColor } }
    private let pick: () -> Void

    init(_ item: SlashCompletion.Item, pick: @escaping () -> Void) {
        self.pick = pick
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = Radius.s
        let name = NSTextField(labelWithString: "/" + item.name)
        name.font = Theme.font(TextStyle.code)
        name.textColor = Theme.text
        name.setContentCompressionResistancePriority(.required, for: .horizontal)
        let detail = NSTextField(labelWithString: item.detail ?? "")
        detail.font = Theme.font(TextStyle.callout)
        detail.textColor = Theme.muted
        detail.lineBreakMode = .byTruncatingTail
        detail.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let stack = NSStackView(views: [name, detail])
        stack.spacing = Space.m
        stack.edgeInsets = NSEdgeInsets(top: 0, left: Space.s, bottom: 0, right: Space.s)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor),
            heightAnchor.constraint(equalToConstant: Metric.rowDense),
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel("/" + item.name + (item.detail.map { ", " + $0 } ?? ""))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func mouseDown(with event: NSEvent) { pick() }
    override func accessibilityPerformPress() -> Bool { pick(); return true }
}
