import AppKit
import SwiftUI

/// Tooltips of our own: a short line and, when the control runs a menu command, that command's shortcut as
/// keycaps. The keys are read from the menu item with the same action, so a tooltip never names a shortcut the menu
/// does not have. One shows after `Motion.tooltipDelay`; moving to the next control shows its tooltip at once, as
/// the system's do. Any click, key or scroll puts it away.
@MainActor
final class Tooltips {
    static let shared = Tooltips()

    private var panel: NSPanel?
    private var pending: DispatchWorkItem?
    /// The view whose tooltip shows or waits; another view's exit does not hide it.
    private weak var owner: NSView?
    private var lastShown: Date?
    private var monitor: Any?

    /// After a tooltip goes, the next shows without the wait for this long.
    private static let warm: TimeInterval = 1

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

    func hovering(_ inside: Bool, view: NSView, text: String, keys: [String]) {
        if inside {
            schedule(text: text, keys: keys, over: view)
        } else if owner === view {
            hide()
        }
    }

    private func schedule(text: String, keys: [String], over view: NSView) {
        guard !text.isEmpty else { return }
        pending?.cancel()
        owner = view
        let work = DispatchWorkItem { [weak self, weak view] in
            guard let self, let view, self.owner === view else { return }
            self.show(text: text, keys: keys, over: view)
        }
        pending = work
        let warm = lastShown.map { Date().timeIntervalSince($0) < Self.warm } ?? false
        DispatchQueue.main.asyncAfter(deadline: .now() + (warm ? 0 : Motion.tooltipDelay), execute: work)
    }

    func hide() {
        pending?.cancel()
        pending = nil
        owner = nil
        if panel?.isVisible == true { lastShown = Date() }
        panel?.orderOut(nil)
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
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
        lastShown = Date()
        if monitor == nil {
            monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .keyDown, .scrollWheel]) { [weak self] event in
                self?.hide()
                return event
            }
        }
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
            .onHover { inside in
                guard let view = anchor.view else { return }
                Tooltips.shared.hovering(inside, view: view, text: text, keys: action.map(Tooltips.keys(for:)) ?? [])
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
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) {
        Tooltips.shared.hovering(true, view: self, text: text, keys: action.map(Tooltips.keys(for:)) ?? [])
    }

    override func mouseExited(with event: NSEvent) {
        Tooltips.shared.hovering(false, view: self, text: text, keys: [])
    }
}
