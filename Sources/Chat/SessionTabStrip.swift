import AppKit

/// The sessions of the repo in front as tabs along the top of the conversation, JetBrains Air style: the reader's
/// tab strip (`TabStripView`), each tab with its session's state in place of an icon, then + for a new session (⌘N)
/// and a menu of every session, open and put aside, to reopen one. Which sessions are tabs, in what order and what
/// each says is `SessionTabs` (Sources/Core); the window controller fills the strip in and acts on it
/// (MainWindowController+Sessions.swift).
final class SessionTabStrip: NSView {
    /// A tab was clicked; ✕ (or a middle click) puts its session aside; a right click asks for its menu.
    var onSelect: ((String) -> Void)?
    var onClose: ((String) -> Void)?
    var onMenu: ((String) -> NSMenu?)?
    var onNew: (() -> Void)?
    /// The menu button at the end: open the sessions menu against it.
    var onMore: ((NSView) -> Void)?

    private(set) var tabs: [SessionTabs.Tab] = []
    private(set) var active: String?
    private let strip: TabStripView
    /// The button the sessions menu opens against.
    let more: FlatButton

    init() {
        let add = FlatButton(title: "New session", symbol: "plus", kind: .ghost, size: .icon, target: nil, action: nil)
        more = FlatButton(title: "All sessions", symbol: "ellipsis", kind: .ghost, size: .icon, target: nil, action: nil)
        strip = TabStripView(actions: [add, more], reorderable: false)
        super.init(frame: .zero)
        add.target = self
        add.action = #selector(newPressed)
        add.addTip("New session", action: #selector(MainWindowController.newSession(_:)))
        more.target = self
        more.action = #selector(morePressed)
        more.addTip("All sessions: open ones and those put aside")

        strip.onSelect = { [weak self] index in
            guard let self, let id = self.id(at: index) else { return }
            self.onSelect?(id)
        }
        strip.onClose = { [weak self] index in
            guard let self, let id = self.id(at: index) else { return }
            self.onClose?(id)
        }
        strip.onMenu = { [weak self] index in
            guard let self, let id = self.id(at: index) else { return nil }
            return self.onMenu?(id)
        }
        strip.translatesAutoresizingMaskIntoConstraints = false
        addSubview(strip)
        NSLayoutConstraint.activate([
            strip.topAnchor.constraint(equalTo: topAnchor),
            strip.leadingAnchor.constraint(equalTo: leadingAnchor),
            strip.trailingAnchor.constraint(equalTo: trailingAnchor),
            strip.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.tabGroup)
        setAccessibilityLabel("Sessions")
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    /// Shows these tabs, with `active` as the one in front (nil while a screen covers the conversation).
    func update(_ tabs: [SessionTabs.Tab], active: String?) {
        guard tabs != self.tabs || active != self.active else { return }
        self.tabs = tabs
        self.active = active
        refit()
    }

    /// The tabs on the strip, left to right; the others (`overflow`) are only in the ⋯ menu, for want of room.
    private(set) var shown: [String] = []
    var overflow: [String] { tabs.map(\.id).filter { !shown.contains($0) } }
    /// The room the tabs were fitted to; they are fitted again when it changes.
    private var fittedRoom: CGFloat = -1

    /// Puts on the strip the tabs that fit (`SessionTabs.fit`): shrunk to fit, the rest in the ⋯ menu, the one in front
    /// always shown. Before the first layout there is no room to go by, so every tab shows at its own width.
    private func refit() {
        let room = strip.roomForTabs
        fittedRoom = room
        let items = tabs.map(Self.item)
        let natural = items.map { Double(TabStripView.naturalWidth($0)) }
        let fit = room > 0
            ? SessionTabs.fit(natural: natural, room: Double(room), minimum: Double(Metric.sessionTabMinWidth),
                              selected: active.flatMap { id in tabs.firstIndex { $0.id == id } })
            : SessionTabs.Fit(shown: Array(items.indices), widths: natural)
        shown = fit.shown.map { tabs[$0].id }
        let fitted = zip(fit.shown, fit.widths).map { index, width -> TabStripItem in
            var item = items[index]
            item.width = CGFloat(width)
            return item
        }
        strip.update(fitted, active: active.flatMap { shown.firstIndex(of: $0) })
        let hidden = tabs.count - shown.count
        more.addTip(hidden > 0 ? "All sessions: \(hidden) more open, and those put aside" : "All sessions: open ones and those put aside")
        more.setAccessibilityValue(hidden > 0 ? "\(hidden) more open" : nil) // the label stays "All sessions" to press it by
    }

    override func layout() {
        super.layout()
        guard strip.roomForTabs != fittedRoom else { return }
        // Once the strip inside has its new width; fitting changes the tabs, which must not happen mid-layout.
        DispatchQueue.main.async { [weak self] in
            guard let self, self.strip.roomForTabs != self.fittedRoom else { return }
            self.refit()
        }
    }

    private func id(at index: Int) -> String? {
        shown.indices.contains(index) ? shown[index] : nil
    }

    private static func item(_ tab: SessionTabs.Tab) -> TabStripItem {
        var item = TabStripItem(id: tab.id, title: tab.title, tooltip: tab.tooltip, symbol: symbol(tab.kind), isPreview: false)
        item.mark = tab.mark
        item.accessibilityName = tab.label
        item.closeName = "Put aside " + tab.title
        item.truncatesTail = true
        return item
    }

    /// The icon of a quiet tab: a conversation, a branch of its own, or someone else's branch looked at.
    static func symbol(_ kind: SessionTabs.Kind) -> String {
        switch kind {
        case .plain: return "bubble.left"
        case .ownBranch: return "arrow.triangle.branch"
        case .readOnly: return "eye"
        }
    }

    @objc private func newPressed() { onNew?() }
    @objc private func morePressed() { onMore?(more) }
}

/// A session's state in the 16 pt box of a tab's icon, the marks `StatusDot` draws: an arc that turns while Claude
/// works, the accent (pulsing) while it needs you, a dot in the text colour for a result you have not read yet, and
/// one in `removed` for a turn that failed. Nothing while quiet. Reduce Motion stills them.
final class SessionStateMark: NSView {
    var state: Glim.State = .quiet { didSet { if state != oldValue { restyle() } } }
    private let shape = CAShapeLayer()

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.addSublayer(shape)
        isHidden = true
        setAccessibilityElement(false) // the tab's own label says the state
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        restyle()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        restyle()
    }

    private func restyle() {
        isHidden = state == .quiet
        guard state != .quiet, bounds.width > 0 else {
            shape.removeAllAnimations()
            return
        }
        // A new state shows at once: the layer's own implicit animations are off.
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        shape.frame = bounds
        let still = Theme.reduceMotion
        var spins = false
        var pulses = false
        effectiveAppearance.performAsCurrentDrawingAppearance {
            switch state {
            case .working where still: fill(IconSize.dot, Theme.muted)
            case .working:
                ring(IconSize.stateDot, Theme.muted)
                spins = true
            case .needsYou:
                fill(IconSize.stateDot, Theme.accent)
                pulses = !still
            case .ready: fill(IconSize.dot, Theme.text)
            case .failed, .quiet: fill(IconSize.stateDot, Theme.removed)
            }
        }
        animate("spin", spins) {
            let turn = CABasicAnimation(keyPath: "transform.rotation.z")
            turn.fromValue = 0
            turn.toValue = -2 * Double.pi // clockwise, as `StatusDot` turns
            turn.duration = Motion.spin
            return turn
        }
        animate("pulse", pulses) {
            let pulse = CABasicAnimation(keyPath: "opacity")
            pulse.fromValue = 1
            pulse.toValue = Motion.pulseLow
            pulse.duration = Motion.pulse / 2
            pulse.autoreverses = true
            pulse.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            return pulse
        }
    }

    private func circle(_ side: CGFloat) -> CGPath {
        CGPath(ellipseIn: CGRect(x: bounds.midX - side / 2, y: bounds.midY - side / 2, width: side, height: side), transform: nil)
    }

    private func fill(_ side: CGFloat, _ colour: NSColor) {
        shape.path = circle(side)
        shape.fillColor = colour.cgColor
        shape.strokeColor = nil
        shape.strokeEnd = 1
    }

    /// Seven tenths of a ring, so its turning shows.
    private func ring(_ side: CGFloat, _ colour: NSColor) {
        shape.path = circle(side - Stroke.ring)
        shape.fillColor = nil
        shape.strokeColor = colour.cgColor
        shape.lineWidth = Stroke.ring
        shape.lineCap = .round
        shape.strokeEnd = 0.7
    }

    /// Keeps a running animation going across restyles (so a layout pass does not restart it), adds it when it is
    /// wanted and missing, and takes it off when it is not.
    private func animate(_ key: String, _ wanted: Bool, _ make: () -> CABasicAnimation) {
        if !wanted {
            shape.removeAnimation(forKey: key)
        } else if shape.animation(forKey: key) == nil {
            let animation = make()
            animation.repeatCount = .infinity
            animation.isRemovedOnCompletion = false
            shape.add(animation, forKey: key)
        }
    }
}
