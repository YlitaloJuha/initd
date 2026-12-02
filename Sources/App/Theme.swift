import AppKit
import SwiftUI

/// The look: flat and neutral, like a code editor. No translucency, no tint from the wallpaper,
/// one warm accent reserved for Claude and for things that need you. Dark is the default; every colour
/// also has a light value so the same views work in both. The values live in `Swatch` (Sources/Core);
/// what each colour is for is documented there. Sizes, type and motion are in `Tokens.swift`.
enum Theme {
    // Surfaces
    static let background = color(Swatch.background) // editor, documents
    static let side = color(Swatch.side) // sidebar, right pane
    static let frame = color(Swatch.frame) // title bar, status bar, gaps between the islands
    static let raised = color(Swatch.raised) // composer, popovers, fields
    static let control = color(Swatch.control) // secondary buttons, tags
    static let controlHover = color(Swatch.controlHover)
    static let hover = color(Swatch.hover) // a row under the pointer
    static let selection = color(Swatch.selection) // the selected row; a pressed row or ghost button
    static let promptFill = color(Swatch.promptFill)
    static let codeBackground = color(Swatch.codeBackground)
    static let accentWash = color(Swatch.accentWash) // behind something that needs you
    static let textSelection = color(Swatch.textSelection) // selected text in every text view

    // Lines. With Increase Contrast on, borders take the field-outline value.
    static let border = color(Swatch.border, increasedContrast: Swatch.inputBorder)
    /// The toolbar's search field at rest: a faint see-through hairline over the frosted frame, a touch lighter than
    /// what is under it (darker in light), so it reads as an edge, never as a dark line. The field outline with
    /// Increase Contrast.
    static let quietBorder = NSColor(name: nil) { appearance in
        let dark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        if DisplayOptions.shared.increaseContrast(appearance) { return srgb(Swatch.inputBorder.value(dark: dark)) }
        return dark ? NSColor.white.withAlphaComponent(Opacity.quietEdgeDark) : NSColor.black.withAlphaComponent(Opacity.quietEdgeLight)
    }
    static let inputBorder = color(Swatch.inputBorder)
    static let inputBorderFocused = color(Swatch.inputBorderFocused)
    static let mint = color(Swatch.mint)
    /// The frame as frosted glass: the frame colour, a little see-through over the window's blur of what lies behind
    /// it, as the JetBrains IDEs' window frame is. Solid with Reduce Transparency or Increase Contrast.
    static let frameGlass = NSColor(name: nil) { appearance in
        let dark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let solid = DisplayOptions.shared.increaseContrast(appearance) || NSWorkspace.shared.accessibilityDisplayShouldReduceTransparency
        return srgb(Swatch.frame.value(dark: dark)).withAlphaComponent(solid ? 1 : dark ? Opacity.frameGlassDark : Opacity.frameGlassLight)
    }
    // With Increase Contrast the glass edges become one solid outline.
    static let edgeTop = color(Swatch.edgeTop, increasedContrast: Swatch.inputBorderFocused)
    static let edgeBottom = color(Swatch.edgeBottom, increasedContrast: Swatch.inputBorderFocused)
    static let raisedEdgeTop = color(Swatch.raisedEdgeTop, increasedContrast: Swatch.inputBorderFocused)
    static let raisedEdgeBottom = color(Swatch.raisedEdgeBottom, increasedContrast: Swatch.inputBorderFocused)
    static let accentBorder = color(Swatch.accentBorder)
    static let focusRing = color(Swatch.focusRing)
    static let indentGuide = color(Swatch.indentGuide)
    static let quoteBar = color(Swatch.quoteBar)

    // Text. With Increase Contrast on, faint text takes the muted value.
    static let text = color(Swatch.text)
    static let strong = color(Swatch.strong)
    static let muted = color(Swatch.muted)
    static let faint = color(Swatch.faint, increasedContrast: Swatch.muted)
    static let hint = color(Swatch.hint, increasedContrast: Swatch.faint)
    static let link = color(Swatch.link)
    static let onAccent = color(Swatch.onAccent) // text and glyphs on an accent fill

    // Accent: Claude and things that need you, nothing else
    static let accent = color(Swatch.accent)
    static let accentHover = color(Swatch.accentHover)
    static let accentPressed = color(Swatch.accentPressed)

    // Badges and file icons
    static let badge = color(Swatch.badge)
    static let onBadge = color(Swatch.onBadge)
    static let iconBlue = color(Swatch.iconBlue)
    static let iconYellow = color(Swatch.iconYellow)
    static let iconAmber = color(Swatch.iconAmber)
    static let iconPurple = color(Swatch.iconPurple)
    static let iconRed = color(Swatch.iconRed)
    static let iconGreen = color(Swatch.iconGreen)
    static let iconPink = color(Swatch.iconPink)
    static let iconSlate = color(Swatch.iconSlate)
    static let iconNeutral = color(Swatch.iconNeutral)

    // Source control and diffs
    static let added = color(Swatch.added)
    static let removed = color(Swatch.removed) // deletions and errors
    static let modified = color(Swatch.modified)

    // Syntax. Dark: JetBrains' Darcula (New UI) colours. Light: VS Code's Light Modern (its Light+ rules).
    // Darcula's keyword orange appears only inside code, never on interface.
    static let syntaxKeyword = dynamic(dark: 0xCF8E6D, light: 0xAF00DB) // control flow and imports: if, return, import
    static let syntaxString = dynamic(dark: 0x6AAB73, light: 0xA31515)
    static let syntaxComment = dynamic(dark: 0x7A7E85, light: 0x008000)
    static let syntaxNumber = dynamic(dark: 0x2AACB8, light: 0x098658)
    static let syntaxStorage = dynamic(dark: 0xCF8E6D, light: 0x0000FF) // declarations and modifiers: func, let, class, public
    static let syntaxConstant = dynamic(dark: 0xCF8E6D, light: 0x0000FF) // true, false, nil, self; shell options
    static let syntaxFunction = dynamic(dark: 0x56A8F5, light: 0x795E26) // function names and calls, decorators
    static let syntaxType = dynamic(dark: 0x16BAAC, light: 0x267F99) // types and classes
    static let syntaxVariable = dynamic(dark: 0xC77DBB, light: 0x001080) // shell, make and SCSS variables
    static let syntaxKey = dynamic(dark: 0xC77DBB, light: 0x0451A5) // JSON keys
    static let syntaxProperty = dynamic(dark: 0xBABABA, light: 0xE50000) // HTML and JSX attributes, CSS properties
    static let syntaxTag = dynamic(dark: 0xD5B778, light: 0x800000) // HTML and XML tags, YAML keys, markdown headings
    static let syntaxTagPunctuation = dynamic(dark: 0xD5B778, light: 0x800000) // < > </ />
    static let syntaxSelector = dynamic(dark: 0xD5B778, light: 0x800000) // CSS selectors
    static let syntaxValue = dynamic(dark: 0x6AAB73, light: 0x0451A5) // CSS values and colours
    static let syntaxAttributeValue = dynamic(dark: 0x6AAB73, light: 0x0000FF) // HTML attribute values, YAML plain values
    static let syntaxEscape = dynamic(dark: 0xCF8E6D, light: 0xEE0000) // \n inside a string
    static let syntaxRegex = dynamic(dark: 0x42C3D4, light: 0x811F3F)
    static let syntaxListMarker = dynamic(dark: 0x56A8F5, light: 0x0451A5) // markdown list and quote markers
    static let lineNumber = dynamic(dark: 0x6F737A, light: 0x6E7681) // the gutter's line numbers
    static let lineNumberActive = dynamic(dark: 0xA1A3AB, light: 0x171184) // the caret's line number
    static let bracketMatch = dynamic(dark: 0x3B514D, light: 0xD2E8D6) // the bracket beside the caret and its partner (Darcula's)
    static let foldPlaceholder = dynamic(dark: 0x393B40, light: 0xE4E6EB) // behind a folded region's `{…}` (JetBrains' folded text)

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
    /// Colours from earlier builds map to the token that replaced them (`SavedColour.legacyInks`, `legacyFills`).
    /// Text and fills are looked up separately: light-mode `strong` and the dark editor background are the same grey.
    static func rethemed(_ color: NSColor, fill: Bool) -> NSColor {
        guard let plain = color.usingColorSpace(.sRGB) else { return color }
        return (fill ? fills : inks)[rgb(plain)] ?? color
    }

    private static let inks = saved(
        SavedColour.inks.map { ($0, token($0)) } + [syntaxKeyword, syntaxString, syntaxComment, syntaxNumber].map { (hex(of: $0), $0) },
        legacy: SavedColour.legacyInks
    )
    private static let fills = saved(SavedColour.fills.map { ($0, token($0)) }, legacy: SavedColour.legacyFills)

    /// Every plain value a token has had, current or legacy, mapped to the token's colour.
    private static func saved(_ entries: [(hex: Hex, color: NSColor)], legacy: [UInt32: Hex]) -> [UInt32: NSColor] {
        let hexes = entries.map(\.hex)
        var map: [UInt32: NSColor] = [:]
        for value in hexes.flatMap({ [$0.dark, $0.light] }) + Array(legacy.keys) where map[value] == nil {
            guard let hex = SavedColour.token(for: value, among: hexes, legacy: legacy) else { continue }
            map[value] = entries.first { $0.hex == hex }?.color
        }
        return map
    }

    /// The theme colour for a swatch, keeping the Increase Contrast behaviour of the ones that have it.
    private static func token(_ hex: Hex) -> NSColor {
        switch hex {
        case Swatch.faint: return faint
        case Swatch.border: return border
        default: return color(hex)
        }
    }

    /// The dark and light values a dynamic colour resolves to.
    private static func hex(of color: NSColor) -> Hex {
        var values: [UInt32] = []
        for name in [NSAppearance.Name.darkAqua, .aqua] {
            NSAppearance(named: name)?.performAsCurrentDrawingAppearance {
                values.append(color.usingColorSpace(.sRGB).map(rgb) ?? 0)
            }
        }
        return Hex(dark: values.first ?? 0, light: values.last ?? 0)
    }

    private static func rgb(_ c: NSColor) -> UInt32 {
        UInt32((c.redComponent * 255).rounded()) << 16 | UInt32((c.greenComponent * 255).rounded()) << 8 | UInt32((c.blueComponent * 255).rounded())
    }

    private static func color(_ hex: Hex, increasedContrast: Hex? = nil) -> NSColor {
        NSColor(name: nil) { appearance in
            let source = increasedContrast.flatMap { DisplayOptions.shared.increaseContrast(appearance) ? $0 : nil } ?? hex
            return srgb(source.value(dark: appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua))
        }
    }

    private static func dynamic(dark: UInt32, light: UInt32) -> NSColor {
        NSColor(name: nil) { appearance in
            srgb(appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? dark : light)
        }
    }

    private static func srgb(_ value: UInt32) -> NSColor {
        NSColor(srgbRed: CGFloat((value >> 16) & 0xFF) / 255, green: CGFloat((value >> 8) & 0xFF) / 255, blue: CGFloat(value & 0xFF) / 255, alpha: 1)
    }
}

// MARK: Type, motion and accessibility

extension Theme {
    /// The font for a type style. Mono styles use the system monospaced font; `tabular` gives digits that
    /// do not shift as they change (counts, times, line numbers).
    static func font(_ spec: TextSpec, tabular: Bool = false) -> NSFont {
        let weight = spec.weight.font
        if spec.mono { return .monospacedSystemFont(ofSize: spec.size, weight: weight) }
        return tabular ? .monospacedDigitSystemFont(ofSize: spec.size, weight: weight) : .systemFont(ofSize: spec.size, weight: weight)
    }

    /// Code in the user's chosen code font (Settings), else the system monospaced font. For the file viewer and code blocks.
    static func codeFont(_ spec: TextSpec = TextStyle.code) -> NSFont {
        let family = UserDefaults.standard.string(forKey: Settings.codeFont) ?? ""
        if !family.isEmpty, let font = NSFontManager.shared.font(withFamily: family, traits: [], weight: 5, size: spec.size) { return font }
        return font(spec)
    }

    /// Attributes for a type style in a text view or attributed string: font, colour, a fixed line height and tracking.
    /// Uppercase the string yourself for `TextStyle.label`. Pass `font` to keep the line height with another face
    /// (the user's code font, the serif reading font).
    static func attributes(_ spec: TextSpec, color: NSColor = Theme.text, tabular: Bool = false, font custom: NSFont? = nil) -> [NSAttributedString.Key: Any] {
        let face = custom ?? font(spec, tabular: tabular)
        let paragraph = NSMutableParagraphStyle()
        paragraph.minimumLineHeight = spec.lineHeight
        paragraph.maximumLineHeight = spec.lineHeight
        var attributes: [NSAttributedString.Key: Any] = [.font: face, .foregroundColor: color, .paragraphStyle: paragraph]
        // TextKit puts a fixed line height's extra room above the glyphs; raise them so they sit in the middle,
        // or text in a block or a row looks low.
        let spare = spec.lineHeight - NSLayoutManager().defaultLineHeight(for: face)
        if spare > 0 { attributes[.baselineOffset] = spare / 2 }
        if spec.tracking != 0 { attributes[.kern] = spec.tracking }
        return attributes
    }

    /// Gives a text view the theme's selected-text, link and caret colours, so nothing follows the system accent.
    /// Call it on every text view you create.
    static func style(_ textView: NSTextView) {
        textView.selectedTextAttributes = [.backgroundColor: textSelection]
        textView.linkTextAttributes = [.foregroundColor: link, .underlineStyle: NSUnderlineStyle.single.rawValue, .cursor: NSCursor.pointingHand]
        textView.insertionPointColor = text
    }

    /// The timing function for a motion curve, for Core Animation and `NSAnimationContext`.
    static func timing(_ curve: Motion.Curve) -> CAMediaTimingFunction {
        CAMediaTimingFunction(controlPoints: Float(curve.x1), Float(curve.y1), Float(curve.x2), Float(curve.y2))
    }

    /// True when the user asked macOS to reduce motion: move nothing, fade instead, and stop loops.
    /// SwiftUI views read `@Environment(\.accessibilityReduceMotion)` instead.
    static var reduceMotion: Bool { DisplayOptions.shared.reduceMotion }

    /// True when the user asked macOS to increase contrast. `border` and `faint` already follow it.
    static var increaseContrast: Bool { DisplayOptions.shared.increaseContrast }
}

/// The accessibility display options, read once and kept current, so colours can consult them cheaply while drawing.
private final class DisplayOptions {
    static let shared = DisplayOptions()

    private(set) var reduceMotion: Bool
    private(set) var increaseContrast: Bool

    private init() {
        let workspace = NSWorkspace.shared
        reduceMotion = workspace.accessibilityDisplayShouldReduceMotion
        increaseContrast = workspace.accessibilityDisplayShouldIncreaseContrast
        workspace.notificationCenter.addObserver(forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil, queue: .main) { [weak self] _ in
            self?.reduceMotion = workspace.accessibilityDisplayShouldReduceMotion
            self?.increaseContrast = workspace.accessibilityDisplayShouldIncreaseContrast
        }
    }

    /// Increase Contrast is on, or this appearance is a high-contrast one.
    func increaseContrast(_ appearance: NSAppearance) -> Bool {
        if increaseContrast { return true }
        let match = appearance.bestMatch(from: [.darkAqua, .aqua, .accessibilityHighContrastDarkAqua, .accessibilityHighContrastAqua])
        return match == .accessibilityHighContrastDarkAqua || match == .accessibilityHighContrastAqua
    }
}

private extension TextSpec.Weight {
    var font: NSFont.Weight {
        switch self {
        case .regular: return .regular
        case .medium: return .medium
        case .semibold: return .semibold
        case .bold: return .bold
        }
    }

    var swiftUI: Font.Weight {
        switch self {
        case .regular: return .regular
        case .medium: return .medium
        case .semibold: return .semibold
        case .bold: return .bold
        }
    }
}

extension Font {
    /// The SwiftUI font for a type style. Prefer `.textStyle(_:)`, which also sets line height, tracking and case.
    static func token(_ spec: TextSpec) -> Font {
        .system(size: spec.size, weight: spec.weight.swiftUI, design: spec.mono ? .monospaced : .default)
    }
}

extension View {
    /// Applies a type style: font, the extra line spacing that makes up its line height, tracking, and uppercase for `label`.
    func textStyle(_ spec: TextSpec) -> some View {
        let font = Theme.font(spec)
        let natural = (font.ascender - font.descender + font.leading).rounded(.up)
        return self.font(.token(spec))
            .lineSpacing(max(0, spec.lineHeight - natural))
            .tracking(spec.tracking)
            .textCase(spec.uppercase ? .uppercase : nil)
    }
}

extension Animation {
    /// A SwiftUI animation from the motion tokens: `.token(Motion.standard, Motion.expand)`.
    static func token(_ curve: Motion.Curve, _ duration: Double) -> Animation {
        .timingCurve(curve.x1, curve.y1, curve.x2, curve.y2, duration: duration)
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

/// Every `Theme` colour for SwiftUI: `Theme.<name>` is `Color.theme<Name>`. What each is for is documented in `Swatch`.
extension Color {
    static let themeBackground = Color(nsColor: Theme.background)
    static let themeSide = Color(nsColor: Theme.side)
    static let themeFrame = Color(nsColor: Theme.frame)
    static let themeRaised = Color(nsColor: Theme.raised)
    static let themeControl = Color(nsColor: Theme.control)
    static let themeControlHover = Color(nsColor: Theme.controlHover)
    static let themeHover = Color(nsColor: Theme.hover)
    static let themeSelection = Color(nsColor: Theme.selection)
    static let themePromptFill = Color(nsColor: Theme.promptFill)
    static let themeCodeBackground = Color(nsColor: Theme.codeBackground)
    static let themeAccentWash = Color(nsColor: Theme.accentWash)
    static let themeTextSelection = Color(nsColor: Theme.textSelection)

    static let themeBorder = Color(nsColor: Theme.border)
    static let themeQuietBorder = Color(nsColor: Theme.quietBorder)
    static let themeInputBorder = Color(nsColor: Theme.inputBorder)
    static let themeInputBorderFocused = Color(nsColor: Theme.inputBorderFocused)
    /// The floating panels' glass edge, top to bottom.
    static let themeRaisedEdge = LinearGradient(colors: [Color(nsColor: Theme.raisedEdgeTop), Color(nsColor: Theme.raisedEdgeBottom)],
                                                startPoint: .top, endPoint: .bottom)
    static let themeAccentBorder = Color(nsColor: Theme.accentBorder)
    static let themeFocusRing = Color(nsColor: Theme.focusRing)
    static let themeIndentGuide = Color(nsColor: Theme.indentGuide)
    static let themeQuoteBar = Color(nsColor: Theme.quoteBar)

    static let themeText = Color(nsColor: Theme.text)
    static let themeStrong = Color(nsColor: Theme.strong)
    static let themeMuted = Color(nsColor: Theme.muted)
    static let themeFaint = Color(nsColor: Theme.faint)
    static let themeLink = Color(nsColor: Theme.link)
    static let themeOnAccent = Color(nsColor: Theme.onAccent)

    /// Claude and things that need you, nothing else. Never as a `.tint`.
    static let themeAccent = Color(nsColor: Theme.accent)
    static let themeAccentHover = Color(nsColor: Theme.accentHover)
    static let themeAccentPressed = Color(nsColor: Theme.accentPressed)

    static let themeAdded = Color(nsColor: Theme.added)
    static let themeModified = Color(nsColor: Theme.modified)
    static let themeRemoved = Color(nsColor: Theme.removed)
    static let themeBadge = Color(nsColor: Theme.badge)
    static let themeOnBadge = Color(nsColor: Theme.onBadge)

    static let themeIconBlue = Color(nsColor: Theme.iconBlue)
    static let themeIconYellow = Color(nsColor: Theme.iconYellow)
    static let themeIconAmber = Color(nsColor: Theme.iconAmber)
    static let themeIconPurple = Color(nsColor: Theme.iconPurple)
    static let themeIconRed = Color(nsColor: Theme.iconRed)
    static let themeIconGreen = Color(nsColor: Theme.iconGreen)
    static let themeIconPink = Color(nsColor: Theme.iconPink)
    static let themeIconSlate = Color(nsColor: Theme.iconSlate)
    static let themeIconNeutral = Color(nsColor: Theme.iconNeutral)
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
