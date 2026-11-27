import AppKit

/// The messages typed while Claude works, at the top of the composer box: one quiet row each, "Queued · <first
/// line>", with what can be done to it at the end. A click on the words takes the message back into the box to be
/// edited. At most three rows show; the rest are counted.
final class QueueView: NSView {
    struct Row: Equatable {
        enum Action: Equatable {
            /// Write it into the running turn now (`MessageQueue.steer`).
            case steer
            /// Send it as a turn now: nothing is running, or the list is held after a stop.
            case send
            /// Already with the CLI: only ✕.
            case none
        }
        let id: String
        let label: String
        let action: Action
    }

    var rows: [Row] = [] { didSet { if rows != oldValue { rebuild() } } }
    var onSteer: ((String) -> Void)?
    var onSend: ((String) -> Void)?
    var onRemove: ((String) -> Void)?
    var onEdit: ((String) -> Void)?

    private static let maxRows = 3
    private let stack = NSStackView()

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
        isHidden = true
        setAccessibilityLabel("Queued messages")
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private func rebuild() {
        var views: [NSView] = rows.prefix(Self.maxRows).map { row in
            QueueRowView(row,
                         steer: { [weak self] in self?.onSteer?(row.id) },
                         send: { [weak self] in self?.onSend?(row.id) },
                         remove: { [weak self] in self?.onRemove?(row.id) },
                         edit: { [weak self] in self?.onEdit?(row.id) })
        }
        if rows.count > Self.maxRows {
            let more = NSTextField(labelWithString: "+\(rows.count - Self.maxRows) more")
            more.font = Theme.font(TextStyle.caption)
            more.textColor = Theme.faint
            let wrap = NSStackView(views: [more])
            wrap.edgeInsets = NSEdgeInsets(top: 0, left: Space.s, bottom: 0, right: Space.s)
            wrap.heightAnchor.constraint(equalToConstant: Metric.badge).isActive = true
            views.append(wrap)
        }
        stack.setViews(views, in: .top)
        for view in views { view.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -Space.xs * 2).isActive = true }
        isHidden = rows.isEmpty
    }
}

private final class QueueRowView: NSView {
    private let edit: () -> Void
    private var hovering = false { didSet { if hovering != oldValue { layer?.backgroundColor = (hovering ? Theme.hover : .clear).cgColor } } }

    init(_ row: QueueView.Row, steer: @escaping () -> Void, send: @escaping () -> Void, remove: @escaping () -> Void, edit: @escaping () -> Void) {
        self.edit = edit
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = Radius.s

        let label = EditLabel(row.label, edit: edit)
        label.font = Theme.font(TextStyle.callout)
        label.textColor = Theme.muted
        label.lineBreakMode = .byTruncatingTail
        // The words take the row's width, so the buttons sit at its end.
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        label.setContentHuggingPriority(.defaultLow, for: .horizontal)
        label.toolTip = "Click to edit"

        var views: [NSView] = [label]
        switch row.action {
        case .steer:
            let button = ClosureButton(FlatButton(title: "Steer", symbol: "arrow.turn.down.right", kind: .ghost, size: .compact, target: nil, action: nil), steer)
            button.view.toolTip = "Send into the running turn; Claude reads it at its next step"
            button.view.setAccessibilityLabel("Steer queued message")
            views.append(button.view)
        case .send:
            let button = ClosureButton(FlatButton(title: "Send", symbol: "arrow.up", kind: .ghost, size: .compact, target: nil, action: nil), send)
            button.view.toolTip = "Send this now"
            button.view.setAccessibilityLabel("Send queued message now")
            views.append(button.view)
        case .none:
            break
        }
        let close = ClosureButton(FlatButton(title: row.action == .none ? "Take back" : "Remove", symbol: "xmark", kind: .ghost, size: .icon, target: nil, action: nil), remove)
        close.view.setAccessibilityLabel("Cancel queued message")
        views.append(close.view)

        let stack = NSStackView(views: views)
        stack.distribution = .fill
        stack.spacing = Space.xs
        stack.edgeInsets = NSEdgeInsets(top: 0, left: Space.s, bottom: 0, right: 0)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            heightAnchor.constraint(equalToConstant: Metric.buttonCompact),
        ])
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
    override func mouseDown(with event: NSEvent) { edit() }
}

/// The row's words, which VoiceOver and `press.swift` reach as the row's Edit button (the row itself stays a plain
/// container, so its other buttons stay reachable too).
private final class EditLabel: NSTextField {
    private let edit: () -> Void

    init(_ text: String, edit: @escaping () -> Void) {
        self.edit = edit
        super.init(frame: .zero)
        stringValue = text
        isEditable = false
        isSelectable = false
        isBordered = false
        drawsBackground = false
        setAccessibilityRole(.button)
        setAccessibilityLabel("Edit queued message: " + text)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func mouseDown(with event: NSEvent) { edit() }
    override func accessibilityPerformPress() -> Bool { edit(); return true }
}

/// Points a button at a closure; the row keeps it alive.
private final class ClosureButton: NSObject {
    let view: FlatButton
    private let perform: () -> Void

    init(_ view: FlatButton, _ perform: @escaping () -> Void) {
        self.view = view
        self.perform = perform
        super.init()
        view.target = self
        view.action = #selector(run(_:))
        objc_setAssociatedObject(view, Unmanaged.passUnretained(self).toOpaque(), self, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }

    @objc private func run(_ sender: Any?) { perform() }
}
