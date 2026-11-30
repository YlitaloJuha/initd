import AppKit

/// What the user did with something waiting in the conversation. The conversation turns it into a reply to the CLI.
enum CardAction {
    /// Allow the tool; `rules` are the CLI's suggested rules the user accepted ("Allow similar").
    case allow(rules: [JSONValue])
    /// Deny, with what the user typed as the reason (may be empty).
    case deny(reason: String)
    case answer([QuestionAnswer])
    case skipQuestion
    case approvePlan
    case keepPlanning(feedback: String)
    /// A message typed in the composer while a question or plan waits: the answer in the user's own words.
    case ownWords(String)
}

/// A flat button for a row that needs the user. The primary one carries its shortcut in the title; VoiceOver and
/// `press.swift` see the plain name.
func cardButton(_ title: String, shortcut: String? = nil, kind: FlatButtonStyle.Kind = .secondary, target: AnyObject, action: Selector) -> FlatButton {
    let button = FlatButton(title: shortcut.map { "\(title)  \($0)" } ?? title, kind: kind, target: target, action: action)
    button.setAccessibilityLabel(title)
    return button
}

/// The buttons under a waiting question (Send answers, Skip) or plan (Start building, Keep planning), on the line
/// its row keeps for them. ⌘↩ presses the first wherever focus is (`ChatViewController.permissionKey`); Return does
/// too with focus in the conversation.
final class QueryButtons: NSView {
    enum Press { case send, skip, build, keepPlanning }

    private let act: (Press) -> Void
    private var primary: FlatButton!

    init(plan: Bool, act: @escaping (Press) -> Void) {
        self.act = act
        super.init(frame: .zero)
        let buttons: [FlatButton]
        if plan {
            primary = cardButton("Start building", shortcut: "⌘↩", kind: .primary, target: self, action: #selector(build(_:)))
            buttons = [primary, cardButton("Keep planning", target: self, action: #selector(keepPlanning(_:)))]
        } else {
            primary = cardButton("Send answers", shortcut: "⌘↩", kind: .primary, target: self, action: #selector(send(_:)))
            buttons = [primary, cardButton("Skip", target: self, action: #selector(skip(_:)))]
        }
        let row = NSStackView(views: buttons)
        row.orientation = .horizontal
        row.spacing = Space.m
        row.alignment = .centerY
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: leadingAnchor),
            row.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        setAccessibilityElement(false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    /// Send answers waits until every question has one.
    var canSend: Bool {
        get { primary.isEnabled }
        set { primary.isEnabled = newValue }
    }

    @objc private func send(_ sender: Any?) {
        IntentAnimator.play(.answer, on: primary)
        act(.send)
    }

    @objc private func skip(_ sender: Any?) { act(.skip) }

    @objc private func build(_ sender: Any?) {
        IntentAnimator.play(.approve, on: primary)
        act(.build)
    }
    @objc private func keepPlanning(_ sender: Any?) { act(.keepPlanning) }
}

/// A question's "Other" line: free text instead of (or, for several answers, as well as) the options, with the
/// same mark as an option. Return sends the answers.
final class OtherRow: NSView {
    private let multiple: Bool
    private let onChange: (String) -> Void
    private let onReturn: () -> Void
    private let glyph = NSImageView()
    let field = FlatTextField(placeholder: "Other…")
    private lazy var fieldWidth = field.widthAnchor.constraint(equalToConstant: Metric.answerFieldMax)

    var isOn = false {
        didSet { if isOn != oldValue { updateGlyph() } }
    }

    init(multiple: Bool, onChange: @escaping (String) -> Void, onReturn: @escaping () -> Void) {
        self.multiple = multiple
        self.onChange = onChange
        self.onReturn = onReturn
        super.init(frame: .zero)
        field.fill = Theme.raised
        field.field.setAccessibilityLabel("Other answer")
        field.field.target = self
        field.field.action = #selector(returnPressed(_:))
        NotificationCenter.default.addObserver(self, selector: #selector(textChanged(_:)), name: NSControl.textDidChangeNotification, object: field.field)
        for view in [glyph, field] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        // Below required, so a row not yet given its width does not break the marks' constraints.
        fieldWidth.priority = .init(999)
        NSLayoutConstraint.activate([
            // On the options' marks: they sit `Space.xs` into the column.
            glyph.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Space.xs),
            glyph.centerYAnchor.constraint(equalTo: centerYAnchor),
            field.leadingAnchor.constraint(equalTo: glyph.trailingAnchor, constant: Space.s),
            fieldWidth,
            field.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        updateGlyph()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    /// As wide as the options' text column, up to `answerFieldMax`: across a wide row it read as a message box.
    override func layout() {
        let width = min(Metric.answerFieldMax, max(0, bounds.width - Space.xs - IconSize.small - Space.s))
        if fieldWidth.constant != width { fieldWidth.constant = width }
        super.layout()
    }

    var text: String {
        get { field.field.stringValue }
        set { field.field.stringValue = newValue }
    }

    private func updateGlyph() {
        let name = multiple ? (isOn ? "checkmark.square.fill" : "square") : (isOn ? "largecircle.fill.circle" : "circle")
        glyph.image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .regular))
        glyph.contentTintColor = isOn ? Theme.strong : Theme.muted
    }

    @objc private func textChanged(_ notification: Notification) { onChange(field.field.stringValue) }
    @objc private func returnPressed(_ sender: Any?) { onReturn() }
}
