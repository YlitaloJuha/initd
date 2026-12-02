import AppKit
import Combine

/// The small field Rename (⇧F6) opens under the name, in the palette's card: the name, selected, to type the new one
/// over it, and below a line saying how many places have the name (found while you type) or why the new name will
/// not do. Return opens the preview; Escape or a click elsewhere closes it, and nothing is renamed.
@MainActor
final class RenameField: NSObject, NSTextFieldDelegate, NSWindowDelegate {
    static let shared = RenameField()

    private let panel = PalettePanel(contentRect: NSRect(x: 0, y: 0, width: Metric.renameWidth, height: Metric.paletteField),
                                     styleMask: [.borderless], backing: .buffered, defer: true)
    private let card = PaletteCard()
    private let field = PaletteField()
    private let icon = NSImageView()
    private let status = NSTextField(labelWithString: "")
    private weak var model: RenameModel?
    private var watch: AnyCancellable?
    /// Return with a name that will do: the window opens the preview.
    private var onSubmit: ((String) -> Void)?

    private var background: Bool { UserDefaults.standard.bool(forKey: "background") }

    var isVisible: Bool { panel.isVisible }
    var text: String { field.stringValue }

    override init() {
        super.init()
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.hidesOnDeactivate = !background
        panel.isReleasedWhenClosed = false
        panel.level = .floating
        panel.delegate = self
        panel.contentView = card

        field.font = Theme.codeFont(TextStyle.code)
        field.textColor = Theme.text
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.cell?.isScrollable = true
        field.cell?.wraps = false
        field.delegate = self
        field.setAccessibilityLabel("New name")

        icon.image = NSImage(systemSymbolName: "pencil", accessibilityDescription: nil)
        icon.contentTintColor = Theme.muted
        icon.symbolConfiguration = .init(pointSize: IconSize.glyph, weight: .regular)
        icon.setAccessibilityElement(false)

        status.font = Theme.font(TextStyle.caption)
        status.textColor = Theme.muted
        status.lineBreakMode = .byTruncatingTail
        status.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let keys = NSStackView(views: [Self.hint("↩", "preview"), Self.hint("esc", "cancel")])
        keys.orientation = .horizontal
        keys.spacing = Space.l
        keys.setContentCompressionResistancePriority(.required, for: .horizontal)
        let rule = RuleView()
        for view in [icon, field, rule, status, keys] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            card.addSubview(view)
        }
        NSLayoutConstraint.activate([
            icon.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: Space.xl),
            icon.widthAnchor.constraint(equalToConstant: IconSize.box),
            icon.centerYAnchor.constraint(equalTo: card.topAnchor, constant: Metric.row / 2 + Space.xs),
            field.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: Metric.iconGap),
            field.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -Space.xl),
            field.centerYAnchor.constraint(equalTo: icon.centerYAnchor),
            rule.topAnchor.constraint(equalTo: card.topAnchor, constant: Metric.row + Space.s),
            rule.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            rule.trailingAnchor.constraint(equalTo: card.trailingAnchor),
            status.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: Space.xl),
            status.centerYAnchor.constraint(equalTo: rule.bottomAnchor, constant: Metric.row / 2),
            status.trailingAnchor.constraint(lessThanOrEqualTo: keys.leadingAnchor, constant: -Space.l),
            keys.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -Space.xl),
            keys.centerYAnchor.constraint(equalTo: status.centerYAnchor),
        ])
    }

    private static func hint(_ cap: String, _ text: String) -> NSView {
        let words = NSTextField(labelWithString: text)
        words.font = Theme.font(TextStyle.caption)
        words.textColor = Theme.muted
        let stack = NSStackView(views: [KbdView(cap), words])
        stack.orientation = .horizontal
        stack.spacing = Space.xs
        return stack
    }

    // MARK: Showing

    /// Shows the field for `model`'s name under `rect` (the name in the editor, in screen coordinates), the name
    /// selected so typing replaces it.
    func show(for model: RenameModel, under rect: NSRect?, in window: NSWindow?, submit: @escaping (String) -> Void) {
        self.model = model
        onSubmit = submit
        panel.appearance = Theme.appearance
        panel.setAccessibilityLabel("Rename \(model.name)")
        field.stringValue = model.name
        // The status follows the search for places as it finishes.
        watch = model.objectWillChange.sink { [weak self] _ in DispatchQueue.main.async { self?.refresh() } }
        refresh()
        place(under: rect, in: window)
        let opening = !panel.isVisible
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(field)
        field.currentEditor()?.selectAll(nil)
        if opening { fadeIn() }
    }

    /// The field's text lines up with the name in the code, just below it; above it when there is no room below.
    private func place(under rect: NSRect?, in window: NSWindow?) {
        let height = Metric.row + Space.s + Stroke.hairline + Metric.row
        let width = Metric.renameWidth
        let screen = (window?.screen ?? NSScreen.main)?.visibleFrame ?? .zero
        var frame: NSRect
        if let rect {
            let lead = Space.xl + IconSize.box + Metric.iconGap + Space.xxs
            frame = NSRect(x: rect.minX - lead, y: rect.minY - Space.xs - height, width: width, height: height)
            if frame.minY < screen.minY { frame.origin.y = rect.maxY + Space.xs }
        } else {
            let area = window?.frame ?? screen
            frame = NSRect(x: area.midX - width / 2, y: area.maxY - area.height / 6 - height, width: width, height: height)
        }
        frame.origin.x = min(max(frame.minX, screen.minX), screen.maxX - width)
        panel.setFrame(frame, display: true)
        panel.invalidateShadow()
    }

    private func fadeIn() {
        panel.alphaValue = 0
        NSAnimationContext.runAnimationGroup { context in
            context.duration = Motion.overlayIn
            context.timingFunction = Theme.timing(Motion.enter)
            panel.animator().alphaValue = 1
        }
    }

    /// Closes the field. `cancelling` ends the rename too (Escape, a click elsewhere); Return keeps it going.
    func close(cancelling: Bool) {
        watch = nil
        if cancelling, model?.stage == .naming { model?.close() }
        guard panel.isVisible else { return }
        let parent = NSApp.mainWindow
        NSAnimationContext.runAnimationGroup({ context in
            context.duration = Motion.overlayOut
            context.timingFunction = Theme.timing(Motion.easeIn)
            panel.animator().alphaValue = 0
        }, completionHandler: { [panel] in
            panel.orderOut(nil)
            panel.alphaValue = 1
        })
        parent?.makeKey()
    }

    func windowDidResignKey(_ notification: Notification) {
        if !background { close(cancelling: true) }
    }

    // MARK: Typing

    func controlTextDidChange(_ obj: Notification) { refresh() }

    /// The line under the field: why the name will not do, or the count of places.
    private func refresh() {
        guard let model else { return }
        let typed = field.stringValue
        if typed != model.name, let problem = model.problem(typed) {
            status.stringValue = problem
            status.textColor = Theme.removed
        } else {
            status.stringValue = Self.found(model)
            status.textColor = model.survey.map { $0.failed || $0.truncated } == true ? Theme.removed : Theme.muted
        }
        field.setAccessibilityValueDescription(status.stringValue)
    }

    /// "Rename lineTotal: 12 places in 4 files", or where the search stands.
    static func found(_ model: RenameModel) -> String {
        guard let survey = model.survey else { return "Rename \(model.name): finding its places…" }
        if survey.failed { return "Git couldn't search this repo" }
        if survey.truncated { return "More than \(TipText.grouped(RenameSearch.limit)) places: too many to rename here" }
        if survey.count <= 1 { return "Rename \(model.name): only here" }
        return "Rename \(model.name): \(RenamePlaces.count(survey.count)) in \(FindResults.count(survey.files.count, "file", "files"))"
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)):
            submit()
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            close(cancelling: true)
            return true
        default:
            return false
        }
    }

    /// Return: a name that will do opens the preview; anything else stays, with the reason under the field.
    func submit() {
        let text = field.stringValue.trimmingCharacters(in: .whitespaces)
        guard let model, model.problem(text) == nil, let onSubmit else {
            refresh()
            NSSound.beep()
            return
        }
        // The preview first: closing gives the window the keyboard back, and a field that lost it while still
        // naming would end the rename.
        onSubmit(text)
        close(cancelling: false)
    }

    /// Types into the field, as the keyboard would (for launch actions).
    func type(_ text: String) {
        field.stringValue = text
        controlTextDidChange(Notification(name: NSControl.textDidChangeNotification))
    }

    /// Draws the field into a PNG, for pictures while the display sleeps.
    func snapshot(to path: String) {
        guard panel.isVisible, let view = panel.contentView, let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }

    /// The field as text, for launch actions.
    func report() -> String {
        "field: \(panel.isVisible ? "shown" : "hidden") \"\(field.stringValue)\"\nstatus: \(status.stringValue)\n"
    }
}
