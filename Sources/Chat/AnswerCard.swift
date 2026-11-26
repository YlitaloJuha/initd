import AppKit

/// What the user did on a card above the composer. The conversation turns it into a reply to the CLI.
enum CardAction {
    /// Allow the tool; `rules` are the CLI's suggested rules the user accepted ("Allow similar").
    case allow(rules: [JSONValue])
    /// Deny, with what the user typed as the reason (may be empty).
    case deny(reason: String)
    case answer([QuestionAnswer])
    case skipQuestion
    case approvePlan
    case keepPlanning(feedback: String)
}

/// The "needs your answer" slot above the composer: a permission card, a question card or a plan card, or nothing.
/// It keeps the card it shows while the same request is pending, so a refresh never loses a half-typed answer.
final class AnswerCard: NSView {
    var onAction: ((CardAction) -> Void)?
    private var shown: (id: String, view: NSView)?

    init() {
        super.init(frame: .zero)
        isHidden = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    /// `root` is the conversation's repo folder, for showing paths relative to it.
    func show(_ pending: PendingAnswer?, root: String? = nil) {
        guard let pending else {
            shown?.view.removeFromSuperview()
            shown = nil
            isHidden = true
            return
        }
        if shown?.id == pending.request.requestID { return }
        shown?.view.removeFromSuperview()
        let act: (CardAction) -> Void = { [weak self] in self?.onAction?($0) }
        let card: NSView
        switch pending.kind {
        case .permission: card = PermissionCard(pending.request, root: root, act: act)
        case .question(let questions): card = QuestionCard(questions, act: act)
        case .plan(let plan): card = PlanCard(plan, act: act)
        }
        card.translatesAutoresizingMaskIntoConstraints = false
        addSubview(card)
        NSLayoutConstraint.activate([
            card.topAnchor.constraint(equalTo: topAnchor),
            card.bottomAnchor.constraint(equalTo: bottomAnchor),
            card.leadingAnchor.constraint(equalTo: leadingAnchor),
            card.trailingAnchor.constraint(equalTo: trailingAnchor),
        ])
        shown = (pending.request.requestID, card)
        isHidden = false
    }
}

// MARK: - Building blocks shared by the cards

/// A card for a moment that needs the user: the accent wash with its border, large corners, 12 x 16 padding,
/// and a column of rows. Orange here is deliberate: this is the "needs you" moment.
/// `quiet` draws the same card on `raised` with a neutral border and glyph, for a suggestion that Claude is not
/// waiting on (the model watcher's card): only its main button keeps the accent.
class NeedsYouCard: NSView {
    let column = NSStackView()
    let quiet: Bool

    init(quiet: Bool = false) {
        self.quiet = quiet
        super.init(frame: .zero)
        column.orientation = .vertical
        column.alignment = .leading
        column.spacing = Space.m
        column.translatesAutoresizingMaskIntoConstraints = false
        addSubview(column)
        NSLayoutConstraint.activate([
            column.topAnchor.constraint(equalTo: topAnchor, constant: Space.l),
            column.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -Space.l),
            column.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Space.xl),
            column.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Space.xl),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func draw(_ dirtyRect: NSRect) {
        let inset = Stroke.hairline / 2
        let shape = NSBezierPath(roundedRect: bounds.insetBy(dx: inset, dy: inset), xRadius: Radius.l, yRadius: Radius.l)
        (quiet ? Theme.raised : Theme.accentWash).setFill()
        shape.fill()
        shape.lineWidth = Stroke.hairline
        (quiet ? Theme.border : Theme.accentBorder).setStroke()
        shape.stroke()
    }

    /// Adds a row that takes the column's full width (text that wraps, fields, button rows).
    func addFull(_ view: NSView, after spacing: CGFloat? = nil) {
        column.addArrangedSubview(view)
        view.widthAnchor.constraint(equalTo: column.widthAnchor).isActive = true
        if let spacing, let previous = column.arrangedSubviews.dropLast().last { column.setCustomSpacing(spacing, after: previous) }
    }

    /// The first row: the accent glyph and a title that wraps, with an optional view at the end (a tag).
    func addTitle(_ title: String, symbol: String, trailing: NSView? = nil) {
        let glyph = NSImageView(image: NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: IconSize.glyph, weight: .regular)) ?? NSImage())
        glyph.contentTintColor = quiet ? Theme.muted : Theme.accent
        glyph.setContentHuggingPriority(.required, for: .horizontal)
        glyph.setContentCompressionResistancePriority(.required, for: .horizontal)
        let label = WrappingLabel.make(title, TextStyle.body.weight(.semibold), Theme.strong)
        // Glyph and tag are one title line tall and sit at the top, level with the title's first line.
        glyph.heightAnchor.constraint(equalToConstant: TextStyle.body.lineHeight).isActive = true
        trailing?.heightAnchor.constraint(equalToConstant: TextStyle.body.lineHeight).isActive = true
        let row = NSStackView(views: [glyph, label] + (trailing.map { [$0] } ?? []))
        row.orientation = .horizontal
        row.alignment = .top
        // Fill, not gravity areas: the title takes all the room the glyph and the tag leave, then wraps.
        row.distribution = .fill
        row.spacing = Space.m
        trailing?.setContentCompressionResistancePriority(.required, for: .horizontal)
        trailing?.setContentHuggingPriority(.required, for: .horizontal)
        addFull(row)
        row.setAccessibilityElement(false)
    }
}

/// A label that wraps to its width inside Auto Layout: it reports the height for the width it was given.
/// The width comes from constraints; the height is measured here for exactly that width, so a label never keeps a
/// height from an earlier, different width (which clips its last line).
final class WrappingLabel: NSTextField {
    private var lineHeight: CGFloat = 0

    static func make(_ text: String, _ style: TextSpec, _ color: NSColor, maxLines: Int = 0) -> WrappingLabel {
        let label = WrappingLabel(wrappingLabelWithString: "")
        label.attributedStringValue = NSAttributedString(string: text, attributes: Theme.attributes(style, color: color))
        label.lineHeight = style.lineHeight
        label.maximumNumberOfLines = maxLines
        label.cell?.truncatesLastVisibleLine = maxLines > 0
        label.isSelectable = false
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        label.setContentHuggingPriority(.defaultLow, for: .horizontal)
        return label
    }

    override var attributedStringValue: NSAttributedString {
        didSet { invalidateIntrinsicContentSize() }
    }

    override var intrinsicContentSize: NSSize {
        guard bounds.width > 0, let cell else { return super.intrinsicContentSize }
        var height = cell.cellSize(forBounds: NSRect(x: 0, y: 0, width: bounds.width, height: .greatestFiniteMagnitude)).height
        if maximumNumberOfLines > 0, lineHeight > 0 { height = min(height, lineHeight * CGFloat(maximumNumberOfLines) + Space.xs) }
        return NSSize(width: NSView.noIntrinsicMetric, height: height.rounded(.up))
    }

    override func setFrameSize(_ size: NSSize) {
        let changed = abs(frame.width - size.width) > 0.5
        super.setFrameSize(size)
        if changed { invalidateIntrinsicContentSize() }
    }
}

/// Buttons in a row aligned to the trailing edge that wrap onto another row when the card is too narrow,
/// so a button is never clipped in a 360 pt pane.
final class ButtonFlow: NSView {
    private var items: [NSView] = []
    private var lastHeight: CGFloat = 0

    override var isFlipped: Bool { true }

    func set(_ views: [NSView]) {
        items.forEach { $0.removeFromSuperview() }
        items = views
        views.forEach(addSubview)
        changed()
    }

    /// Call after showing or hiding a button.
    func changed() {
        invalidateIntrinsicContentSize()
        needsLayout = true
    }

    private func rows(for width: CGFloat) -> [[NSView]] {
        var rows: [[NSView]] = [[]]
        var used: CGFloat = 0
        for view in items where !view.isHidden {
            let w = view.intrinsicContentSize.width
            if !rows[rows.count - 1].isEmpty, used + Space.m + w > width {
                rows.append([])
                used = 0
            }
            used += (rows[rows.count - 1].isEmpty ? 0 : Space.m) + w
            rows[rows.count - 1].append(view)
        }
        return rows.filter { !$0.isEmpty }
    }

    private func height(of rows: [[NSView]]) -> CGFloat {
        rows.reduce(0) { $0 + ($1.map(\.intrinsicContentSize.height).max() ?? 0) } + CGFloat(max(0, rows.count - 1)) * Space.m
    }

    override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: height(of: rows(for: bounds.width > 0 ? bounds.width : .greatestFiniteMagnitude)))
    }

    override func layout() {
        super.layout()
        let rows = rows(for: bounds.width)
        var y: CGFloat = 0
        for row in rows {
            let rowHeight = row.map(\.intrinsicContentSize.height).max() ?? 0
            var x = bounds.width
            for view in row.reversed() {
                let size = view.intrinsicContentSize
                x -= size.width
                view.frame = NSRect(x: x, y: y + (rowHeight - size.height) / 2, width: size.width, height: size.height)
                x -= Space.m
            }
            y += rowHeight + Space.m
        }
        let total = height(of: rows)
        if total != lastHeight {
            lastHeight = total
            invalidateIntrinsicContentSize()
        }
    }
}

/// A flat button for a card. The primary one carries its shortcut in the title; VoiceOver and `press.swift`
/// see the plain name.
func cardButton(_ title: String, shortcut: String? = nil, kind: FlatButtonStyle.Kind = .secondary, target: AnyObject, action: Selector) -> FlatButton {
    let button = FlatButton(title: shortcut.map { "\(title)  \($0)" } ?? title, kind: kind, target: target, action: action)
    button.setAccessibilityLabel(title)
    return button
}

/// A one-line reply field with its send button, shown under a card when the user wants to say something back
/// (why they denied, what to change in a plan). Return sends.
final class ReplyRow: NSStackView, NSTextFieldDelegate {
    let field: FlatTextField
    private let onSend: (String) -> Void

    init(placeholder: String, button: String, onSend: @escaping (String) -> Void) {
        field = FlatTextField(placeholder: placeholder)
        self.onSend = onSend
        super.init(frame: .zero)
        field.field.setAccessibilityLabel(placeholder)
        field.field.target = self
        field.field.action = #selector(send(_:))
        let send = FlatButton(title: button, kind: .secondary, size: .regular, target: self, action: #selector(send(_:)))
        send.setContentCompressionResistancePriority(.required, for: .horizontal)
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        setViews([field, send], in: .leading)
        orientation = .horizontal
        spacing = Space.m
        alignment = .centerY
        isHidden = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    var text: String { field.field.stringValue }

    @objc private func send(_ sender: Any?) { onSend(text) }

    func open() {
        isHidden = false
        window?.makeFirstResponder(field.field)
    }
}
