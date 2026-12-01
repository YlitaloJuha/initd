import AppKit

/// The 22 pt row under the tabs: repo › folder › file, then the heading you are reading in a markdown file, and
/// on the right what the file is ("412 lines", "1280 × 800 · 240 KB") and its git letter. A click on a segment
/// lists that folder's files; a click on a heading lists the document's headings.
final class BreadcrumbBar: NSView {
    /// A segment was clicked: its index, and the view to hang a menu from.
    var onCrumb: ((Int, NSView) -> Void)?
    /// A heading was clicked.
    var onHeading: ((NSView) -> Void)?
    /// "Preview" or "Source" was chosen for a markdown file.
    var onMarkdownMode: ((MarkdownMode) -> Void)?
    /// "Wrap" was pressed: the same as View ▸ Word Wrap.
    var onToggleWrap: (() -> Void)?
    /// A review scope was chosen.
    var onReviewScope: ((ReviewScope) -> Void)?
    /// A diff's previous or next change (true is next).
    var onChange: ((Bool) -> Void)?
    /// A diff's folds all opened (true) or folded again.
    var onUnfoldAll: ((Bool) -> Void)?

    /// A diff's own toolbar, on the left: previous and next change, where it is, its folds and Wrap.
    struct DiffTools: Equatable {
        /// "2 of 5 changes", "5 changes".
        var position: String
        var canPrevious: Bool
        var canNext: Bool
        /// Nil when nothing is folded away; else whether every fold is open.
        var allUnfolded: Bool?
        var wraps: Bool
    }

    /// The switches on the right: what the document in front offers.
    struct Controls: Equatable {
        /// The diff's toolbar; nil hides it. A diff's Wrap is in it rather than on the right.
        var diff: DiffTools?
        /// Preview | Source, for markdown files; nil hides it.
        var markdownMode: MarkdownMode?
        /// Word wrap, for code; nil hides it.
        var wraps: Bool?
        /// This turn | Uncommitted | Branch, for the review; nil hides it.
        var reviewScope: ReviewScope?
        /// False when the review was opened without a turn: "This turn" is left out.
        var turnAvailable = false
    }

    private let stack = NSStackView()
    private let tools = NSStackView()
    /// From the diff's buttons to the path: wider while there are buttons, with a hairline between (`draw`), so the
    /// buttons and the path read as two things.
    private lazy var stackGap = stack.leadingAnchor.constraint(equalTo: tools.trailingAnchor, constant: Metric.sidebarInset - Space.xs)
    private let controls = NSStackView()
    private let summary = NSTextField(labelWithString: "")
    private let letter = NSTextField(labelWithString: "")
    private var shown: (crumbs: [Crumb], headings: [String])?
    private var shownControls: Controls?
    private var noteWork: DispatchWorkItem?

    init() {
        super.init(frame: .zero)
        stack.orientation = .horizontal
        stack.spacing = Space.xs
        stack.alignment = .centerY
        stack.setClippingResistancePriority(.defaultLow, for: .horizontal)
        stack.setHuggingPriority(.defaultLow, for: .horizontal)
        controls.orientation = .horizontal
        controls.spacing = Space.s
        controls.alignment = .centerY
        controls.setContentCompressionResistancePriority(.required, for: .horizontal)
        tools.orientation = .horizontal
        tools.spacing = Space.xs
        tools.alignment = .centerY
        tools.setContentCompressionResistancePriority(.required, for: .horizontal)
        summary.font = Theme.font(TextStyle.caption, tabular: true)
        summary.textColor = Theme.muted
        summary.setContentCompressionResistancePriority(.defaultHigh, for: .horizontal)
        letter.font = Theme.font(TextStyle.monoStrong)
        letter.setContentCompressionResistancePriority(.required, for: .horizontal)
        for v in [tools, stack, controls, summary, letter] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            addSubview(v)
        }
        NSLayoutConstraint.activate([
            // The diff's buttons sit in from the edge by half a button, so their hover fill lines up with the text.
            tools.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Space.xs),
            tools.centerYAnchor.constraint(equalTo: centerYAnchor),
            stackGap,
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: controls.leadingAnchor, constant: -Space.l),
            controls.centerYAnchor.constraint(equalTo: centerYAnchor),
            controls.trailingAnchor.constraint(equalTo: summary.leadingAnchor, constant: -Space.l),
            summary.centerYAnchor.constraint(equalTo: centerYAnchor),
            summary.trailingAnchor.constraint(equalTo: letter.leadingAnchor, constant: -Space.s),
            letter.centerYAnchor.constraint(equalTo: centerYAnchor),
            letter.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Metric.sidebarInset),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var intrinsicContentSize: NSSize { NSSize(width: NSView.noIntrinsicMetric, height: Metric.breadcrumb) }

    override func draw(_ dirtyRect: NSRect) {
        Theme.background.setFill()
        bounds.fill()
        // The hairline between a diff's buttons and the path, when both show.
        if !tools.arrangedSubviews.isEmpty, stack.alphaValue > 0, !stack.arrangedSubviews.isEmpty {
            let x = ((tools.frame.maxX + stack.frame.minX) / 2).rounded(.down) + 0.5
            Theme.border.setFill()
            NSRect(x: x - 0.5, y: Space.xs, width: Stroke.hairline, height: bounds.height - Space.xs * 2).fill()
        }
    }

    /// In a narrow editor (a split group, a diff with its own buttons) the switches and counts can take the whole row.
    /// The path then steps out rather than being drawn over them; it comes back as soon as there is room. Alpha, not
    /// `isHidden`, so showing it again doesn't lay the row out again.
    override func layout() {
        super.layout()
        let end = (controls.frame.width > 0 ? controls.frame.minX : summary.frame.minX) - Space.l
        let fits = stack.frame.maxX <= end + 0.5 && stack.frame.width >= Metric.breadcrumbMinimum
        stack.alphaValue = fits ? 1 : 0
        stack.setAccessibilityElement(fits)
    }

    /// Shows the switches the document offers.
    func update(controls next: Controls) {
        guard next != shownControls else { return }
        shownControls = next
        controls.arrangedSubviews.forEach { $0.removeFromSuperview() }
        tools.arrangedSubviews.forEach { $0.removeFromSuperview() }
        if let diff = next.diff { addDiffTools(diff) }
        stackGap.constant = next.diff == nil ? Metric.sidebarInset - Space.xs : Space.l * 2
        needsDisplay = true
        if let scope = next.reviewScope {
            for option in ReviewScope.allCases where option != .turn || next.turnAvailable {
                let button = TextToggle(title: option.title, on: scope == option)
                button.toolTip = switch option {
                case .turn: "What the latest turn changed, from before it to after it"
                case .uncommitted: "Everything not yet committed, against the last commit"
                case .branch: "Everything on this branch since it left its base branch"
                }
                button.setAccessibilityLabel(option.title)
                button.setAccessibilityValue(scope == option ? "selected" : "not selected")
                button.onPress = { [weak self] in self?.onReviewScope?(option) }
                controls.addArrangedSubview(button)
            }
        }
        if let mode = next.markdownMode {
            for option in [MarkdownMode.preview, .source] {
                let title = option == .preview ? "Preview" : "Source"
                let button = TextToggle(title: title, on: mode == option)
                button.toolTip = option == .preview ? "Show the file rendered" : "Show the file's markdown, with line numbers"
                button.setAccessibilityLabel(title)
                button.setAccessibilityValue(mode == option ? "selected" : "not selected")
                button.onPress = { [weak self] in self?.onMarkdownMode?(option) }
                controls.addArrangedSubview(button)
            }
        }
        if let wraps = next.wraps {
            let button = TextToggle(title: "Wrap", on: wraps)
            button.toolTip = wraps ? "Long lines wrap. Let them run on (⌥Z)" : "Long lines run on. Wrap them at the edge (⌥Z)"
            button.setAccessibilityLabel("Word wrap")
            button.setAccessibilityValue(wraps ? "on" : "off")
            button.onPress = { [weak self] in self?.onToggleWrap?() }
            controls.addArrangedSubview(button)
        }
    }

    /// ↑ ↓, "2 of 5 changes", Expand all and Wrap: JetBrains' diff toolbar, kept to what a read-only diff needs.
    private func addDiffTools(_ diff: DiffTools) {
        let previous = FlatButton(title: "Previous change", symbol: "arrow.up", kind: .ghost, size: .icon, target: self, action: #selector(previousChange))
        previous.isEnabled = diff.canPrevious
        previous.addTip("Previous change", action: #selector(MainWindowController.previousChange(_:)))
        let next = FlatButton(title: "Next change", symbol: "arrow.down", kind: .ghost, size: .icon, target: self, action: #selector(nextChange))
        next.isEnabled = diff.canNext
        next.addTip("Next change", action: #selector(MainWindowController.nextChange(_:)))
        let position = NSTextField(labelWithString: diff.position)
        position.font = Theme.font(TextStyle.caption, tabular: true)
        position.textColor = Theme.muted
        position.setAccessibilityLabel("Changes: \(diff.position)")
        for view in [previous, next, position] as [NSView] { tools.addArrangedSubview(view) }
        tools.setCustomSpacing(Space.s, after: next)
        tools.setCustomSpacing(Space.l, after: position)
        if let all = diff.allUnfolded {
            let button = TextToggle(title: "Expand all", on: all)
            button.toolTip = all ? "Every unchanged line shows. Fold the long runs again" : "Show the unchanged lines that are folded away"
            button.setAccessibilityLabel("Expand all")
            button.setAccessibilityValue(all ? "on" : "off")
            button.onPress = { [weak self] in self?.onUnfoldAll?(!all) }
            tools.addArrangedSubview(button)
            tools.setCustomSpacing(Space.m, after: button)
        }
        let wrap = TextToggle(title: "Wrap", on: diff.wraps)
        wrap.toolTip = diff.wraps ? "Long lines wrap. Let them run on (⌥Z)" : "Long lines run on. Wrap them at the edge (⌥Z)"
        wrap.setAccessibilityLabel("Word wrap")
        wrap.setAccessibilityValue(diff.wraps ? "on" : "off")
        wrap.onPress = { [weak self] in self?.onToggleWrap?() }
        tools.addArrangedSubview(wrap)
    }

    @objc private func previousChange() { onChange?(false) }
    @objc private func nextChange() { onChange?(true) }

    /// A short note in place of the summary for a few seconds ("Link target not found: docs/x.md").
    func showNote(_ text: String) {
        noteWork?.cancel()
        summary.stringValue = text
        summary.textColor = Theme.muted
        summary.addTip(text)
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.noteWork = nil
            self.showSummary()
        }
        noteWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.noteHold, execute: work)
    }

    /// Long enough to read a short note once.
    private static let noteHold: TimeInterval = 4

    /// What the summary says when no note is showing.
    private var summaryValue: (text: String, warning: Bool, help: String?) = ("", false, nil)

    private func showSummary() {
        guard noteWork == nil else { return } // a note keeps its few seconds; the summary comes back after
        summary.stringValue = summaryValue.text
        summary.textColor = summaryValue.warning ? Theme.modified : Theme.muted
        // "+3 −1" says its lines in words; anything else keeps its own help, or itself.
        summary.addTip(summaryValue.help.map { TipDetail(text: $0) } ?? TipText.summary(summaryValue.text))
    }

    /// `headings` is the heading path at the top of a markdown document, outermost first. `warning` shows the
    /// summary in the modified colour (an instruction file over its length); `help` is its tooltip.
    func update(crumbs: [Crumb], headings: [String], summary text: String?, gitLetter: String?, warning: Bool = false, help: String? = nil) {
        summaryValue = (text ?? "", warning, help)
        showSummary()
        letter.stringValue = gitLetter ?? ""
        letter.textColor = gitLetter.map(Self.colour) ?? Theme.muted
        letter.addTip(gitLetter.map { TipText.fileStatus($0) } ?? TipDetail(""))
        if let shown, shown.crumbs == crumbs, shown.headings == headings { return }
        shown = (crumbs, headings)
        stack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        let last = crumbs.count + headings.count - 1
        for (index, crumb) in crumbs.enumerated() {
            if index > 0 { stack.addArrangedSubview(Self.separator()) }
            let button = CrumbButton(title: crumb.title, symbol: crumb.isFile ? "doc" : nil, current: index == last)
            button.setAccessibilityLabel(crumb.isFile ? "\(crumb.title), show files beside it" : "\(crumb.title), show its files")
            button.onPress = { [weak self, weak button] in
                guard let self, let button else { return }
                self.onCrumb?(index, button)
            }
            stack.addArrangedSubview(button)
        }
        for (offset, heading) in headings.enumerated() {
            if !crumbs.isEmpty || offset > 0 { stack.addArrangedSubview(Self.separator()) }
            let button = CrumbButton(title: heading, symbol: "number", current: crumbs.count + offset == last)
            button.setAccessibilityLabel("\(heading), show the headings")
            button.onPress = { [weak self, weak button] in
                guard let self, let button else { return }
                self.onHeading?(button)
            }
            stack.addArrangedSubview(button)
        }
    }

    private static func separator() -> NSView {
        let chevron = NSImageView(image: NSImage(systemSymbolName: "chevron.right", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .regular)) ?? NSImage())
        chevron.contentTintColor = Theme.faint
        chevron.setContentCompressionResistancePriority(.required, for: .horizontal)
        chevron.setAccessibilityElement(false)
        return chevron
    }

    private static func colour(_ letter: String) -> NSColor {
        switch letter {
        case "U", "A": return Theme.added
        case "D", "!": return Theme.removed // `!`: a merge conflict
        default: return Theme.modified
        }
    }
}

/// One breadcrumb segment: `callout` text in `muted`, the last one in `text`, `text` under the pointer.
private final class CrumbButton: NSButton {
    var onPress: (() -> Void)?
    private let current: Bool
    private let symbol: String?
    private var hovering = false { didSet { refresh() } }

    init(title: String, symbol: String?, current: Bool) {
        self.current = current
        self.symbol = symbol
        super.init(frame: .zero)
        self.title = title
        isBordered = false
        focusRingType = .none
        setButtonType(.momentaryChange)
        imagePosition = symbol == nil ? .noImage : .imageLeading
        imageHugsTitle = true
        (cell as? NSButtonCell)?.lineBreakMode = .byTruncatingTail
        target = self
        action = #selector(pressed)
        setContentCompressionResistancePriority(current ? .defaultHigh : .defaultLow, for: .horizontal)
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private func refresh() {
        let colour = current || hovering ? Theme.text : Theme.muted
        attributedTitle = NSAttributedString(string: title, attributes: [.font: Theme.font(TextStyle.callout), .foregroundColor: colour])
        if let symbol, let glyph = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: IconSize.status, weight: .regular)) {
            image = glyph
            contentTintColor = Theme.muted
        }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    @objc private func pressed() { onPress?() }
}

/// A switch in the breadcrumb as a word on a small pill, so it reads as a button of its own: filled with `control`
/// when on, `hover` under the pointer, bare when off; `text` when on or pointed at, `muted` otherwise.
private final class TextToggle: NSButton {
    var onPress: (() -> Void)?
    private let on: Bool
    private var hovering = false { didSet { refresh() } }

    init(title: String, on: Bool) {
        self.on = on
        super.init(frame: .zero)
        self.title = title
        isBordered = false
        focusRingType = .none
        setButtonType(.momentaryChange)
        target = self
        action = #selector(pressed)
        setContentCompressionResistancePriority(.required, for: .horizontal)
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private func refresh() {
        let colour = on || hovering ? Theme.text : Theme.muted
        attributedTitle = NSAttributedString(string: title, attributes: [.font: Theme.font(TextStyle.callout), .foregroundColor: colour])
        invalidateIntrinsicContentSize()
        needsDisplay = true
    }

    override var intrinsicContentSize: NSSize {
        let text = attributedTitle.size()
        return NSSize(width: ceil(text.width) + Space.s * 2, height: Metric.breadcrumb - Space.xs)
    }

    override func draw(_ dirtyRect: NSRect) {
        if on || hovering {
            (on ? Theme.control : Theme.hover).setFill()
            NSBezierPath(roundedRect: bounds, xRadius: Radius.s, yRadius: Radius.s).fill()
        }
        let text = attributedTitle.size()
        attributedTitle.draw(at: NSPoint(x: (bounds.width - text.width) / 2, y: (bounds.height - text.height) / 2))
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    @objc private func pressed() { onPress?() }
}
