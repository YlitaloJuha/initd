import AppKit

/// Claude's `AskUserQuestion` as a card: each question with its header, its options (one choice, or several when
/// the question allows it) and an "Other" field; then Skip and Send answers. Tall sets of questions scroll inside
/// the card, so the buttons always stay in view.
final class QuestionCard: NeedsYouCard {
    private let act: (CardAction) -> Void
    private let questions: [UserQuestion]
    private var answers: [QuestionAnswer]
    private var rows: [[ChoiceRow]] = []
    private var others: [OtherRow] = []
    private var sendButton: FlatButton!

    init(_ questions: [UserQuestion], act: @escaping (CardAction) -> Void) {
        self.act = act
        self.questions = questions
        answers = Array(repeating: QuestionAnswer(), count: questions.count)
        super.init()

        addTitle(questions.count == 1 ? "Claude asks" : "Claude has \(questions.count) questions", symbol: "questionmark.bubble.fill")

        let list = NSStackView()
        list.orientation = .vertical
        list.alignment = .leading
        list.spacing = Space.xs
        for (index, question) in questions.enumerated() {
            add(question, index: index, to: list)
            if index < questions.count - 1, let last = list.arrangedSubviews.last { list.setCustomSpacing(Space.l + Space.xs, after: last) }
        }
        addFull(QuestionScroll(list))

        sendButton = cardButton("Send answers", shortcut: "⌘↩", kind: .primary, target: self, action: #selector(send(_:)))
        sendButton.keyEquivalent = "\r"
        sendButton.keyEquivalentModifierMask = [.command]
        let flow = ButtonFlow()
        flow.set([cardButton("Skip", target: self, action: #selector(skip(_:))), sendButton])
        addFull(flow, after: Space.l)
        update()

        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel("Claude asks")
    }

    private func add(_ question: UserQuestion, index: Int, to list: NSStackView) {
        func full(_ view: NSView) {
            list.addArrangedSubview(view)
            view.widthAnchor.constraint(equalTo: list.widthAnchor).isActive = true
        }
        if !question.header.isEmpty {
            full(WrappingLabel.make(question.header.uppercased(), TextStyle.label, Theme.muted, maxLines: 1))
        }
        full(WrappingLabel.make(question.question, TextStyle.body.weight(.semibold), Theme.strong))
        if question.multiSelect {
            full(WrappingLabel.make("Choose any that apply", TextStyle.caption, Theme.muted, maxLines: 1))
        }
        if let last = list.arrangedSubviews.last { list.setCustomSpacing(Space.s, after: last) }
        var questionRows: [ChoiceRow] = []
        for option in question.options {
            let row = ChoiceRow(option, multiple: question.multiSelect) { [weak self] in self?.pick(option.label, in: index) }
            full(row)
            questionRows.append(row)
        }
        rows.append(questionRows)
        let other = OtherRow(multiple: question.multiSelect) { [weak self] text in self?.typeOther(text, in: index) }
        full(other)
        others.append(other)
    }

    private func pick(_ label: String, in index: Int) {
        if questions[index].multiSelect {
            if let at = answers[index].labels.firstIndex(of: label) { answers[index].labels.remove(at: at) } else { answers[index].labels.append(label) }
            // Keep the order Claude offered them in.
            let order = questions[index].options.map(\.label)
            answers[index].labels.sort { (order.firstIndex(of: $0) ?? 0) < (order.firstIndex(of: $1) ?? 0) }
        } else {
            answers[index].labels = [label]
            answers[index].other = ""
            others[index].clear()
        }
        update()
    }

    private func typeOther(_ text: String, in index: Int) {
        answers[index].other = text
        if !questions[index].multiSelect, !text.trimmingCharacters(in: .whitespaces).isEmpty { answers[index].labels = [] }
        update()
    }

    private func update() {
        for (index, questionRows) in rows.enumerated() {
            for row in questionRows { row.isOn = answers[index].labels.contains(row.label) }
            others[index].isOn = !answers[index].otherText.isEmpty
        }
        sendButton.isEnabled = answers.allSatisfy(\.isAnswered)
    }

    @objc private func send(_ sender: Any?) {
        guard answers.allSatisfy(\.isAnswered) else { return }
        act(.answer(answers))
    }

    @objc private func skip(_ sender: Any?) { act(.skipQuestion) }
}

/// Holds the questions; as tall as they are until the card reaches its height limit, then it scrolls.
private final class QuestionScroll: NSScrollView {
    init(_ content: NSView) {
        super.init(frame: .zero)
        drawsBackground = false
        hasVerticalScroller = true
        autohidesScrollers = true
        borderType = .noBorder
        let document = FlippedView()
        content.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(content)
        document.translatesAutoresizingMaskIntoConstraints = false
        documentView = document
        NSLayoutConstraint.activate([
            content.topAnchor.constraint(equalTo: document.topAnchor),
            content.leadingAnchor.constraint(equalTo: document.leadingAnchor),
            content.trailingAnchor.constraint(equalTo: document.trailingAnchor),
            content.bottomAnchor.constraint(equalTo: document.bottomAnchor),
            document.widthAnchor.constraint(equalTo: contentView.widthAnchor),
            document.topAnchor.constraint(equalTo: contentView.topAnchor),
        ])
        // As tall as the questions, unless the window has less room: then this gives way first.
        let fit = heightAnchor.constraint(equalTo: document.heightAnchor)
        fit.priority = .defaultLow + 1
        fit.isActive = true
        setContentCompressionResistancePriority(.defaultLow, for: .vertical)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }
}

private final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

/// One option: a radio (or a checkbox for several answers), the label and its description. The whole row is the
/// control, for the pointer, VoiceOver and `press.swift`.
final class ChoiceRow: NSView {
    let label: String
    private let multiple: Bool
    private let onPress: () -> Void
    private let glyph = NSImageView()
    private var hovering = false { didSet { needsDisplay = true } }

    var isOn = false {
        didSet {
            guard isOn != oldValue else { return }
            updateGlyph()
        }
    }

    init(_ option: UserQuestion.Option, multiple: Bool, onPress: @escaping () -> Void) {
        label = option.label
        self.multiple = multiple
        self.onPress = onPress
        super.init(frame: .zero)
        glyph.setContentHuggingPriority(.required, for: .horizontal)
        glyph.setContentCompressionResistancePriority(.required, for: .horizontal)
        let text = NSStackView()
        text.orientation = .vertical
        text.alignment = .leading
        text.spacing = Space.xxs
        let title = WrappingLabel.make(option.label, TextStyle.body.weight(.medium), Theme.text)
        text.addArrangedSubview(title)
        title.widthAnchor.constraint(equalTo: text.widthAnchor).isActive = true
        // Claude sometimes repeats the label as the description; once is enough.
        if !option.description.isEmpty, option.description != option.label {
            let detail = WrappingLabel.make(option.description, TextStyle.caption, Theme.muted)
            text.addArrangedSubview(detail)
            detail.widthAnchor.constraint(equalTo: text.widthAnchor).isActive = true
        }
        for view in [glyph, text] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            glyph.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Space.xs),
            glyph.widthAnchor.constraint(equalToConstant: IconSize.box),
            glyph.centerYAnchor.constraint(equalTo: title.centerYAnchor),
            text.leadingAnchor.constraint(equalTo: glyph.trailingAnchor, constant: Space.m),
            text.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Space.xs),
            text.topAnchor.constraint(equalTo: topAnchor, constant: Space.xs),
            text.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -Space.xs),
            heightAnchor.constraint(greaterThanOrEqualToConstant: Metric.row),
        ])
        updateGlyph()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private func updateGlyph() {
        let name = multiple ? (isOn ? "checkmark.square.fill" : "square") : (isOn ? "largecircle.fill.circle" : "circle")
        glyph.image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: IconSize.glyph, weight: .regular))
        glyph.contentTintColor = isOn ? Theme.strong : Theme.muted
    }

    override func draw(_ dirtyRect: NSRect) {
        guard hovering else { return }
        Theme.hover.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: Radius.m, yRadius: Radius.m).fill()
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }
    override func mouseDown(with event: NSEvent) {}
    override func mouseUp(with event: NSEvent) {
        if bounds.contains(convert(event.locationInWindow, from: nil)) { onPress() }
    }

    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { multiple ? .checkBox : .radioButton }
    override func accessibilityLabel() -> String? { label }
    override func accessibilityValue() -> Any? { NSNumber(value: isOn) }
    override func accessibilityPerformPress() -> Bool {
        onPress()
        return true
    }
}

/// The last row of a question: free text instead of (or, for several answers, as well as) the options.
final class OtherRow: NSView, NSTextFieldDelegate {
    private let multiple: Bool
    private let onChange: (String) -> Void
    private let glyph = NSImageView()
    private let field = FlatTextField(placeholder: "Other…")

    var isOn = false {
        didSet { updateGlyph() }
    }

    private func updateGlyph() {
        let name = multiple ? (isOn ? "checkmark.square.fill" : "square") : (isOn ? "largecircle.fill.circle" : "circle")
        glyph.image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: IconSize.glyph, weight: .regular))
        glyph.contentTintColor = isOn ? Theme.strong : Theme.muted
    }

    init(multiple: Bool, onChange: @escaping (String) -> Void) {
        self.multiple = multiple
        self.onChange = onChange
        super.init(frame: .zero)
        field.fill = Theme.raised
        field.field.delegate = self
        field.field.setAccessibilityLabel("Other answer")
        for view in [glyph, field] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            glyph.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Space.xs),
            glyph.widthAnchor.constraint(equalToConstant: IconSize.box),
            glyph.centerYAnchor.constraint(equalTo: centerYAnchor),
            field.leadingAnchor.constraint(equalTo: glyph.trailingAnchor, constant: Space.m),
            field.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Space.xs),
            field.topAnchor.constraint(equalTo: topAnchor, constant: Space.xxs),
            field.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -Space.xxs),
        ])
        updateGlyph()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func clear() { field.field.stringValue = "" }

    func controlTextDidChange(_ notification: Notification) { onChange(field.field.stringValue) }
}
