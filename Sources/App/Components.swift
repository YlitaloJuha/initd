import AppKit
import SwiftUI

// Shared flat components, built only from tokens. Nothing here depends on the window being key, so every state
// shows in a background window and in `scripts/shot.sh` pictures. See the guide at the top of Tokens.swift.

// MARK: - Buttons

/// The one button look, in SwiftUI. Use it for every button: `.buttonStyle(.flat(.ghost, .compact))`.
/// - `primary`: accent fill, `onAccent` text. Only the single main action of a Claude flow; one per view.
/// - `secondary`: neutral `control` fill. Ordinary actions that deserve weight.
/// - `ghost`: no fill until hovered, `muted` text. Row actions, "Open", toolbars, icon buttons.
/// - `destructive`: a ghost button in `removed` (Discard, Delete). Not filled: `removed` on a fill is under 4.5:1.
/// Sizes: `compact` 24 pt (rows, headers), `regular` 28 pt (forms, cards), `icon` a 24 pt square for one glyph.
/// A Claude action that is not the primary button puts `ClaudeMark()` before its title instead of using accent text.
struct FlatButtonStyle: ButtonStyle {
    enum Kind { case primary, secondary, ghost, destructive }
    enum Size { case compact, regular, icon }

    var kind: Kind = .secondary
    var size: Size = .regular

    func makeBody(configuration: Configuration) -> some View {
        FlatButtonBody(label: configuration.label, isPressed: configuration.isPressed, kind: kind, size: size)
    }
}

extension ButtonStyle where Self == FlatButtonStyle {
    /// `.buttonStyle(.flat(.secondary, .compact))`
    static func flat(_ kind: FlatButtonStyle.Kind = .secondary, _ size: FlatButtonStyle.Size = .regular) -> FlatButtonStyle {
        FlatButtonStyle(kind: kind, size: size)
    }
}

/// Fill and text colours of a flat button in each state; shared by the SwiftUI style and the AppKit `FlatButton`.
private struct ButtonColours {
    let fill: NSColor
    let text: NSColor

    init(_ kind: FlatButtonStyle.Kind, enabled: Bool, hovered: Bool, pressed: Bool) {
        guard enabled else {
            fill = kind == .primary || kind == .secondary ? Theme.control : .clear
            text = Theme.faint
            return
        }
        switch kind {
        case .primary:
            fill = pressed ? Theme.accentPressed : hovered ? Theme.accentHover : Theme.accent
            text = Theme.onAccent
        case .secondary:
            fill = pressed ? Theme.selection : hovered ? Theme.controlHover : Theme.control
            text = Theme.text
        case .ghost:
            fill = pressed ? Theme.selection : hovered ? Theme.hover : .clear
            text = pressed || hovered ? Theme.text : Theme.muted
        case .destructive:
            fill = pressed ? Theme.selection : hovered ? Theme.hover : .clear
            text = Theme.removed
        }
    }
}

private extension FlatButtonStyle.Size {
    var height: CGFloat { self == .regular ? Metric.button : Metric.buttonCompact }
    var padding: CGFloat { self == .regular ? Metric.buttonPad : self == .compact ? Metric.buttonPadCompact : 0 }
    var text: TextSpec { self == .regular ? TextStyle.body.weight(.medium) : TextStyle.callout.weight(.medium) }
}

private struct FlatButtonBody<Label: View>: View {
    let label: Label
    let isPressed: Bool
    let kind: FlatButtonStyle.Kind
    let size: FlatButtonStyle.Size
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.isFocused) private var isFocused
    @State private var hovering = false

    var body: some View {
        let colours = ButtonColours(kind, enabled: isEnabled, hovered: hovering, pressed: isPressed)
        let shape = RoundedRectangle(cornerRadius: Radius.m)
        Group {
            if size == .icon { label.font(.system(size: IconSize.glyph)) } else { label.textStyle(size.text) }
        }
            .lineLimit(1)
            .foregroundStyle(Color(nsColor: colours.text))
            .padding(.horizontal, size.padding)
            .frame(minWidth: size == .icon ? Metric.buttonCompact : nil)
            .frame(height: size.height)
            .background(shape.fill(Color(nsColor: colours.fill)))
            .overlay { if isFocused { shape.strokeBorder(Color.themeFocusRing, lineWidth: Stroke.hairline) } }
            .contentShape(shape)
            .onHover { hovering = $0 }
    }
}

/// The small accent `sparkle` that marks an action Claude carries out, placed before the title of a secondary or
/// ghost button ("✦ Rebase"). The one place the accent appears on a button that is not primary.
struct ClaudeMark: View {
    var body: some View {
        Image(systemName: "sparkle")
            .font(.system(size: IconSize.small, weight: .semibold))
            .foregroundStyle(Color.themeAccent)
            .accessibilityHidden(true)
    }
}

// MARK: - Badges, dots and keycaps

/// A count in a capsule: changes, pins, things that need you. Hidden at zero.
/// `neutral` (grey) for plain counts; `attention` (accent) only for counts of things that need you.
struct CountBadge: View {
    enum Tone { case neutral, attention }

    let count: Int
    var tone: Tone = .neutral

    var body: some View {
        if count > 0 {
            Text(count > 99 ? "99+" : "\(count)")
                .font(.token(TextStyle.micro))
                .monospacedDigit()
                .foregroundStyle(tone == .attention ? Color.themeOnAccent : .themeOnBadge)
                .padding(.horizontal, Metric.badgePad)
                .frame(minWidth: Metric.badge, minHeight: Metric.badge, maxHeight: Metric.badge)
                .background(Capsule().fill(tone == .attention ? Color.themeAccent : .themeBadge))
                .fixedSize()
        }
    }
}

/// Claude's state on a row. `waiting` (needs you) is always the heaviest mark: a filled accent dot that pulses.
/// `working` is a quiet turning arc; `review` a small dot in `text`. With Reduce Motion nothing moves.
/// Keep at most one looping mark in view: show `working` only where the work is.
struct StatusDot: View {
    enum State { case working, waiting, review }

    let state: State
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @SwiftUI.State private var looping = false

    var body: some View {
        mark
            .frame(width: IconSize.stateDot, height: IconSize.stateDot)
            .onAppear { looping = true }
            .accessibilityElement()
            .accessibilityLabel(state == .waiting ? "Waiting for you" : state == .working ? "Working" : "Ready for review")
    }

    @ViewBuilder private var mark: some View {
        switch state {
        case .waiting:
            Circle()
                .fill(Color.themeAccent)
                .opacity(looping && !reduceMotion ? Motion.pulseLow : 1)
                .animation(reduceMotion ? nil : .token(Motion.easeInOut, Motion.pulse / 2).repeatForever(autoreverses: true), value: looping)
        case .working where reduceMotion:
            Circle().fill(Color.themeMuted).frame(width: IconSize.dot, height: IconSize.dot)
        case .working:
            Circle()
                .trim(from: 0, to: 0.7)
                .stroke(Color.themeMuted, style: StrokeStyle(lineWidth: Stroke.ring, lineCap: .round))
                .rotationEffect(.degrees(looping ? 360 : 0))
                .animation(.linear(duration: Motion.spin).repeatForever(autoreverses: false), value: looping)
        case .review:
            Circle().fill(Color.themeText).frame(width: IconSize.dot, height: IconSize.dot)
        }
    }
}

/// A keyboard shortcut drawn as a keycap: `Kbd("⌘↩")`. Inside a primary button pass `onAccent: true`.
struct Kbd: View {
    let keys: String
    var onAccent = false

    init(_ keys: String, onAccent: Bool = false) {
        self.keys = keys
        self.onAccent = onAccent
    }

    var body: some View {
        Text(keys)
            .font(.token(TextStyle.micro))
            .monospacedDigit()
            .foregroundStyle(onAccent ? Color.themeOnAccent.opacity(0.7) : .themeMuted)
            .padding(.horizontal, Metric.kbdPad)
            .frame(minWidth: Metric.kbd, minHeight: Metric.kbd, maxHeight: Metric.kbd)
            .overlay {
                if !onAccent { RoundedRectangle(cornerRadius: Radius.xs).strokeBorder(Color.themeInputBorder, lineWidth: Stroke.hairline) }
            }
            .fixedSize()
            .accessibilityLabel("Shortcut \(keys)")
    }
}

// MARK: - Headers

/// A section header: 22 pt, `label` style (11 pt bold caps) in `text`, an optional neutral count and a short
/// detail in `muted`. Pass `isExpanded` to make it collapsible (a chevron, and a click anywhere toggles).
/// Trailing `actions` (use `HeaderAction`) appear while the header is hovered. `inset` is the leading and trailing
/// padding: `Metric.sidebarInset` in panes, 0 inside a document column that is already padded.
struct SectionHeader<Actions: View>: View {
    let title: String
    var count: Int?
    var detail: String?
    var inset: CGFloat = Metric.sidebarInset
    var isExpanded: Binding<Bool>?
    @ViewBuilder var actions: () -> Actions
    @State private var hovering = false

    var body: some View {
        HStack(spacing: Space.s) {
            if let isExpanded {
                Image(systemName: "chevron.right")
                    .font(.system(size: IconSize.small, weight: .semibold))
                    .foregroundStyle(Color.themeMuted)
                    .rotationEffect(.degrees(isExpanded.wrappedValue ? 90 : 0))
                    .animation(.token(Motion.easeOut, Motion.disclosure), value: isExpanded.wrappedValue)
                    .frame(width: IconSize.small)
            }
            Text(title).textStyle(TextStyle.label).foregroundStyle(Color.themeText).lineLimit(1).layoutPriority(1)
            if let count { CountBadge(count: count).tip(TipText.badge(count, of: "item", meaning: "In " + title)) }
            if let detail { Text(detail).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1) }
            Spacer(minLength: Space.s)
            HStack(spacing: Space.xxs) { actions() }
                .opacity(hovering ? 1 : 0)
                .animation(.linear(duration: Motion.reveal), value: hovering)
        }
        .padding(.horizontal, inset)
        .frame(height: Metric.sectionHeader)
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { isExpanded?.wrappedValue.toggle() }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isHeader)
    }
}

extension SectionHeader where Actions == EmptyView {
    init(_ title: String, count: Int? = nil, detail: String? = nil, inset: CGFloat = Metric.sidebarInset, isExpanded: Binding<Bool>? = nil) {
        self.init(title: title, count: count, detail: detail, inset: inset, isExpanded: isExpanded) { EmptyView() }
    }
}

/// An icon-only action in a `SectionHeader`: a 13 pt glyph in a 20 pt hit box, `muted`, `text` under the pointer.
struct HeaderAction: View {
    let symbol: String
    let label: String
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: IconSize.glyph))
                .foregroundStyle(hovering ? Color.themeText : .themeMuted)
                .frame(width: Metric.headerAction, height: Metric.headerAction)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .tip(label)
        .accessibilityLabel(label)
    }
}

/// The top of an overview screen (Pull requests): a `display` title in `strong`, an optional
/// `reading` subtitle in `muted`, and optional trailing content (a loading spinner, one ghost button).
struct ScreenHeader<Trailing: View>: View {
    let title: String
    var subtitle: String?
    @ViewBuilder var trailing: () -> Trailing

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            HStack(alignment: .firstTextBaseline, spacing: Space.m) {
                Text(title).textStyle(TextStyle.display).foregroundStyle(Color.themeStrong).accessibilityAddTraits(.isHeader)
                Spacer(minLength: Space.m)
                trailing()
            }
            if let subtitle {
                Text(subtitle).textStyle(TextStyle.reading).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

extension ScreenHeader where Trailing == EmptyView {
    init(_ title: String, subtitle: String? = nil) {
        self.init(title: title, subtitle: subtitle) { EmptyView() }
    }
}

// MARK: - Tabs, rows and rules

/// Text tabs instead of a system segmented control: `callout` medium labels, `muted` or `text` when selected,
/// with a 2 pt indicator under the selected one. No fills, no accent.
struct TextTabs<Value: Hashable>: View {
    @Binding var selection: Value
    let items: [(value: Value, title: String)]

    var body: some View {
        HStack(spacing: Space.l) {
            ForEach(items.indices, id: \.self) { index in
                let item = items[index]
                let selected = item.value == selection
                Button { selection = item.value } label: {
                    Text(item.title)
                        .textStyle(TextStyle.callout.weight(.medium))
                        .foregroundStyle(selected ? Color.themeText : .themeMuted)
                        .frame(height: Metric.buttonCompact)
                        .overlay(alignment: .bottom) {
                            if selected { Capsule().fill(Color.themeText).frame(width: IconSize.box, height: Stroke.indicator) }
                        }
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
    }
}

/// The fill behind a row in each state: `hover` under the pointer, `selection` when selected or pressed, and a
/// one-point `focusRing` inset when it has keyboard focus. Nothing else decorates a row. Fill changes are instant.
/// Most rows use the `.flatRow(…)` modifier, which tracks the pointer for you.
struct RowBackground: View {
    var selected = false
    var hovered = false
    var pressed = false
    var focused = false
    /// 0 for full-bleed sidebar rows; `Radius.m` for rows in a document column.
    var radius: CGFloat = 0

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: radius)
        shape
            .fill(selected || pressed ? Color.themeSelection : hovered ? Color.themeHover : Color.clear)
            .overlay { if focused { shape.strokeBorder(Color.themeFocusRing, lineWidth: Stroke.hairline) } }
    }
}

extension View {
    /// Makes this a row with the standard hover, selection and focus fills. With no arguments it is a sidebar row:
    /// the fill is rounded and stays `Metric.rowFillInset` in from the pane's edges. In a document column pass
    /// `outdent: Metric.rowOutdent` and `radius: Radius.m`: the fill reaches past the text, the text stays on the column edge.
    func flatRow(selected: Bool = false, focused: Bool = false, outdent: CGFloat = 0, radius: CGFloat = 0) -> some View {
        modifier(FlatRow(selected: selected, focused: focused, outdent: outdent, radius: radius))
    }
}

private struct FlatRow: ViewModifier {
    let selected: Bool
    let focused: Bool
    let outdent: CGFloat
    let radius: CGFloat
    @State private var hovering = false

    func body(content: Content) -> some View {
        if radius == 0, outdent == 0 {
            // A sidebar row: the fill is rounded and stays in from the pane's edges; the text does not move.
            content
                .background(RowBackground(selected: selected, hovered: hovering, focused: focused, radius: Radius.m)
                    .padding(.horizontal, Metric.rowFillInset))
                .contentShape(Rectangle())
                .onHover { hovering = $0 }
        } else {
            content
                .padding(.horizontal, outdent)
                .background(RowBackground(selected: selected, hovered: hovering, focused: focused, radius: radius))
                .padding(.horizontal, -outdent)
                .contentShape(Rectangle())
                .onHover { hovering = $0 }
        }
    }
}

/// A one-point rule in `border`. Use instead of `Divider()`, which draws in a system colour.
struct Hairline: View {
    var body: some View {
        Rectangle().fill(Color.themeBorder).frame(height: Stroke.hairline)
    }
}

/// A tick box in the theme's own colours, never the system accent: empty, ticked, or a dash for a partly ticked group
/// (the Commit tool window's files, Rename's places).
struct TickBox: View {
    let state: CommitPlan.Tick
    let label: String
    let toggle: () -> Void

    var body: some View {
        Button(action: toggle) {
            ZStack {
                RoundedRectangle(cornerRadius: Radius.xs).fill(state == .none ? Color.clear : Color.themeControl)
                RoundedRectangle(cornerRadius: Radius.xs).strokeBorder(Color.themeInputBorder, lineWidth: Stroke.hairline)
                switch state {
                case .all:
                    Image(systemName: "checkmark").font(.system(size: Metric.tickGlyph, weight: .bold)).foregroundStyle(Color.themeStrong)
                case .some:
                    Capsule().fill(Color.themeStrong).frame(width: Metric.tickDash, height: Stroke.indicator)
                case .none:
                    EmptyView()
                }
            }
            .frame(width: Metric.tickBox, height: Metric.tickBox)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityValue(state == .all ? "ticked" : state == .some ? "partly ticked" : "not ticked")
    }
}

// MARK: - Empty states

/// What a pane shows when it has nothing: a 28 pt glyph in `muted`, a `title3` title in `strong`, a short
/// `body` explanation in `muted` (at most 360 pt wide), and optionally one secondary button with its shortcut.
struct EmptyState: View {
    struct Action {
        let title: String
        var keys: String?
        let perform: () -> Void
    }

    let symbol: String
    let title: String
    var detail: String?
    var action: Action?

    var body: some View {
        VStack(spacing: 0) {
            Image(systemName: symbol).font(.system(size: IconSize.empty)).foregroundStyle(Color.themeMuted).accessibilityHidden(true)
            Text(title).textStyle(TextStyle.title3).foregroundStyle(Color.themeStrong).padding(.top, Space.m)
            if let detail {
                Text(detail)
                    .textStyle(TextStyle.body)
                    .foregroundStyle(Color.themeMuted)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: Metric.emptyStateWidth)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, Space.xs)
            }
            if let action {
                Button(action: action.perform) {
                    HStack(spacing: Space.s) {
                        Text(action.title)
                        if let keys = action.keys { Kbd(keys) }
                    }
                }
                .buttonStyle(.flat(.secondary))
                .padding(.top, Space.xl)
            }
        }
        .padding(Space.x3)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

// MARK: - AppKit

/// The flat button in AppKit, with the same kinds, sizes and colours as `FlatButtonStyle`. It draws itself, so it
/// looks the same in a background window; `keyEquivalent`, target-action and accessibility work as for any NSButton.
final class FlatButton: NSButton {
    var kind: FlatButtonStyle.Kind { didSet { needsDisplay = true } }
    var size: FlatButtonStyle.Size { didSet { invalidateIntrinsicContentSize(); needsDisplay = true } }
    private var symbol: NSImage?
    /// The symbol is Claude's sparkle, drawn in the accent (the AppKit `ClaudeMark`).
    private let marksClaude: Bool
    private var hovering = false { didSet { if hovering != oldValue { needsDisplay = true } } }

    /// A button with a title, an SF Symbol, or both. An icon-only button needs `title` too: it becomes the tooltip
    /// and the accessibility label. `claude: true` marks an action Claude carries out with the accent sparkle
    /// in place of a symbol; use it on secondary and ghost buttons, never to fill a button with the accent.
    init(title: String, symbol: String? = nil, claude: Bool = false, kind: FlatButtonStyle.Kind = .secondary, size: FlatButtonStyle.Size = .regular, target: AnyObject?, action: Selector?) {
        self.kind = kind
        self.size = size
        marksClaude = claude
        super.init(frame: .zero)
        self.symbol = claude
            ? NSImage(systemSymbolName: "sparkle", accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .semibold))
            : symbol.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: title) }?.withSymbolConfiguration(.init(pointSize: IconSize.glyph, weight: .regular))
        self.title = size == .icon ? "" : title
        self.target = target
        self.action = action
        isBordered = false
        setButtonType(.momentaryPushIn)
        focusRingType = .none
        if size == .icon {
            toolTip = title
            setAccessibilityLabel(title)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var intrinsicContentSize: NSSize {
        guard size != .icon else { return NSSize(width: Metric.buttonCompact, height: Metric.buttonCompact) }
        return NSSize(width: (contentWidth + size.padding * 2).rounded(.up), height: size.height)
    }

    private var labelFont: NSFont { Theme.font(size.text) }
    private var contentWidth: CGFloat {
        let text = title.isEmpty ? 0 : (title as NSString).size(withAttributes: [.font: labelFont]).width
        let image = symbol?.size.width ?? 0
        return text + image + (text > 0 && image > 0 ? gap : 0)
    }

    /// Between the symbol and the title; the small Claude mark sits closer, as `ClaudeMark` does in SwiftUI.
    private var gap: CGFloat { marksClaude ? Space.xs : Space.s }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    override func becomeFirstResponder() -> Bool {
        needsDisplay = true
        return super.becomeFirstResponder()
    }

    override func resignFirstResponder() -> Bool {
        needsDisplay = true
        return super.resignFirstResponder()
    }

    override func draw(_ dirtyRect: NSRect) {
        let colours = ButtonColours(kind, enabled: isEnabled, hovered: hovering, pressed: isHighlighted)
        let shape = NSBezierPath(roundedRect: bounds, xRadius: Radius.m, yRadius: Radius.m)
        colours.fill.setFill()
        shape.fill()
        if window?.firstResponder === self {
            Theme.focusRing.setStroke()
            let ring = NSBezierPath(roundedRect: bounds.insetBy(dx: Stroke.hairline / 2, dy: Stroke.hairline / 2), xRadius: Radius.m, yRadius: Radius.m)
            ring.lineWidth = Stroke.hairline
            ring.stroke()
        }

        var x = (bounds.width - contentWidth) / 2
        if let symbol {
            let rect = NSRect(x: x, y: (bounds.height - symbol.size.height) / 2, width: symbol.size.width, height: symbol.size.height)
            let tint = marksClaude && isEnabled && kind != .primary ? Theme.accent : colours.text
            NSImage(size: symbol.size, flipped: false) { frame in
                symbol.draw(in: frame)
                tint.set()
                frame.fill(using: .sourceAtop)
                return true
            }.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
            x += symbol.size.width + gap
        }
        if !title.isEmpty {
            let text = NSAttributedString(string: title, attributes: [.font: labelFont, .foregroundColor: colours.text])
            let height = text.size().height
            text.draw(at: NSPoint(x: x, y: (bounds.height - height) / 2))
        }
    }
}

/// A keyboard shortcut drawn as a keycap, in AppKit. Same look as `Kbd`.
final class KbdView: NSView {
    var keys: String { didSet { invalidateIntrinsicContentSize(); needsDisplay = true } }
    var onAccent: Bool { didSet { needsDisplay = true } }

    init(_ keys: String, onAccent: Bool = false) {
        self.keys = keys
        self.onAccent = onAccent
        super.init(frame: .zero)
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
        setAccessibilityLabel("Shortcut \(keys)")
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private var attributes: [NSAttributedString.Key: Any] {
        [.font: Theme.font(TextStyle.micro, tabular: true), .foregroundColor: onAccent ? Theme.onAccent.withAlphaComponent(0.7) : Theme.muted]
    }

    override var intrinsicContentSize: NSSize {
        let width = (keys as NSString).size(withAttributes: attributes).width + Metric.kbdPad * 2
        return NSSize(width: max(Metric.kbd, width.rounded(.up)), height: Metric.kbd)
    }

    override func draw(_ dirtyRect: NSRect) {
        if !onAccent {
            let inset = Stroke.hairline / 2
            let cap = NSBezierPath(roundedRect: bounds.insetBy(dx: inset, dy: inset), xRadius: Radius.xs, yRadius: Radius.xs)
            cap.lineWidth = Stroke.hairline
            Theme.inputBorder.setStroke()
            cap.stroke()
        }
        let size = (keys as NSString).size(withAttributes: attributes)
        (keys as NSString).draw(at: NSPoint(x: (bounds.width - size.width) / 2, y: (bounds.height - size.height) / 2), withAttributes: attributes)
    }
}

/// A flat single-line text field: a `fill` (default `raised`), a one-point `inputBorder` outline that brightens
/// while you type, `Radius.s` corners, no system focus ring and theme-coloured selection.
/// Configure the text through `field` (its target, action and delegate work as usual).
final class FlatTextField: NSView {
    let field: NSTextField = EditingAwareField()
    var fill: NSColor = Theme.raised { didSet { needsDisplay = true } }
    var radius: CGFloat = Radius.s { didSet { needsDisplay = true } }
    private var editing = false { didSet { needsDisplay = true } }

    init(placeholder: String, style: TextSpec = TextStyle.body) {
        super.init(frame: .zero)
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = Theme.font(style)
        field.textColor = Theme.text
        field.placeholderAttributedString = NSAttributedString(string: placeholder, attributes: [.font: Theme.font(style), .foregroundColor: Theme.faint])
        field.cell?.isScrollable = true
        field.cell?.wraps = false
        (field as? EditingAwareField)?.onEditing = { [weak self] in self?.editing = $0 }
        field.translatesAutoresizingMaskIntoConstraints = false
        addSubview(field)
        NSLayoutConstraint.activate([
            field.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Space.m),
            field.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Space.m),
            field.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var intrinsicContentSize: NSSize { NSSize(width: NSView.noIntrinsicMetric, height: Metric.field) }

    override func draw(_ dirtyRect: NSRect) {
        let inset = Stroke.hairline / 2
        let shape = NSBezierPath(roundedRect: bounds.insetBy(dx: inset, dy: inset), xRadius: radius, yRadius: radius)
        fill.setFill()
        shape.fill()
        (editing ? Theme.inputBorderFocused : Theme.inputBorder).setStroke()
        shape.lineWidth = Stroke.hairline
        shape.stroke()
    }

    /// Clicking the padding around the text still starts typing.
    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(field)
    }
}

/// Tells its container when typing starts and ends, and gives the shared field editor the theme's selection colours.
private final class EditingAwareField: NSTextField {
    var onEditing: ((Bool) -> Void)?

    override func becomeFirstResponder() -> Bool {
        let became = super.becomeFirstResponder()
        if became {
            if let editor = currentEditor() as? NSTextView { Theme.style(editor) }
            onEditing?(true)
        }
        return became
    }

    override func textDidEndEditing(_ notification: Notification) {
        super.textDidEndEditing(notification)
        onEditing?(false)
    }
}

/// The glass edge: a hairline round a rounded shape, lit from above (lighter at the top, fading to the bottom), as
/// JetBrains draws its islands. It lies over its view's content, takes no clicks, and redraws in the right appearance.
final class GlassEdgeView: NSView {
    let radius: CGFloat
    let top: NSColor
    let bottom: NSColor

    init(radius: CGFloat, top: NSColor = Theme.edgeTop, bottom: NSColor = Theme.edgeBottom) {
        self.radius = radius
        self.top = top
        self.bottom = bottom
        super.init(frame: .zero)
        wantsLayer = true
        // Above whatever the view adds later, so the edge is never covered.
        layer?.zPosition = 1000
        autoresizingMask = [.width, .height]
        setAccessibilityElement(false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        let outer = NSBezierPath(roundedRect: bounds, xRadius: radius, yRadius: radius)
        let width = Stroke.hairline
        let inner = NSBezierPath(roundedRect: bounds.insetBy(dx: width, dy: width), xRadius: max(radius - width, 0), yRadius: max(radius - width, 0))
        outer.append(inner)
        outer.windingRule = .evenOdd
        outer.addClip()
        // Flipped: angle 90 runs from the top edge down.
        NSGradient(starting: top, ending: bottom)?.draw(in: bounds, angle: 90)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }
}

extension NSView {
    /// Lays a glass edge over the view, in its bounds.
    func addGlassEdge(radius: CGFloat, top: NSColor = Theme.edgeTop, bottom: NSColor = Theme.edgeBottom) {
        subviews.compactMap { $0 as? GlassEdgeView }.forEach { $0.removeFromSuperview() }
        let edge = GlassEdgeView(radius: radius, top: top, bottom: bottom)
        edge.frame = bounds
        addSubview(edge)
    }
}

extension View {
    /// The glass edge of a floating panel, in SwiftUI: the hairline, lit from above.
    func glassEdge(cornerRadius: CGFloat, style: RoundedCornerStyle = .circular) -> some View {
        overlay(RoundedRectangle(cornerRadius: cornerRadius, style: style).strokeBorder(Color.themeRaisedEdge, lineWidth: Stroke.hairline))
    }
}
