import AppKit

/// The 22 pt row under the tabs: repo › folder › file, then the heading you are reading in a markdown file, and
/// on the right what the file is ("412 lines", "1280 × 800 · 240 KB") and its git letter. A click on a segment
/// lists that folder's files; a click on a heading lists the document's headings.
final class BreadcrumbBar: NSView {
    /// A segment was clicked: its index, and the view to hang a menu from.
    var onCrumb: ((Int, NSView) -> Void)?
    /// A heading was clicked.
    var onHeading: ((NSView) -> Void)?

    private let stack = NSStackView()
    private let summary = NSTextField(labelWithString: "")
    private let letter = NSTextField(labelWithString: "")
    private var shown: (crumbs: [Crumb], headings: [String])?

    init() {
        super.init(frame: .zero)
        stack.orientation = .horizontal
        stack.spacing = Space.xs
        stack.alignment = .centerY
        stack.setClippingResistancePriority(.defaultLow, for: .horizontal)
        stack.setHuggingPriority(.defaultLow, for: .horizontal)
        summary.font = Theme.font(TextStyle.caption, tabular: true)
        summary.textColor = Theme.muted
        summary.setContentCompressionResistancePriority(.defaultHigh, for: .horizontal)
        letter.font = Theme.font(TextStyle.monoStrong)
        letter.setContentCompressionResistancePriority(.required, for: .horizontal)
        for v in [stack, summary, letter] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            addSubview(v)
        }
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Metric.sidebarInset),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: summary.leadingAnchor, constant: -Space.l),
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
    }

    /// `headings` is the heading path at the top of a markdown document, outermost first.
    func update(crumbs: [Crumb], headings: [String], summary text: String?, gitLetter: String?) {
        summary.stringValue = text ?? ""
        letter.stringValue = gitLetter ?? ""
        letter.textColor = gitLetter.map(Self.colour) ?? Theme.muted
        letter.toolTip = gitLetter.map(Self.meaning)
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
            stack.addArrangedSubview(Self.separator())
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
        case "D": return Theme.removed
        default: return Theme.modified
        }
    }

    private static func meaning(_ letter: String) -> String {
        switch letter {
        case "U": return "Untracked: new since the last commit"
        case "A": return "Added"
        case "D": return "Deleted"
        case "R": return "Renamed"
        default: return "Modified since the last commit"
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
