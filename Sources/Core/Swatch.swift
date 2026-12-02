import Foundation

/// One colour as a pair of sRGB values: `dark` for the dark appearance (the default), `light` for light.
struct Hex: Hashable {
    let dark: UInt32
    let light: UInt32

    func value(dark isDark: Bool) -> UInt32 { isDark ? dark : light }

    /// This colour moved towards `other` by a fraction, separately for each appearance.
    func mixed(with other: Hex, dark darkAmount: Double, light lightAmount: Double) -> Hex {
        Hex(dark: Hex.mix(dark, other.dark, darkAmount), light: Hex.mix(light, other.light, lightAmount))
    }

    func mixed(with other: Hex, _ amount: Double) -> Hex { mixed(with: other, dark: amount, light: amount) }

    /// Channel by channel in sRGB, rounded: 0 gives `a`, 1 gives `b`.
    static func mix(_ a: UInt32, _ b: UInt32, _ amount: Double) -> UInt32 {
        var out: UInt32 = 0
        for shift: UInt32 in [16, 8, 0] {
            let x = Double((a >> shift) & 0xFF), y = Double((b >> shift) & 0xFF)
            let channel = (x + (y - x) * amount).rounded()
            out |= UInt32(min(255, max(0, channel))) << shift
        }
        return out
    }

    static let white = Hex(dark: 0xFFFFFF, light: 0xFFFFFF)
    static let black = Hex(dark: 0x000000, light: 0x000000)
}

/// Every colour value in the app. Views never read these directly: they use `Theme.<name>` (AppKit) or
/// `Color.theme<Name>` (SwiftUI), which turn each pair into a colour that follows the appearance.
/// The values live here, with no AppKit, so `Tests/TokenContrastTests.swift` can check their contrast.
/// Changing a text or fill value? Add the old value to `SavedColour` so saved transcripts keep re-theming.
///
/// Dark values follow JetBrains' Islands dark theme (frame, panels, editor, text) with nudges where a value missed
/// a contrast target: the frame is darker than Islands' #191A1C so the editor island stands out from it, the side
/// panels a touch darker than #2B2D30 so the accent reads on them, and muted, faint and the row selection are set
/// so secondary text passes 4.5:1 on selected rows. Light values are still VS Code's Light Modern.
/// Variants are derived, so a change to a base colour carries through: the accent's hover, pressed, wash and
/// border, and the control's hover. The rules are in `Derived`, and `TokenContrastTests` checks the results.
enum Swatch {
    // MARK: Surfaces

    /// The centre island (the conversation, overview screens) and the editor.
    static let background = Hex(dark: 0x1E1F22, light: 0xFFFFFF)
    /// Tool-window islands: the panels left, right and below. In dark the same grey as the centre, as JetBrains Air
    /// draws its session list and its conversation; the frame around them is what sets them apart.
    static let side = Hex(dark: 0x1E1F22, light: 0xF8F8F8)
    /// The frame behind the islands: the toolbar, the tool-window strips, the status bar and the gaps between the
    /// islands. A step lighter than the islands, as Air's toolbar is (not a near-black), and at least 1.2:1 from
    /// both island fills, so each island reads as its own shape.
    static let frame = Hex(dark: 0x2D2F33, light: 0xE0E0E0)
    /// Composer, palette, popovers, flat fields, cards.
    static let raised = Hex(dark: 0x2E3034, light: 0xF3F3F3)
    /// Fill of secondary buttons and tags.
    static let control = Hex(dark: 0x393B40, light: 0xE5E5E5)
    /// A secondary button under the pointer: the control fill a step towards the text.
    static let controlHover = control.mixed(with: text, Derived.controlHover)
    /// A row or ghost button under the pointer.
    static let hover = Hex(dark: 0x313337, light: 0xEEEEEE)
    /// The selected row, and a pressed row or ghost button: Islands' blue selection, darkened so muted text on it
    /// still passes 4.5:1.
    static let selection = Hex(dark: 0x28395E, light: 0xE2E2E2)
    /// The user's message block in a conversation.
    static let promptFill = Hex(dark: 0x2D2F33, light: 0xF5F5F5)
    /// Code blocks and inline code.
    static let codeBackground = Hex(dark: 0x26282B, light: 0xEFEFEF)
    /// A wash of the accent behind something that needs you (the permission card): a little accent over the background.
    static let accentWash = background.mixed(with: accent, dark: Derived.washDark, light: Derived.washLight)
    /// Selected text in any text view. Never the system accent.
    static let textSelection = Hex(dark: 0x214283, light: 0xADD6FF)

    // MARK: Lines

    /// The one-point line at a pane edge, under a header, between rows.
    static let border = Hex(dark: 0x393B40, light: 0xE5E5E5)
    /// The toolbar's search field at rest: a border sunk part way into the frame, so the field stays quiet.
    static let quietBorder = frame.mixed(with: border, Derived.quietBorder)
    /// The outline of fields, keycaps and floating panels.
    static let inputBorder = Hex(dark: 0x4E5157, light: 0xCECECE)
    /// The outline of a field while you type in it.
    static let inputBorderFocused = Hex(dark: 0x6F737A, light: 0x8A8A8A)
    /// The frame's one colour detail: a soft mint glow from its top-left corner, behind the toolbar and the left strip,
    /// as JetBrains tints its toolbar with a project colour. Green-cyan, far from the blue accent; only ever a glow.
    static let mint = Hex(dark: 0x3FD9AE, light: 0x2FBF95)
    /// The glass edge round each island, as JetBrains' islands have: a hairline lit from above, lighter at the top and
    /// fading towards the frame at the bottom. Solid colours, no translucency.
    static let edgeTop = Hex(dark: 0x45484E, light: 0xFFFFFF)
    static let edgeBottom = Hex(dark: 0x27292C, light: 0xD2D2D2)
    /// The same edge on floating panels (the palette, popovers), which sit on `raised` and need a step more light.
    static let raisedEdgeTop = Hex(dark: 0x5A5D64, light: 0xFFFFFF)
    static let raisedEdgeBottom = Hex(dark: 0x3A3C41, light: 0xC4C4C4)
    /// The outline of an accent-washed card: more accent over the background than the wash.
    static let accentBorder = background.mixed(with: accent, Derived.border)
    /// The one-point keyboard-focus outline on rows and buttons.
    static let focusRing = Hex(dark: 0x9D9D9D, light: 0x6E6E6E)
    /// Tree indent guides (the active subtree; others at 40 % alpha).
    static let indentGuide = Hex(dark: 0x4E5157, light: 0xC4C4C4)
    /// The bar beside a block quote.
    static let quoteBar = Hex(dark: 0x5A5D63, light: 0xD0D0D0)

    // MARK: Text

    /// Primary text.
    static let text = Hex(dark: 0xBCBEC4, light: 0x3B3B3B)
    /// Titles, headings, the user's prompt.
    static let strong = Hex(dark: 0xDFE1E5, light: 0x1F1F1F)
    /// Secondary text: details, metadata, inactive tabs, icons. Passes 4.5:1 even on `selection`.
    static let muted = Hex(dark: 0xA1A4AA, light: 0x616161)
    /// Timestamps, placeholders, line numbers, decoration. Never the only copy of something you need.
    static let faint = Hex(dark: 0x909399, light: 0x707070)
    /// The composer's empty-field hint: quieter than `faint`, since the field says what it is by where it sits.
    /// Kept at 3:1 on `raised`, and `faint` with Increase Contrast.
    static let hint = Hex(dark: 0x77797F, light: 0x8C8C8C)
    /// Links. Replaces `NSColor.linkColor`, which follows the system accent. A cyan-blue, so a link never reads as the
    /// blue accent (`testNothingElseLooksLikeTheAccent`).
    static let link = Hex(dark: 0x4CB5D9, light: 0x0E7490)
    /// Text and glyphs drawn on an `accent` fill.
    static let onAccent = Hex(dark: 0x1E1F22, light: 0xFFFFFF)

    // MARK: Accent: Claude and things that need you, nothing else

    /// Blue, as JetBrains' own accent is. Every other colourful token stays at least 15° of hue away from it, which is
    /// why links are a cyan-blue rather than this blue.
    static let accent = Hex(dark: 0x5A96F7, light: 0x2F6BD8)
    /// Under the pointer: away from the background (lighter in dark, darker in light).
    static let accentHover = accent.mixed(with: Hex(dark: Hex.white.dark, light: Hex.black.light), Derived.hover)
    /// Pressed: darker in both appearances, and in light darker than the hover.
    static let accentPressed = accent.mixed(with: Hex.black, dark: Derived.pressedDark, light: Derived.pressedLight)

    /// How far each derived colour moves from its base. Fitted to the hand-picked values they replaced (within 3 of
    /// 255 on any channel), so the look did not change.
    enum Derived {
        static let controlHover = 0.06
        static let washDark = 0.12
        static let washLight = 0.08
        static let border = 0.40
        static let quietBorder = 0.55
        static let hover = 0.08
        static let pressedDark = 0.07
        static let pressedLight = 0.15
    }

    // MARK: Status

    static let added = Hex(dark: 0x8FC98F, light: 0x2C7A43)
    static let modified = Hex(dark: 0xE2C08D, light: 0x8F6A1E)
    /// Deletions and errors. Kept at least 15° of hue away from the accent so red never reads as Claude.
    static let removed = Hex(dark: 0xE87880, light: 0xC72E3B)
    /// Fill of a neutral count badge.
    static let badge = Hex(dark: 0x616161, light: 0xCCCCCC)
    /// Digits on a neutral count badge.
    static let onBadge = Hex(dark: 0xF8F8F8, light: 0x3B3B3B)

    // MARK: File-icon tints (amber is kept 15° of hue clear of the accent)

    static let iconBlue = Hex(dark: 0x519ABA, light: 0x2B7AA0)
    static let iconYellow = Hex(dark: 0xCBCB41, light: 0x8A7F00)
    static let iconAmber = Hex(dark: 0xDDA15E, light: 0xA86516)
    static let iconPurple = Hex(dark: 0xA074C4, light: 0x7B4FA8)
    static let iconRed = Hex(dark: 0xE06C75, light: 0xC13C47)
    static let iconGreen = Hex(dark: 0x8DC149, light: 0x4F8A10)
    static let iconPink = Hex(dark: 0xF55385, light: 0xC42D66)
    static let iconSlate = Hex(dark: 0x8DA3B0, light: 0x56707E)
    /// Folders and files of unknown type.
    static let iconNeutral = Hex(dark: 0x8C8C8C, light: 0x6E6E6E)
}

/// Diff line bands are a status colour at this alpha over `background`.
enum DiffAlpha {
    static let dark: Double = 0.13
    static let light: Double = 0.10
}

/// Saved transcripts (RTF) keep only the plain colour that was showing when they were written.
/// These tables say which token such a colour came from, so it can follow the appearance again.
/// Text and fills are looked up separately: light-mode `strong` and the dark editor background are the same grey.
enum SavedColour {
    /// Text colours a transcript may contain, in the order a match is tried. `Theme` adds the syntax colours.
    static let inks: [Hex] = [Swatch.text, Swatch.strong, Swatch.muted, Swatch.faint, Swatch.accent, Swatch.link, Swatch.added, Swatch.removed, Swatch.modified]
    /// Fill colours a transcript may contain.
    /// Not `side`: a transcript never paints it, and in dark it is the background's grey, so the two could not be told
    /// apart when read back.
    static let fills: [Hex] = [
        Swatch.background, Swatch.raised, Swatch.codeBackground, Swatch.selection, Swatch.border, Swatch.inputBorder, Swatch.promptFill, Swatch.accentWash,
    ]

    /// Text colours that earlier builds wrote, and the token that now stands for each.
    static let legacyInks: [UInt32: Hex] = [
        0x8C8C8C: Swatch.muted, 0x5C5C5C: Swatch.faint, 0xF08F7A: Swatch.removed, // dark, before Nov 2026
        0x6E6E6E: Swatch.muted, 0xA0A0A0: Swatch.faint, 0xC2603D: Swatch.accent, 0xC2391B: Swatch.removed, // light
        // dark, VS Code Dark Modern, before the Islands palette (Nov 2026)
        0xCCCCCC: Swatch.text, 0xE6E6E6: Swatch.strong, 0xA1A1A1: Swatch.muted, 0x878787: Swatch.faint,
        0x4DAAFC: Swatch.link, 0xE06C75: Swatch.removed,
        // the orange accent and the blue links, before the accent turned blue (Nov 2026)
        0xD97757: Swatch.accent, 0xB5532F: Swatch.accent, 0x589DF6: Swatch.link, 0x005FB8: Swatch.link,
    ]
    /// Fill colours that earlier builds wrote.
    static let legacyFills: [UInt32: Hex] = [
        0x2F3133: Swatch.selection, 0xE8E8E8: Swatch.selection,
        0xFAF2EF: Swatch.accentWash, // light, before the wash was derived (Nov 2026)
        // dark, VS Code Dark Modern, before the Islands palette (Nov 2026)
        0x1F1F1F: Swatch.background, 0x181818: Swatch.background, 0x252526: Swatch.raised, 0x2C2C2C: Swatch.codeBackground,
        0x37373D: Swatch.selection, 0x2B2B2B: Swatch.border, 0x3D3D3D: Swatch.inputBorder, 0x282828: Swatch.promptFill,
        0x352A26: Swatch.accentWash,
        0x342A28: Swatch.accentWash, 0xF9F1EE: Swatch.accentWash, // the orange wash, before the accent turned blue (Nov 2026)
    ]

    /// The token a saved colour came from: a current value (dark values first, then light), else a legacy value.
    static func token(for rgb: UInt32, among tokens: [Hex], legacy: [UInt32: Hex]) -> Hex? {
        for isDark in [true, false] {
            if let match = tokens.first(where: { $0.value(dark: isDark) == rgb }) { return match }
        }
        return legacy[rgb]
    }
}
