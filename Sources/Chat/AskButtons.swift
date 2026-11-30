import AppKit

/// Yes, Always allow and No under a permission waiting in the conversation (`TranscriptRenderer.ask` keeps the line
/// they sit on). The keys are the conversation's, not these buttons' (`ChatViewController.permissionKey`), so they
/// work wherever focus is and whether or not the row is in view: ⌘↩ Yes, ⌥⌘↩ Always allow, Esc No.
final class AskButtons: NSView {
    private let act: (ChatViewController.AskButton) -> Void

    /// `always` is what "Always allow" covers, in words; nil when the CLI offered no rule, and then there is no such
    /// button.
    init(always: String?, act: @escaping (ChatViewController.AskButton) -> Void) {
        self.act = act
        super.init(frame: .zero)
        var buttons = [cardButton("Yes", shortcut: "⌘↩", kind: .primary, target: self, action: #selector(yes(_:)))]
        if let always {
            let button = cardButton("Always allow", target: self, action: #selector(always(_:)))
            button.toolTip = always + " ⌥⌘↩"
            buttons.append(button)
        }
        buttons.append(cardButton("No", shortcut: "esc", target: self, action: #selector(no(_:))))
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

    @objc private func yes(_ sender: Any?) {
        if let view = sender as? NSView { IntentAnimator.play(.approve, on: view) }
        act(.yes)
    }

    @objc private func always(_ sender: Any?) {
        if let view = sender as? NSView { IntentAnimator.play(.approve, on: view) }
        act(.always)
    }
    @objc private func no(_ sender: Any?) { act(.no) }
}

/// Takes ⌘↩ and ⌥⌘↩ for a waiting permission before the composer or the menus see them. It has no size and draws
/// nothing; a view in the window is asked for key equivalents wherever focus is.
final class PermissionKeys: NSView {
    var handle: ((NSEvent) -> Bool)?

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        handle?(event) ?? false
    }
}
