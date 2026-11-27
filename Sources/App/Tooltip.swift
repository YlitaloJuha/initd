import AppKit
import SwiftUI

/// Tooltips of our own: a short line and, when the control runs a menu command, that command's shortcut as
/// keycaps. The keys are read from the menu item with the same action, so a tooltip never names a shortcut the menu
/// does not have.
///
/// When they show is `TooltipTiming` (Core): a wind-up of rest on the control when cold, a short dwell while warm,
/// a short linger after the pointer leaves, and cold at once on any click, key or scroll. Every move on a control
/// restarts its wait, so passing over controls (or over icons that appear in a row as the pointer moves down a list)
/// shows nothing. `-tipLog <file>` writes each wait, show and hide with its time.
@MainActor
final class Tooltips {
    static let shared = Tooltips()

    private var panel: NSPanel?
    /// The tooltip waiting for the pointer to rest.
    private var pending: DispatchWorkItem?
    /// The hide after a shown tooltip's control was left.
    private var lingering: DispatchWorkItem?
    /// The view whose tooltip shows or waits; another view's exit does not hide it.
    private weak var owner: NSView?
    /// The view whose tooltip is on screen, lingering included.
    private weak var shownFor: NSView?
    private var timing = TooltipTiming()
    private let log: FileHandle?

    private init() {
        if let path = UserDefaults.standard.string(forKey: "tipLog") {
            FileManager.default.createFile(atPath: path, contents: nil)
            log = FileHandle(forWritingAtPath: path)
        } else {
            log = nil
        }
        // Always on, not only while a tooltip shows: a click just after one went must make it cold too.
        NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .keyDown, .scrollWheel]) { [weak self] event in
            self?.relax()
            return event
        }
    }

    private static var now: TimeInterval { ProcessInfo.processInfo.systemUptime }

    /// The keys of the menu command that runs `action`, as keycaps ("⇧", "⌘", "P"); empty when it has no shortcut.
    static func keys(for action: Selector) -> [String] {
        func find(_ menu: NSMenu?) -> NSMenuItem? {
            for item in menu?.items ?? [] {
                if item.action == action, !item.keyEquivalent.isEmpty { return item }
                if let found = find(item.submenu) { return found }
            }
            return nil
        }
        return find(NSApp.mainMenu).map(MainWindowController.keys(of:)) ?? []
    }

    /// The pointer entered, moved on, or left a control. Called for every move, so the wait counts from rest.
    func hovering(_ inside: Bool, view: NSView, text: String, keys: [String]) {
        if inside {
            // Its tooltip is up: moving about on the control changes nothing (and coming back stops the linger).
            if shownFor === view, panel?.isVisible == true {
                lingering?.cancel()
                lingering = nil
                owner = view
                return
            }
            schedule(text: text, keys: keys, over: view)
        } else if owner === view {
            leave()
        }
    }

    /// Starts (or restarts) the wait for the pointer to rest on `view`.
    private func schedule(text: String, keys: [String], over view: NSView) {
        guard !text.isEmpty else { return }
        pending?.cancel()
        // A tooltip still lingering from the control before stays up until this one replaces it (or this control is
        // left too): no gap between them, and its hide must not drop this one's wait.
        lingering?.cancel()
        lingering = nil
        let delay = timing.delay(at: Self.now)
        if owner !== view { write(String(format: "wait %.2f %@", delay, text)) } // once per control, not per move
        owner = view
        let work = DispatchWorkItem { [weak self, weak view] in
            guard let self, let view, self.owner === view else { return }
            self.show(text: text, keys: keys, over: view)
        }
        pending = work
        DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
    }

    /// The pointer left its control: a waiting tooltip is dropped; a shown one stays `linger` longer, unless
    /// another control's tooltip takes its place first.
    private func leave() {
        pending?.cancel()
        pending = nil
        owner = nil
        guard panel?.isVisible == true, lingering == nil else { return }
        lingering?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.hide() }
        lingering = work
        DispatchQueue.main.asyncAfter(deadline: .now() + TooltipTiming.linger, execute: work)
    }

    /// Puts the tooltip away now; tooltips stay warm for a moment.
    func hide() {
        pending?.cancel()
        pending = nil
        lingering?.cancel()
        lingering = nil
        owner = nil
        guard panel?.isVisible == true else { return }
        panel?.orderOut(nil)
        shownFor = nil
        timing.hidden(at: Self.now)
        write("hide")
    }

    /// A click, a key or a scroll: the user is getting on with something else. Away, and cold at once.
    func relax() {
        let wasWarm = timing.isWarm(at: Self.now)
        hide()
        timing.relax()
        if wasWarm { write("relax") }
    }

    /// A line of its own in the `-tipLog` file (the `tipwalk` launch action marks its steps with it).
    func note(_ text: String) { write("· " + text) }

    private func write(_ event: String) {
        guard let log else { return }
        log.write(Data(String(format: "%.3f %@\n", Self.now, event).utf8))
    }

    private func show(text: String, keys: [String], over view: NSView) {
        guard let window = view.window, window.isVisible else { return }
        let panel = self.panel ?? makePanel()
        self.panel = panel
        let host = NSHostingView(rootView: TooltipView(text: text, keys: keys))
        host.appearance = Theme.appearance
        panel.contentView = host
        let size = host.fittingSize
        let anchor = window.convertToScreen(view.convert(view.bounds, to: nil))
        let screen = (window.screen ?? NSScreen.main)?.visibleFrame ?? anchor
        // Below the control, centred on it; above it when there is no room below; always on the screen.
        var origin = NSPoint(x: anchor.midX - size.width / 2, y: anchor.minY - Space.xs - size.height)
        if origin.y < screen.minY { origin.y = anchor.maxY + Space.xs }
        origin.x = min(max(origin.x, screen.minX + Space.xs), screen.maxX - size.width - Space.xs)
        panel.setFrame(NSRect(origin: origin, size: size), display: true)
        panel.orderFront(nil)
        // It takes the place of one still lingering from the control before.
        lingering?.cancel()
        lingering = nil
        shownFor = view
        timing.shown()
        write("show " + text)
    }

    private func makePanel() -> NSPanel {
        let panel = NSPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.level = .popUpMenu
        panel.ignoresMouseEvents = true
        panel.isReleasedWhenClosed = false
        panel.collectionBehavior = [.transient, .ignoresCycle, .fullScreenAuxiliary]
        return panel
    }
}

/// What a tooltip shows: the line, then the shortcut's keys, one keycap each.
struct TooltipView: View {
    let text: String
    let keys: [String]

    private var textWidth: CGFloat {
        let line = (text as NSString).size(withAttributes: [.font: Theme.font(TextStyle.callout)]).width
        return min(line.rounded(.up) + 1, Metric.tooltipWidth)
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.m) {
            Text(text)
                .textStyle(TextStyle.callout)
                .foregroundStyle(Color.themeText)
                // As wide as the line, up to `tooltipWidth`; a longer one wraps and the tooltip grows down.
                .frame(width: textWidth, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
            if !keys.isEmpty {
                HStack(spacing: Space.xxs) {
                    ForEach(keys.indices, id: \.self) { Kbd(keys[$0]) }
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Shortcut " + keys.joined())
            }
        }
        .padding(.horizontal, Space.m)
        .padding(.vertical, Space.s)
        .background(RoundedRectangle(cornerRadius: Radius.l).fill(Color.themeRaised))
        .overlay(RoundedRectangle(cornerRadius: Radius.l).strokeBorder(Color.themeInputBorder, lineWidth: Stroke.hairline))
        .fixedSize()
    }
}

extension View {
    /// Our tooltip: `text` and, when `action` is a menu command with a shortcut, its keys as keycaps. Also read by
    /// VoiceOver as the control's help.
    func tip(_ text: String, action: Selector? = nil) -> some View {
        modifier(TipModifier(text: text, action: action))
    }
}

private struct TipModifier: ViewModifier {
    let text: String
    let action: Selector?
    @State private var anchor = AnchorBox()

    func body(content: Content) -> some View {
        content
            .background(MenuAnchor(box: anchor))
            // Every move, not only entering: the wait counts from the pointer resting (`TooltipTiming`).
            .onContinuousHover { phase in
                guard let view = anchor.view else { return }
                let inside: Bool
                switch phase {
                case .active: inside = true
                case .ended: inside = false
                }
                Tooltips.shared.hovering(inside, view: view, text: text, keys: inside ? action.map(Tooltips.keys(for:)) ?? [] : [])
            }
            .accessibilityHint(text)
    }
}

extension NSView {
    /// Our tooltip on an AppKit view: `text` and, when `action` is a menu command with a shortcut, its keys.
    /// Replaces the view's own `toolTip`.
    func addTip(_ text: String, action: Selector? = nil) {
        toolTip = nil
        subviews.compactMap { $0 as? TipZone }.forEach { $0.removeFromSuperview() }
        let zone = TipZone(text: text, action: action)
        zone.frame = bounds
        zone.autoresizingMask = [.width, .height]
        addSubview(zone)
        setAccessibilityHelp(text)
    }
}

/// An invisible layer over a view that notices the pointer for `Tooltips` and lets every click through.
private final class TipZone: NSView {
    let text: String
    let action: Selector?

    init(text: String, action: Selector?) {
        self.text = text
        self.action = action
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        // Moves too, so the wait counts from the pointer resting (`TooltipTiming`).
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .mouseMoved, .activeInActiveApp, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) {
        Tooltips.shared.hovering(true, view: self, text: text, keys: action.map(Tooltips.keys(for:)) ?? [])
    }

    override func mouseMoved(with event: NSEvent) {
        Tooltips.shared.hovering(true, view: self, text: text, keys: action.map(Tooltips.keys(for:)) ?? [])
    }

    override func mouseExited(with event: NSEvent) {
        Tooltips.shared.hovering(false, view: self, text: text, keys: [])
    }
}
