import AppKit

// The one place the app uses a system material: the owner chose a frosted window frame, as the JetBrains IDEs have.
// It lives in its own file so the token rules (`TokenUsageTests`) keep banning materials everywhere else.

/// The window's frame as frosted glass: the system's blur of what lies behind the window, under the frame colour a
/// little see-through (`Theme.frameGlass`). It runs under the toolbar too; the islands sit on it, solid.
final class FrostedFrame: NSVisualEffectView {
    private let tint = FlatView(Theme.frameGlass)
    private let glow = MintGlow()

    init() {
        super.init(frame: .zero)
        blendingMode = .behindWindow
        material = .hudWindow
        // Active even when the window is not key, so the frame never changes look with focus (and pictures match).
        state = .active
        tint.autoresizingMask = [.width, .height]
        addSubview(tint)
        addSubview(glow)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func layout() {
        super.layout()
        tint.frame = bounds
        glow.frame = bounds
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        tint.needsDisplay = true
        glow.needsDisplay = true
    }
}

/// The mint detail: a radial glow from the frame's top-left corner, strongest there and gone by about half the
/// window's width. The islands cover most of it; it shows in the toolbar, the left strip and the gaps. None with
/// Reduce Transparency or Increase Contrast, where the frame is plain.
private final class MintGlow: NSView {
    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        let workspace = NSWorkspace.shared
        guard !workspace.accessibilityDisplayShouldReduceTransparency, !workspace.accessibilityDisplayShouldIncreaseContrast else { return }
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let strength = dark ? Opacity.mintGlowDark : Opacity.mintGlowLight
        let colour = Theme.mint
        guard let gradient = NSGradient(colors: [colour.withAlphaComponent(strength), colour.withAlphaComponent(strength * 0.35), colour.withAlphaComponent(0)],
                                        atLocations: [0, 0.45, 1], colorSpace: .sRGB) else { return }
        let reach = max(bounds.width * Metric.mintGlowReach, Metric.windowMin.width * Metric.mintGlowReach)
        gradient.draw(fromCenter: .zero, radius: 0, toCenter: .zero, radius: reach, options: [])
    }
}
