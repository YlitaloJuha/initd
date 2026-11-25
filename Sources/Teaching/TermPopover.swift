import AppKit
import SwiftUI

/// The small panel that explains one glossary term: the term, its one-sentence definition, a caveat where the
/// research found one, and the source. A flat card (fill `raised`, 1 pt `inputBorder`, `Radius.l`), not a system
/// popover, so it keeps the theme's colours. It sits just below the point it was opened from and closes on Esc,
/// on a click elsewhere, or when the window moves on.
final class TermPopover {
    static let shared = TermPopover()

    private var panel: NSPanel?
    private var monitor: Any?
    private var observers: [NSObjectProtocol] = []

    /// Links inside `TermText` point here; the address names the term.
    static func url(for term: GlossaryTerm) -> URL {
        var parts = URLComponents()
        parts.scheme = "initd-term"
        parts.host = "term"
        parts.queryItems = [URLQueryItem(name: "id", value: term.id)]
        return parts.url!
    }

    static func term(for url: URL, in terms: [GlossaryTerm]) -> GlossaryTerm? {
        guard url.scheme == "initd-term",
              let id = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first(where: { $0.name == "id" })?.value
        else { return nil }
        return terms.first { $0.id == id }
    }

    /// Shows the term below `point` (screen coordinates), over `window`, or else the app window under the point.
    func show(_ term: GlossaryTerm, at point: NSPoint, in window: NSWindow? = nil) {
        close()
        // Only an ordinary document window can carry the panel: never a status item's or another panel's window,
        // whose level and appearance it would take.
        func ordinary(_ candidate: NSWindow?) -> NSWindow? {
            guard let candidate, candidate.isVisible, candidate.level == .normal, !(candidate is NSPanel) else { return nil }
            return candidate
        }
        let under = NSApp.window(withWindowNumber: NSWindow.windowNumber(at: point, belowWindowWithWindowNumber: 0))
        let parent = ordinary(window) ?? ordinary(under) ?? ordinary(NSApp.keyWindow) ?? ordinary(NSApp.mainWindow)
            ?? NSApp.windows.first { ordinary($0) != nil && $0.windowController != nil }
        let host = NSHostingView(rootView: TermCard(term: term) { [weak self] in self?.close() })
        host.appearance = parent?.effectiveAppearance ?? Theme.appearance
        let size = host.fittingSize

        let panel = TermPanel(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.isReleasedWhenClosed = false
        panel.becomesKeyOnlyIfNeeded = true
        panel.appearance = host.appearance
        panel.contentView = host
        panel.setAccessibilityLabel("Explanation of \(GlossaryTerm.bare(term.term))")

        var origin = NSPoint(x: point.x - Space.l, y: point.y - Space.s - size.height)
        if let screen = (parent?.screen ?? NSScreen.main)?.visibleFrame {
            origin.x = min(max(origin.x, screen.minX + Space.s), screen.maxX - size.width - Space.s)
            if origin.y < screen.minY + Space.s { origin.y = point.y + Space.xl } // no room below: open above
        }
        panel.setFrameOrigin(origin)
        parent?.addChildWindow(panel, ordered: .above)
        panel.alphaValue = Theme.reduceMotion ? 1 : 0
        panel.orderFront(nil)
        if !Theme.reduceMotion {
            NSAnimationContext.runAnimationGroup { context in
                context.duration = Motion.overlayIn
                context.timingFunction = Theme.timing(Motion.enter)
                panel.animator().alphaValue = 1
            }
        }
        self.panel = panel

        monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .keyDown, .scrollWheel]) { [weak self] event in
            guard let self, let panel = self.panel else { return event }
            if event.type == .keyDown {
                if event.keyCode == 53 { self.close(); return nil } // Esc
                return event
            }
            if event.window !== panel { self.close() }
            return event
        }
        for name in [NSWindow.didMoveNotification, NSWindow.didResizeNotification, NSWindow.willCloseNotification] {
            observers.append(NotificationCenter.default.addObserver(forName: name, object: parent, queue: .main) { [weak self] _ in self?.close() })
        }
    }

    func close() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        guard let panel else { return }
        self.panel = nil
        panel.parent?.removeChildWindow(panel)
        panel.orderOut(nil)
    }

    var isShowing: Bool { panel != nil }
}

/// A borderless panel that can take a click on its source link.
private final class TermPanel: NSPanel {
    override var canBecomeKey: Bool { true }
}

private struct TermCard: View {
    let term: GlossaryTerm
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            HStack(alignment: .firstTextBaseline, spacing: Space.s) {
                Text(term.term).textStyle(TextStyle.body.weight(.semibold)).foregroundStyle(Color.themeStrong)
                Spacer(minLength: Space.s)
                Text(era).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
            }
            Text(term.definition).textStyle(TextStyle.body).foregroundStyle(Color.themeText).fixedSize(horizontal: false, vertical: true)
            if let note = term.note {
                Text(note).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
            }
            if let source = term.source {
                SourceLinks(sources: [source]).padding(.top, Space.xxs)
            }
        }
        .padding(Space.l)
        .frame(width: Metric.emptyStateWidth, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: Radius.l).fill(Color.themeRaised))
        .overlay(RoundedRectangle(cornerRadius: Radius.l).strokeBorder(Color.themeInputBorder, lineWidth: Stroke.hairline))
        .onExitCommand(perform: close)
        .accessibilityElement(children: .contain)
    }

    private var era: String {
        switch term.era {
        case .classic: return "Standard"
        case .aiEra: return "AI-era term"
        case .yours: return "From your home repo"
        }
    }
}
