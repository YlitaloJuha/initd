import AppKit
import SwiftUI

/// The look: flat and neutral, like a code editor. No translucency, no tint from the wallpaper,
/// one warm accent reserved for Claude and for things that need you. Dark is the default; every colour
/// also has a light value so the same views work in both.
enum Theme {
    static let background = dynamic(dark: 0x1F1F1F, light: 0xFFFFFF) // editor
    static let side = dynamic(dark: 0x181818, light: 0xF8F8F8) // sidebar, title bar, panels
    static let raised = dynamic(dark: 0x252526, light: 0xF3F3F3) // popovers, inputs
    static let border = dynamic(dark: 0x2B2B2B, light: 0xE5E5E5)
    static let inputBorder = dynamic(dark: 0x3D3D3D, light: 0xCECECE)
    static let selection = dynamic(dark: 0x2F3133, light: 0xE8E8E8)
    static let text = dynamic(dark: 0xCCCCCC, light: 0x3B3B3B)
    static let strong = dynamic(dark: 0xE6E6E6, light: 0x1F1F1F)
    static let muted = dynamic(dark: 0x8C8C8C, light: 0x6E6E6E)
    static let faint = dynamic(dark: 0x5C5C5C, light: 0xA0A0A0)
    static let accent = dynamic(dark: 0xD97757, light: 0xC2603D)
    static let codeBackground = dynamic(dark: 0x2C2C2C, light: 0xEFEFEF)

    // Source control and diffs
    static let added = dynamic(dark: 0x8FC98F, light: 0x2C7A43)
    static let removed = dynamic(dark: 0xF08F7A, light: 0xC2391B)
    static let modified = dynamic(dark: 0xE2C08D, light: 0x8F6A1E)

    // Syntax: VS Code's Dark Modern / Light Modern token colours (their Dark+ / Light+ rules), read from the theme files.
    static let syntaxKeyword = dynamic(dark: 0xC586C0, light: 0xAF00DB) // control flow and imports: if, return, import
    static let syntaxString = dynamic(dark: 0xCE9178, light: 0xA31515)
    static let syntaxComment = dynamic(dark: 0x6A9955, light: 0x008000)
    static let syntaxNumber = dynamic(dark: 0xB5CEA8, light: 0x098658)
    static let syntaxStorage = dynamic(dark: 0x569CD6, light: 0x0000FF) // declarations and modifiers: func, let, class, public
    static let syntaxConstant = dynamic(dark: 0x569CD6, light: 0x0000FF) // true, false, nil, self; shell options
    static let syntaxFunction = dynamic(dark: 0xDCDCAA, light: 0x795E26) // function names and calls, decorators
    static let syntaxType = dynamic(dark: 0x4EC9B0, light: 0x267F99) // types and classes
    static let syntaxVariable = dynamic(dark: 0x9CDCFE, light: 0x001080) // shell, make and SCSS variables
    static let syntaxKey = dynamic(dark: 0x9CDCFE, light: 0x0451A5) // JSON keys
    static let syntaxProperty = dynamic(dark: 0x9CDCFE, light: 0xE50000) // HTML and JSX attributes, CSS properties
    static let syntaxTag = dynamic(dark: 0x569CD6, light: 0x800000) // HTML and XML tags, YAML keys, markdown headings
    static let syntaxTagPunctuation = dynamic(dark: 0x808080, light: 0x800000) // < > </ />
    static let syntaxSelector = dynamic(dark: 0xD7BA7D, light: 0x800000) // CSS selectors
    static let syntaxValue = dynamic(dark: 0xCE9178, light: 0x0451A5) // CSS values and colours
    static let syntaxAttributeValue = dynamic(dark: 0xCE9178, light: 0x0000FF) // HTML attribute values, YAML plain values
    static let syntaxEscape = dynamic(dark: 0xD7BA7D, light: 0xEE0000) // \n inside a string
    static let syntaxRegex = dynamic(dark: 0xD16969, light: 0x811F3F)
    static let syntaxListMarker = dynamic(dark: 0x6796E6, light: 0x0451A5) // markdown list and quote markers
    static let lineNumber = dynamic(dark: 0x6E7681, light: 0x6E7681) // editorLineNumber.foreground
    static let lineNumberActive = dynamic(dark: 0xCCCCCC, light: 0x171184) // editorLineNumber.activeForeground

    /// "dark" (default), "light" or "system".
    static var appearance: NSAppearance? {
        switch UserDefaults.standard.string(forKey: Settings.appearance) ?? "dark" {
        case "light": return NSAppearance(named: .aqua)
        case "system": return nil
        default: return NSAppearance(named: .darkAqua)
        }
    }

    /// Saved transcripts (RTF) keep only the plain colour that was showing when they were written.
    /// This maps such a colour back to the theme colour it came from, so it follows the appearance again.
    /// Text and fills are looked up separately: light-mode text and the dark editor background are the same grey.
    static func rethemed(_ color: NSColor, fill: Bool) -> NSColor {
        guard let plain = color.usingColorSpace(.sRGB) else { return color }
        return (fill ? fills : inks)[rgb(plain)] ?? color
    }

    private static let inks = palette([text, strong, muted, faint, accent, added, removed, modified, syntaxKeyword, syntaxString, syntaxComment, syntaxNumber])
    private static let fills = palette([background, side, raised, codeBackground, selection, border, inputBorder])

    private static func rgb(_ c: NSColor) -> UInt32 {
        UInt32((c.redComponent * 255).rounded()) << 16 | UInt32((c.greenComponent * 255).rounded()) << 8 | UInt32((c.blueComponent * 255).rounded())
    }

    private static func palette(_ colors: [NSColor]) -> [UInt32: NSColor] {
        var map: [UInt32: NSColor] = [:]
        for name in [NSAppearance.Name.darkAqua, .aqua] {
            NSAppearance(named: name)?.performAsCurrentDrawingAppearance {
                for color in colors {
                    guard let plain = color.usingColorSpace(.sRGB) else { continue }
                    if map[rgb(plain)] == nil { map[rgb(plain)] = color }
                }
            }
        }
        return map
    }

    private static func dynamic(dark: UInt32, light: UInt32) -> NSColor {
        NSColor(name: nil) { appearance in
            let value = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? dark : light
            return NSColor(srgbRed: CGFloat((value >> 16) & 0xFF) / 255, green: CGFloat((value >> 8) & 0xFF) / 255, blue: CGFloat(value & 0xFF) / 255, alpha: 1)
        }
    }
}

/// Names of the user's settings, stored in UserDefaults.
enum Settings {
    static let appearance = "appearance"
    static let codeFont = "codeFont" // a font family name; empty means the system monospaced font
    static let serifReplies = "serifReplies"
    static let model = "model" // empty means Claude Code's own default
    /// When true, sessions started by initd ignore Claude Code hooks, so only initd answers permission prompts.
    static let ownPrompts = "ownPermissionPrompts"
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

/// Hosts a SwiftUI pane. The window decides the pane's size, and a click acts at once even when the window
/// is not in front: opening a file from another app's window takes one click, not two.
final class PaneHost<Content: View>: NSViewController {
    private final class HostingView: NSHostingView<Content> {
        override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    }

    private let rootView: Content

    init(rootView: Content) {
        self.rootView = rootView
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func loadView() {
        let host = HostingView(rootView: rootView)
        host.sizingOptions = []
        view = host
    }
}
