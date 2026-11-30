import AppKit

// The one place the app uses a system material: the owner chose a frosted window frame, as the JetBrains IDEs have.
// It lives in its own file so the token rules (`TokenUsageTests`) keep banning materials everywhere else.

/// The window's frame as frosted glass: the system's blur of what lies behind the window, under the frame colour a
/// little see-through (`Theme.frameGlass`). It runs under the toolbar too; the islands sit on it, solid.
final class FrostedFrame: NSVisualEffectView {
    private let tint = FlatView(Theme.frameGlass)

    init() {
        super.init(frame: .zero)
        blendingMode = .behindWindow
        material = .underWindowBackground
        // Active even when the window is not key, so the frame never changes look with focus (and pictures match).
        state = .active
        tint.autoresizingMask = [.width, .height]
        addSubview(tint)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func layout() {
        super.layout()
        tint.frame = bounds
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        tint.needsDisplay = true
    }
}
