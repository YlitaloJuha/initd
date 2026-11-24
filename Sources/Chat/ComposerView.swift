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

    let textView = ComposerTextView(frame: .zero)
    private let scrollView = NSScrollView()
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

        height = heightAnchor.constraint(equalToConstant: Self.minHeight)
        NSLayoutConstraint.activate([
            scrollView.topAnchor.constraint(equalTo: topAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor),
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
            layer?.borderColor = NSColor(white: 0.24, alpha: 1).cgColor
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

    func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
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
