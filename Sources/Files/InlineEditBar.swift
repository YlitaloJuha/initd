import AppKit
import SwiftUI

/// The bar Edit with Claude (⌘I) puts in the code just above the lines it edits: the instruction, then Glim writing
/// while the call runs, then the proposal's Accept, Reject and Retry. A follow-up typed into it refines the proposal.
/// Return sends, ⌘Return or Tab accepts, Esc rejects (or stops the call, or closes the bar).
final class InlineEditBar: NSView, NSTextFieldDelegate {
    enum State: Equatable {
        case asking
        case working(String)
        case proposed(summary: String)
        case failed(String)
    }

    var onSubmit: ((String) -> Void)?
    var onAccept: (() -> Void)?
    /// Esc, Reject, Stop or Close: whichever the state offers.
    var onEscape: (() -> Void)?
    var onRetry: (() -> Void)?
    /// The text view the bar sits in: ⌘Return there accepts too.
    weak var document: NSTextView?

    private(set) var state: State = .asking
    let input = FlatTextField(placeholder: "Describe the change, then press Return", style: TextStyle.body)
    private let mark = NSImageView()
    private let glim = NSHostingView(rootView: GlimActionView(action: .writing))
    private let status = NSTextField(labelWithString: "")
    private lazy var accept = FlatButton(title: "Accept", kind: .primary, size: .compact, target: self, action: #selector(acceptPressed))
    private lazy var reject = FlatButton(title: "Reject", kind: .ghost, size: .compact, target: self, action: #selector(escapePressed))
    private lazy var retry = FlatButton(title: "Retry", kind: .ghost, size: .compact, target: self, action: #selector(retryPressed))
    private lazy var stop = FlatButton(title: "Stop", kind: .ghost, size: .compact, target: self, action: #selector(escapePressed))
    private lazy var close = FlatButton(title: "Close", symbol: "xmark", kind: .ghost, size: .icon, target: self, action: #selector(escapePressed))
    private let acceptKeys = KbdView("⌘↩")
    private let escapeKeys = KbdView("esc")

    /// The bar's own height inside its zone, and the zone's.
    static let cardHeight = Metric.field + Space.s * 2
    static let zoneHeight = cardHeight + Space.xs * 2

    /// `inset`: where the code starts in the text view, so the bar lines up with it.
    init(inset: CGFloat) {
        super.init(frame: .zero)
        mark.image = NSImage(systemSymbolName: "sparkle", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .semibold))
        mark.contentTintColor = Theme.accent // Claude's
        glim.sizingOptions = [.intrinsicContentSize]
        for view in [mark, glim] as [NSView] {
            view.setContentHuggingPriority(.required, for: .horizontal)
            view.setContentCompressionResistancePriority(.required, for: .horizontal)
        }
        mark.translatesAutoresizingMaskIntoConstraints = false
        mark.widthAnchor.constraint(equalToConstant: IconSize.box).isActive = true
        status.font = Theme.font(TextStyle.callout, tabular: true)
        status.textColor = Theme.muted
        status.lineBreakMode = .byTruncatingTail
        // "+3 −2" is short and says what Accept does: the field gives way first.
        status.setContentCompressionResistancePriority(.defaultHigh + 10, for: .horizontal)
        input.field.delegate = self
        input.field.setAccessibilityLabel("Instruction for Claude")
        input.setContentHuggingPriority(.defaultLow, for: .horizontal)
        input.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        accept.setAccessibilityLabel("Accept edit")
        reject.setAccessibilityLabel("Reject edit")
        retry.setAccessibilityLabel("Retry edit")
        stop.setAccessibilityLabel("Stop edit")
        close.setAccessibilityLabel("Close edit")
        accept.toolTip = "Puts the proposed lines in the file, unsaved (⌘Return or Tab)"
        reject.toolTip = "Leaves the lines as they are (Esc)"
        retry.toolTip = "Asks Claude again"

        let stack = NSStackView(views: [mark, glim, input, status, retry, reject, escapeKeys, stop, accept, acceptKeys, close])
        stack.orientation = .horizontal
        stack.alignment = .centerY
        stack.spacing = Space.s
        stack.setCustomSpacing(Space.xs, after: reject)
        stack.setCustomSpacing(Space.xs, after: accept)
        stack.translatesAutoresizingMaskIntoConstraints = false
        // Buttons and hints never squeeze (their titles would run over each other); in a narrow editor `fitToWidth`
        // leaves out what is least needed instead.
        for view in [retry, reject, escapeKeys, stop, accept, acceptKeys, close] as [NSView] {
            view.setContentCompressionResistancePriority(.required, for: .horizontal)
        }
        self.stack = stack
        let card = InlineEditCard()
        card.translatesAutoresizingMaskIntoConstraints = false
        addSubview(card)
        card.addSubview(stack)
        NSLayoutConstraint.activate([
            card.leadingAnchor.constraint(equalTo: leadingAnchor, constant: inset),
            card.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Space.xl),
            card.centerYAnchor.constraint(equalTo: centerYAnchor),
            card.heightAnchor.constraint(equalToConstant: Self.cardHeight),
            stack.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: Space.m),
            stack.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -Space.s),
            stack.centerYAnchor.constraint(equalTo: card.centerYAnchor),
        ])
        // The field keeps room to type in; below the buttons, so a very narrow bar squeezes it rather than them.
        let fieldRoom = input.widthAnchor.constraint(greaterThanOrEqualToConstant: Self.fieldRoom)
        fieldRoom.priority = .defaultHigh
        fieldRoom.isActive = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel("Edit with Claude")
        set(.asking)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    func set(_ state: State) {
        self.state = state
        let working: Bool, proposed: Bool, failed: Bool
        switch state {
        case .asking: (working, proposed, failed) = (false, false, false)
        case .working: (working, proposed, failed) = (true, false, false)
        case .proposed: (working, proposed, failed) = (false, true, false)
        case .failed: (working, proposed, failed) = (false, false, true)
        }
        mark.isHidden = working
        glim.isHidden = !working
        input.field.isEnabled = !working
        accept.isHidden = !proposed
        acceptKeys.isHidden = !proposed
        reject.isHidden = !proposed
        escapeKeys.isHidden = !proposed
        retry.isHidden = !(proposed || failed)
        stop.isHidden = !working
        close.isHidden = proposed || working
        status.textColor = failed ? Theme.removed : Theme.muted
        switch state {
        case .asking:
            status.stringValue = ""
            placeholder("Describe the change, then press Return")
        case .working(let instruction):
            input.field.stringValue = instruction
            status.stringValue = "Writing…"
        case .proposed(let summary):
            input.field.stringValue = ""
            status.stringValue = summary
            placeholder("Ask for changes")
        case .failed(let reason):
            status.stringValue = reason
        }
        status.isHidden = status.stringValue.isEmpty
        wanted = [escapeKeys: !escapeKeys.isHidden, acceptKeys: !acceptKeys.isHidden, retry: !retry.isHidden, status: !status.isHidden]
        fitToWidth()
        setAccessibilityValue(status.stringValue)
    }

    // MARK: Narrow editors

    private weak var stack: NSStackView?
    /// What the state shows of the pieces that may step out for room.
    private var wanted: [NSView: Bool] = [:]
    private static let fieldRoom = Metric.emptyStateWidth / 3

    override func layout() {
        super.layout()
        fitToWidth()
    }

    /// In a narrow editor (a split group) the least needed pieces step out, in this order, until the rest fits beside
    /// a field still wide enough to type in: the keycap hints, then Retry, then the "+3 −2" count. Accept and Reject
    /// always stay.
    private func fitToWidth() {
        // The card is pinned to the bar's edges, so its width is the room whatever the pieces measure.
        guard let stack, let card = stack.superview, card.bounds.width > 0 else { return }
        let order: [NSView] = [escapeKeys, acceptKeys, retry, status]
        for view in order { view.isHidden = !(wanted[view] ?? !view.isHidden) }
        let room = card.bounds.width - Space.m - Space.s
        func needed() -> CGFloat {
            let shown = stack.arrangedSubviews.filter { !$0.isHidden && $0 !== input }
            return shown.reduce(Self.fieldRoom) { $0 + $1.fittingSize.width } + stack.spacing * CGFloat(shown.count)
        }
        for view in order where needed() > room && !view.isHidden { view.isHidden = true }
    }

    private func placeholder(_ text: String) {
        input.field.placeholderAttributedString = NSAttributedString(string: text, attributes: [.font: Theme.font(TextStyle.body), .foregroundColor: Theme.faint])
    }

    /// The keyboard into the field, without the code scrolling sideways to show it.
    func focus() {
        guard let document else {
            window?.makeFirstResponder(input.field)
            return
        }
        document.keepingSidewaysPlace { _ = window?.makeFirstResponder(input.field) }
    }

    /// True while the keyboard is in the bar's field.
    var hasFocus: Bool {
        guard let editor = window?.firstResponder as? NSTextView else { return false }
        return editor.delegate === input.field
    }

    // MARK: Keys

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)):
            let text = input.field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            if !text.isEmpty { onSubmit?(text) } else if case .proposed = state { onAccept?() }
            return true
        case #selector(NSResponder.insertTab(_:)):
            guard case .proposed = state else { return false }
            onAccept?()
            return true
        case #selector(NSResponder.cancelOperation(_:)), #selector(NSTextView.complete(_:)):
            onEscape?()
            return true
        default:
            return false
        }
    }

    /// ⌘Return accepts while the keyboard is in the bar or in the code it edits.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let returnKeys: Set<UInt16> = [36, 76] // Return, keypad Enter
        guard returnKeys.contains(event.keyCode), event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command,
              case .proposed = state, hasFocus || (document != nil && window?.firstResponder === document) else {
            return super.performKeyEquivalent(with: event)
        }
        onAccept?()
        return true
    }

    @objc private func acceptPressed() { onAccept?() }
    @objc private func escapePressed() { onEscape?() }
    @objc private func retryPressed() { onRetry?() }
}

/// The bar's card: the raised fill, with Claude's accent as its outline.
private final class InlineEditCard: NSView {
    override func draw(_ dirtyRect: NSRect) {
        let inset = Stroke.hairline / 2
        let shape = NSBezierPath(roundedRect: bounds.insetBy(dx: inset, dy: inset), xRadius: Radius.l, yRadius: Radius.l)
        Theme.raised.setFill()
        shape.fill()
        Theme.accentBorder.setStroke()
        shape.lineWidth = Stroke.hairline
        shape.stroke()
    }
}
