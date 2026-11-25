import AppKit

/// The message box. Grows with its text up to a few lines; Return sends, Shift-Return adds a line.
final class ComposerView: NSView, NSTextViewDelegate {
    var onSend: ((String) -> Void)?

    var placeholder: String {
        get { textView.placeholder }
        set { textView.placeholder = newValue; textView.needsDisplay = true }
    }

    var isEnabled: Bool = true {
        didSet { textView.isEditable = isEnabled; alphaValue = isEnabled ? 1 : 0.5 }
    }

    /// Plan first: the next message starts in plan mode. The owner keeps the state per conversation and sets it here;
    /// `onPlanFirstChange` reports the user's toggle (the button, or Shift-Tab in the text).
    var planFirst = false {
        didSet {
            planButton.kind = planFirst ? .secondary : .ghost
            planButton.setAccessibilityValue(planFirst ? "On" : "Off")
        }
    }
    var onPlanFirstChange: ((Bool) -> Void)?
    /// Hidden where there is nothing to plan (read-only conversations).
    var planFirstAvailable = true {
        didSet { planButton.isHidden = !planFirstAvailable }
    }

    let textView = ComposerTextView(frame: .zero)
    private let scrollView = NSScrollView()
    private lazy var planButton: FlatButton = {
        let button = FlatButton(title: "Plan first", symbol: "list.bullet.clipboard", kind: .ghost, size: .compact, target: self, action: #selector(togglePlanFirst(_:)))
        button.toolTip = "Claude plans first and asks before changing anything (Shift-Tab)"
        button.setAccessibilityLabel("Plan first")
        button.setAccessibilityValue("Off")
        return button
    }()
    private var height: NSLayoutConstraint!

    private static let minHeight: CGFloat = 36
    private static let maxHeight: CGFloat = 168

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.cornerRadius = 10
        layer?.borderWidth = 1

        textView.delegate = self
        textView.font = .systemFont(ofSize: 13.5)
        textView.isRichText = false
        textView.allowsUndo = true
        textView.drawsBackground = false
        textView.textColor = Theme.text
        textView.insertionPointColor = Theme.strong
        textView.textContainerInset = NSSize(width: 7, height: 9)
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
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(scrollView)
        planButton.translatesAutoresizingMaskIntoConstraints = false
        addSubview(planButton)

        height = heightAnchor.constraint(equalToConstant: Self.minHeight)
        NSLayoutConstraint.activate([
            scrollView.topAnchor.constraint(equalTo: topAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: planButton.leadingAnchor, constant: -Space.xs),
            planButton.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Space.s),
            planButton.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -Space.s),
            height,
        ])
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    private func applyColors() {
        effectiveAppearance.performAsCurrentDrawingAppearance {
            layer?.backgroundColor = Theme.raised.cgColor
            layer?.borderColor = Theme.inputBorder.cgColor
        }
    }

    var text: String {
        get { textView.string }
        set { textView.string = newValue; resize() }
    }

    func focus() {
        window?.makeFirstResponder(textView)
    }

    func textDidChange(_ notification: Notification) {
        resize()
        textView.needsDisplay = true
    }

    private func resize() {
        guard let manager = textView.layoutManager, let container = textView.textContainer else { return }
        manager.ensureLayout(for: container)
        let wanted = manager.usedRect(for: container).height + textView.textContainerInset.height * 2
        height.constant = min(max(wanted, Self.minHeight), Self.maxHeight)
    }

    @objc private func togglePlanFirst(_ sender: Any?) {
        guard planFirstAvailable else { return }
        planFirst.toggle()
        onPlanFirstChange?(planFirst)
    }

    func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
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
}

final class ComposerTextView: NSTextView {
    var placeholder = ""

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard string.isEmpty, !placeholder.isEmpty else { return }
        let origin = NSPoint(x: textContainerInset.width + (textContainer?.lineFragmentPadding ?? 5), y: textContainerInset.height)
        placeholder.draw(at: origin, withAttributes: [.font: font ?? .systemFont(ofSize: 13.5), .foregroundColor: Theme.faint])
    }
}
