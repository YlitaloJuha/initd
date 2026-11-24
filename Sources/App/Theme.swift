import AppKit
import SwiftUI

/// The look: flat, neutral black, like a dark code editor. No translucency, no tint from the wallpaper,
/// one warm accent reserved for Claude and for things that need you.
enum Theme {
    static let background = NSColor(srgbRed: 0x1F / 255, green: 0x1F / 255, blue: 0x1F / 255, alpha: 1) // editor
    static let side = NSColor(srgbRed: 0x18 / 255, green: 0x18 / 255, blue: 0x18 / 255, alpha: 1) // sidebar, title bar, panels
    static let raised = NSColor(srgbRed: 0x25 / 255, green: 0x25 / 255, blue: 0x26 / 255, alpha: 1) // popovers, inputs
    static let border = NSColor(srgbRed: 0x2B / 255, green: 0x2B / 255, blue: 0x2B / 255, alpha: 1)
    static let selection = NSColor(srgbRed: 0x2F / 255, green: 0x31 / 255, blue: 0x33 / 255, alpha: 1)
    static let text = NSColor(srgbRed: 0xCC / 255, green: 0xCC / 255, blue: 0xCC / 255, alpha: 1)
    static let strong = NSColor(srgbRed: 0xE6 / 255, green: 0xE6 / 255, blue: 0xE6 / 255, alpha: 1)
    static let muted = NSColor(srgbRed: 0x8C / 255, green: 0x8C / 255, blue: 0x8C / 255, alpha: 1)
    static let faint = NSColor(srgbRed: 0x5C / 255, green: 0x5C / 255, blue: 0x5C / 255, alpha: 1)
    static let accent = NSColor(srgbRed: 0xD9 / 255, green: 0x77 / 255, blue: 0x57 / 255, alpha: 1)

    static let appearance = NSAppearance(named: .darkAqua)
}

extension Color {
    static let themeBackground = Color(nsColor: Theme.background)
    static let themeSide = Color(nsColor: Theme.side)
    static let themeRaised = Color(nsColor: Theme.raised)
    static let themeBorder = Color(nsColor: Theme.border)
    static let themeSelection = Color(nsColor: Theme.selection)
    static let themeText = Color(nsColor: Theme.text)
    static let themeMuted = Color(nsColor: Theme.muted)
    static let themeFaint = Color(nsColor: Theme.faint)
    static let themeAccent = Color(nsColor: Theme.accent)
}

/// A flat one-pixel rule in the theme's border colour.
final class RuleView: NSView {
    override var intrinsicContentSize: NSSize { NSSize(width: NSView.noIntrinsicMetric, height: 1) }

    override func draw(_ dirtyRect: NSRect) {
        Theme.border.setFill()
        bounds.fill()
    }
}

/// A view that paints one flat colour behind its content.
final class FlatView: NSView {
    var color: NSColor { didSet { needsDisplay = true } }

    init(_ color: NSColor) {
        self.color = color
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func draw(_ dirtyRect: NSRect) {
        color.setFill()
        bounds.fill()
    }
}
