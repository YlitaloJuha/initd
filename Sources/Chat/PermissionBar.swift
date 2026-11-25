import AppKit

/// The permission prompt above the composer: what Claude wants on the left; Deny, Always Allow, then Allow as the
/// default on the right.
final class PermissionBar: NSStackView {
    var onAllow: (() -> Void)?
    var onDeny: (() -> Void)?
    var onAlwaysAllow: (() -> Void)?

    private let label = NSTextField(labelWithString: "")
    private let alwaysButton = NSButton(title: "", target: nil, action: nil)

    init() {
        super.init(frame: .zero)
        label.lineBreakMode = .byTruncatingMiddle
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        label.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let deny = NSButton(title: "Deny", target: self, action: #selector(deny(_:)))
        alwaysButton.target = self
        alwaysButton.action = #selector(alwaysAllow(_:))
        // ⌘↩ rather than plain Return: a prompt can appear mid-typing, and a stray Return must not approve it.
        let allow = NSButton(title: "Allow  ⌘↩", target: self, action: #selector(allow(_:)))
        allow.keyEquivalent = "\r"
        allow.keyEquivalentModifierMask = [.command]
        allow.bezelColor = Theme.accent
        for button in [deny, alwaysButton, allow] {
            button.bezelStyle = .rounded
            button.setContentCompressionResistancePriority(.required, for: .horizontal)
        }
        setViews([label], in: .leading)
        setViews([deny, alwaysButton, allow], in: .trailing)
        orientation = .horizontal
        spacing = 8
        isHidden = true
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    /// Shows the request, or hides the bar when there is none.
    func show(_ permission: PermissionRequest?) {
        guard let permission else {
            isHidden = true
            return
        }
        let detail = StreamText.detail(permission)
        let text = NSMutableAttributedString(string: "Claude wants to use ", attributes: [.font: NSFont.systemFont(ofSize: 13), .foregroundColor: Theme.text])
        text.append(NSAttributedString(string: permission.label, attributes: [.font: NSFont.systemFont(ofSize: 13, weight: .semibold), .foregroundColor: Theme.strong]))
        if !detail.isEmpty {
            text.append(NSAttributedString(string: "  " + detail, attributes: [.font: NSFont.monospacedSystemFont(ofSize: 12, weight: .regular), .foregroundColor: Theme.muted]))
        }
        label.attributedStringValue = text
        label.toolTip = detail
        alwaysButton.title = "Always Allow \(permission.label)"
        isHidden = false
    }

    @objc private func allow(_ sender: Any?) { onAllow?() }
    @objc private func deny(_ sender: Any?) { onDeny?() }
    @objc private func alwaysAllow(_ sender: Any?) { onAlwaysAllow?() }
}
