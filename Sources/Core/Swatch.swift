import Foundation

/// One colour as a pair of sRGB values: `dark` for the dark appearance (the default), `light` for light.
struct Hex: Hashable {
    let dark: UInt32
    let light: UInt32

    func value(dark isDark: Bool) -> UInt32 { isDark ? dark : light }
}

/// Every colour value in the app. Views never read these directly: they use `Theme.<name>` (AppKit) or
/// `Color.theme<Name>` (SwiftUI), which turn each pair into a colour that follows the appearance.
/// The values live here, with no AppKit, so `Tests/TokenContrastTests.swift` can check their contrast.
/// Changing a text or fill value? Add the old value to `SavedColour` so saved transcripts keep re-theming.
enum Swatch {
    // MARK: Surfaces

    /// The editor and document surface: chat, file viewer, overview screens.
    static let background = Hex(dark: 0x1F1F1F, light: 0xFFFFFF)
    /// Sidebar, title bar, right pane, status bar.
    static let side = Hex(dark: 0x181818, light: 0xF8F8F8)
    /// Composer, palette, popovers, flat fields, cards.
    static let raised = Hex(dark: 0x252526, light: 0xF3F3F3)
    /// Fill of secondary buttons and tags (VS Code's input fill).
    static let control = Hex(dark: 0x313131, light: 0xE5E5E5)
    /// A secondary button under the pointer.
    static let controlHover = Hex(dark: 0x3A3A3A, light: 0xDADADA)
    /// A row or ghost button under the pointer (VS Code list hover).
    static let hover = Hex(dark: 0x2A2D2E, light: 0xEEEEEE)
    /// The selected row, and a pressed row or ghost button (VS Code inactive selection).
    static let selection = Hex(dark: 0x37373D, light: 0xE2E2E2)
    /// The user's message block in a conversation.
    static let promptFill = Hex(dark: 0x282828, light: 0xF5F5F5)
    /// Code blocks and inline code.
    static let codeBackground = Hex(dark: 0x2C2C2C, light: 0xEFEFEF)
    /// A wash of the accent behind something that needs you (the permission card).
    static let accentWash = Hex(dark: 0x352A26, light: 0xFAF2EF)
    /// Selected text in any text view. Never the system accent.
    static let textSelection = Hex(dark: 0x264F78, light: 0xADD6FF)

    // MARK: Lines

    /// The one-point line at a pane edge, under a header, between rows.
    static let border = Hex(dark: 0x2B2B2B, light: 0xE5E5E5)
    /// The outline of fields, keycaps and floating panels.
    static let inputBorder = Hex(dark: 0x3D3D3D, light: 0xCECECE)
    /// The outline of a field while you type in it.
    static let inputBorderFocused = Hex(dark: 0x6B6B6B, light: 0x8A8A8A)
    /// The outline of an accent-washed card.
    static let accentBorder = Hex(dark: 0x694235, light: 0xE1BAAC)
    /// The one-point keyboard-focus outline on rows and buttons.
    static let focusRing = Hex(dark: 0x9D9D9D, light: 0x6E6E6E)
    /// Tree indent guides (the active subtree; others at 40 % alpha).
    static let indentGuide = Hex(dark: 0x585858, light: 0xC4C4C4)
    /// The bar beside a block quote.
    static let quoteBar = Hex(dark: 0x616161, light: 0xD0D0D0)

    // MARK: Text

    /// Primary text.
    static let text = Hex(dark: 0xCCCCCC, light: 0x3B3B3B)
    /// Titles, headings, the user's prompt.
    static let strong = Hex(dark: 0xE6E6E6, light: 0x1F1F1F)
    /// Secondary text: details, metadata, inactive tabs, icons. Passes 4.5:1 even on `selection`.
    static let muted = Hex(dark: 0xA1A1A1, light: 0x616161)
    /// Timestamps, placeholders, line numbers, decoration. Never the only copy of something you need.
    static let faint = Hex(dark: 0x878787, light: 0x707070)
    /// Links. Replaces `NSColor.linkColor`, which follows the system accent.
    static let link = Hex(dark: 0x4DAAFC, light: 0x005FB8)
    /// Text and glyphs drawn on an `accent` fill.
    static let onAccent = Hex(dark: 0x1F1F1F, light: 0xFFFFFF)

    // MARK: Accent: Claude and things that need you, nothing else

    static let accent = Hex(dark: 0xD97757, light: 0xB5532F)
    static let accentHover = Hex(dark: 0xDC8264, light: 0xA84A28)
    static let accentPressed = Hex(dark: 0xCB6F50, light: 0x9C4425)

    // MARK: Status

    static let added = Hex(dark: 0x8FC98F, light: 0x2C7A43)
    static let modified = Hex(dark: 0xE2C08D, light: 0x8F6A1E)
    /// Deletions and errors. Kept at least 15° of hue away from the accent so red never reads as Claude.
    static let removed = Hex(dark: 0xE06C75, light: 0xC72E3B)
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
    static let fills: [Hex] = [
        Swatch.background, Swatch.side, Swatch.raised, Swatch.codeBackground, Swatch.selection, Swatch.border, Swatch.inputBorder, Swatch.promptFill, Swatch.accentWash,
    ]

    /// Text colours that earlier builds wrote, and the token that now stands for each.
    static let legacyInks: [UInt32: Hex] = [
        0x8C8C8C: Swatch.muted, 0x5C5C5C: Swatch.faint, 0xF08F7A: Swatch.removed, // dark, before Nov 2026
        0x6E6E6E: Swatch.muted, 0xA0A0A0: Swatch.faint, 0xC2603D: Swatch.accent, 0xC2391B: Swatch.removed, // light
    ]
    /// Fill colours that earlier builds wrote.
    static let legacyFills: [UInt32: Hex] = [0x2F3133: Swatch.selection, 0xE8E8E8: Swatch.selection]

    /// The token a saved colour came from: a current value (dark values first, then light), else a legacy value.
    static func token(for rgb: UInt32, among tokens: [Hex], legacy: [UInt32: Hex]) -> Hex? {
        for isDark in [true, false] {
            if let match = tokens.first(where: { $0.value(dark: isDark) == rgb }) { return match }
        }
        return legacy[rgb]
    }
}
