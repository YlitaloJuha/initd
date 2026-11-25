import AppKit

/// The permission card above the composer: what Claude wants in plain words, the exact command or path, Claude's
/// reason and how far-reaching it is; then Deny (with an optional reason), Allow similar (only the CLI's own
/// suggested rules) and Allow. Narrow panes wrap the text and the buttons; nothing is cut off.
final class PermissionCard: NeedsYouCard {
    private let act: (CardAction) -> Void
    private let model: PermissionCardModel
    private var denyRow: ReplyRow!
    private let buttons = ButtonFlow()

    init(_ request: PermissionRequest, root: String?, act: @escaping (CardAction) -> Void) {
        self.act = act
        model = PermissionCardModel(request, root: root)
        super.init()

        addTitle(model.title, symbol: "hand.raised.fill", trailing: RiskTag(model.risk))

        if !model.chip.isEmpty {
            let chip = CodeChip(model.chip)
            addFull(chip)
        }

        // The tool's real name, then Claude's reason in its own words.
        let detail = NSMutableAttributedString(string: model.tool, attributes: Theme.attributes(TextStyle.mono, color: Theme.muted))
        if let reason = model.reason {
            detail.append(NSAttributedString(string: " · " + reason, attributes: Theme.attributes(TextStyle.caption, color: Theme.muted)))
        }
        let detailLabel = WrappingLabel.make("", TextStyle.caption, Theme.muted, maxLines: 3)
        detailLabel.attributedStringValue = detail
        addFull(detailLabel, after: Space.s)

        if !model.suggestions.isEmpty {
            let line = NSMutableAttributedString(string: "Allow similar: ", attributes: Theme.attributes(TextStyle.caption, color: Theme.muted))
            line.append(NSAttributedString(string: model.suggestions.map(\.rule).joined(separator: ", "), attributes: Theme.attributes(TextStyle.mono, color: Theme.text)))
            let scopes = Array(Set(model.suggestions.map(\.scope))).sorted().joined(separator: ", ")
            line.append(NSAttributedString(string: " · " + scopes, attributes: Theme.attributes(TextStyle.caption, color: Theme.muted)))
            let label = WrappingLabel.make("", TextStyle.caption, Theme.muted, maxLines: 3)
            label.attributedStringValue = line
            addFull(label, after: Space.s)
        }

        denyRow = ReplyRow(placeholder: "Tell Claude why (optional)", button: "Deny") { [weak self] reason in
            self?.act(.deny(reason: reason))
        }
        addFull(denyRow, after: Space.l)

        var views: [NSView] = [cardButton("Deny…", target: self, action: #selector(openDeny(_:)))]
        if !model.suggestions.isEmpty {
            let similar = cardButton("Allow similar", target: self, action: #selector(allowSimilar(_:)))
            similar.toolTip = "Allow this and similar requests: " + model.suggestions.map { "\($0.rule) (\($0.scope))" }.joined(separator: ", ")
            views.append(similar)
        }
        // ⌘↩ rather than plain Return: a card can appear mid-typing, and a stray Return must not approve it.
        let allow = cardButton("Allow", shortcut: "⌘↩", kind: .primary, target: self, action: #selector(allow(_:)))
        allow.keyEquivalent = "\r"
        allow.keyEquivalentModifierMask = [.command]
        views.append(allow)
        buttons.set(views)
        addFull(buttons, after: Space.l)

        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel(model.title)
    }

    @objc private func allow(_ sender: Any?) { act(.allow(rules: [])) }
    @objc private func allowSimilar(_ sender: Any?) { act(.allow(rules: model.suggestions.map(\.raw))) }
    /// Opens the reason field; its own Deny button (or Return) then sends. The first Deny… steps aside meanwhile.
    @objc private func openDeny(_ sender: Any?) {
        denyRow.open()
        (sender as? NSView)?.isHidden = true
        buttons.changed()
    }
}

/// The command or path as code: the code font on the code fill, wrapping, at most a few lines (the rest is in the
/// tooltip and the transcript).
final class CodeChip: NSView {
    init(_ text: String) {
        super.init(frame: .zero)
        let label = WrappingLabel.make(text, TextStyle.code, Theme.text, maxLines: 6)
        label.font = Theme.codeFont()
        label.attributedStringValue = NSAttributedString(string: text, attributes: Theme.attributes(TextStyle.code, color: Theme.text, font: Theme.codeFont()))
        label.isSelectable = true
        label.toolTip = text
        label.translatesAutoresizingMaskIntoConstraints = false
        addSubview(label)
        NSLayoutConstraint.activate([
            label.topAnchor.constraint(equalTo: topAnchor, constant: Space.s),
            label.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -Space.s),
            label.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Space.m),
            label.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Space.m),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func draw(_ dirtyRect: NSRect) {
        Theme.codeBackground.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: Radius.s, yRadius: Radius.s).fill()
    }
}

/// The risk tier as a small capsule. Tiers that reach past this Mac or delete data stand out; the others stay quiet.
final class RiskTag: NSView {
    private let risk: PermissionRisk

    init(_ risk: PermissionRisk) {
        self.risk = risk
        super.init(frame: .zero)
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
        setAccessibilityLabel(risk.label)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private var attributes: [NSAttributedString.Key: Any] {
        let color: NSColor = risk == .destructive ? Theme.removed : risk == .network ? Theme.accent : Theme.muted
        return [.font: Theme.font(TextStyle.caption.weight(.medium)), .foregroundColor: color]
    }

    override var intrinsicContentSize: NSSize {
        let width = (risk.label as NSString).size(withAttributes: attributes).width + Space.m * 2
        return NSSize(width: width.rounded(.up), height: TextStyle.body.lineHeight)
    }

    override func draw(_ dirtyRect: NSRect) {
        let inset = Stroke.hairline / 2
        let shape = NSBezierPath(roundedRect: bounds.insetBy(dx: inset, dy: inset), xRadius: bounds.height / 2, yRadius: bounds.height / 2)
        switch risk {
        case .destructive:
            Theme.removed.setStroke()
            shape.lineWidth = Stroke.hairline
            shape.stroke()
        case .network:
            Theme.accentBorder.setStroke()
            shape.lineWidth = Stroke.hairline
            shape.stroke()
        default:
            Theme.control.setFill()
            shape.fill()
        }
        let size = (risk.label as NSString).size(withAttributes: attributes)
        (risk.label as NSString).draw(at: NSPoint(x: (bounds.width - size.width) / 2, y: (bounds.height - size.height) / 2), withAttributes: attributes)
    }
}
