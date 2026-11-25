import XCTest

/// The colour tokens keep text readable in both appearances, keep the accent's hue to itself,
/// and keep transcripts saved with older colours re-theming.
final class TokenContrastTests: XCTestCase {
    private typealias S = Swatch

    /// (foreground, background, minimum ratio, what the pair is for). Checked in dark and light.
    private let pairs: [(Hex, Hex, Double, String)] = [
        // Text tiers on the surfaces they sit on. 4.5 is WCAG AA for body text.
        (S.text, S.background, 4.5, "text on background"), (S.text, S.side, 4.5, "text on side"), (S.text, S.raised, 4.5, "text on raised"),
        (S.text, S.selection, 4.5, "text on selection"), (S.text, S.hover, 4.5, "text on hover"),
        (S.strong, S.background, 4.5, "strong on background"), (S.strong, S.promptFill, 4.5, "strong on prompt fill"),
        (S.muted, S.background, 4.5, "muted on background"), (S.muted, S.side, 4.5, "muted on side"), (S.muted, S.raised, 4.5, "muted on raised"),
        (S.muted, S.selection, 4.5, "muted on selection"), (S.muted, S.hover, 4.5, "muted on hover"),
        (S.faint, S.background, 4.5, "faint on background"), (S.faint, S.side, 4.5, "faint on side"),
        (S.faint, S.raised, 4.0, "faint placeholder on raised"),
        (S.text, S.codeBackground, 4.5, "code on code background"),
        // Accent text and text on accent fills.
        (S.accent, S.background, 4.5, "accent on background"), (S.accent, S.side, 4.5, "accent on side"),
        (S.onAccent, S.accent, 4.5, "on-accent on accent"), (S.onAccent, S.accentHover, 4.5, "on-accent on accent hover"),
        (S.onAccent, S.accentPressed, 4.5, "on-accent on accent pressed"),
        (S.text, S.accentWash, 4.5, "text on accent wash"), (S.strong, S.accentWash, 4.5, "strong on accent wash"),
        // Status and links.
        (S.added, S.background, 4.5, "added on background"), (S.added, S.side, 4.5, "added on side"),
        (S.modified, S.background, 4.5, "modified on background"), (S.modified, S.side, 4.5, "modified on side"),
        (S.removed, S.background, 4.5, "removed on background"), (S.removed, S.side, 4.5, "removed on side"),
        (S.link, S.background, 4.5, "link on background"), (S.link, S.side, 4.5, "link on side"),
        // Controls.
        (S.onBadge, S.badge, 4.5, "badge digits"), (S.text, S.control, 4.5, "secondary button"), (S.text, S.controlHover, 4.5, "secondary button hover"),
        // Destructive buttons are ghost buttons: `removed` on a control fill would be only 4.07:1.
        (S.removed, S.hover, 4.0, "destructive button under the pointer"),
        // Graphics: 3:1 (WCAG 1.4.11).
        (S.focusRing, S.selection, 3, "focus ring on selection"), (S.focusRing, S.background, 3, "focus ring on background"),
        (S.accent, S.selection, 3, "accent dot on selection"),
    ]

    private static let iconTints: [(Hex, String)] = [
        (S.iconBlue, "blue"), (S.iconYellow, "yellow"), (S.iconAmber, "amber"), (S.iconPurple, "purple"), (S.iconRed, "red"),
        (S.iconGreen, "green"), (S.iconPink, "pink"), (S.iconSlate, "slate"), (S.iconNeutral, "neutral"),
    ]

    func testTextAndControlPairsMeetTheirTargets() {
        for isDark in [true, false] {
            for (fg, bg, target, name) in pairs {
                let ratio = Contrast.ratio(fg.value(dark: isDark), bg.value(dark: isDark))
                XCTAssertGreaterThanOrEqual(ratio, target, "\(name) (\(isDark ? "dark" : "light")): \(String(format: "%.2f", ratio))")
            }
        }
    }

    func testFileIconTintsStayVisibleOnEveryRowState() {
        for isDark in [true, false] {
            for (tint, name) in Self.iconTints {
                for (surface, where_) in [(S.side, "side"), (S.background, "background"), (S.selection, "selection"), (S.hover, "hover")] {
                    let ratio = Contrast.ratio(tint.value(dark: isDark), surface.value(dark: isDark))
                    XCTAssertGreaterThanOrEqual(ratio, 3, "\(name) icon on \(where_) (\(isDark ? "dark" : "light")): \(String(format: "%.2f", ratio))")
                }
            }
        }
    }

    func testSelectionAndHoverAreVisibleAgainstTheSidebar() {
        for isDark in [true, false] {
            let side = S.side.value(dark: isDark)
            XCTAssertGreaterThanOrEqual(Contrast.ratio(S.selection.value(dark: isDark), side), 1.2, "selection vs side (\(isDark ? "dark" : "light"))")
            XCTAssertGreaterThanOrEqual(Contrast.ratio(S.hover.value(dark: isDark), side), 1.08, "hover vs side (\(isDark ? "dark" : "light"))")
            // Selection must read as a stronger state than hover.
            XCTAssertGreaterThan(Contrast.ratio(S.selection.value(dark: isDark), side), Contrast.ratio(S.hover.value(dark: isDark), side))
        }
    }

    /// The text tiers stay ordered: each step is lighter than the one above it.
    func testTextTiersAreOrdered() {
        for isDark in [true, false] {
            let bg = S.background.value(dark: isDark)
            let tiers = [S.strong, S.text, S.muted, S.faint].map { Contrast.ratio($0.value(dark: isDark), bg) }
            XCTAssertEqual(tiers, tiers.sorted(by: >), "tiers out of order (\(isDark ? "dark" : "light")): \(tiers)")
        }
    }

    /// Orange means Claude or "needs you". No other colourful token may sit within 15° of the accent's hue.
    func testNothingElseLooksLikeTheAccent() {
        let others: [(Hex, String)] = [(S.removed, "removed"), (S.modified, "modified"), (S.added, "added"), (S.link, "link")] + Self.iconTints
        for isDark in [true, false] {
            let accent = S.accent.value(dark: isDark)
            for (token, name) in others where Contrast.saturation(token.value(dark: isDark)) > 0.2 {
                let distance = Contrast.hueDistance(token.value(dark: isDark), accent)
                XCTAssertGreaterThanOrEqual(distance, 15, "\(name) is \(String(format: "%.1f", distance))° from the accent (\(isDark ? "dark" : "light"))")
            }
        }
    }

    func testContrastArithmetic() {
        XCTAssertEqual(Contrast.ratio(0x000000, 0xFFFFFF), 21, accuracy: 0.001)
        XCTAssertEqual(Contrast.ratio(0x777777, 0x777777), 1, accuracy: 0.001)
        XCTAssertEqual(Contrast.ratio(0xFFFFFF, 0xD97757), 3.12, accuracy: 0.01) // why text on the accent is dark
        XCTAssertEqual(Contrast.ratio(0x5C5C5C, 0x1F1F1F), 2.46, accuracy: 0.01) // the old faint
        XCTAssertEqual(Contrast.hue(0xFF0000), 0, accuracy: 0.001)
        XCTAssertEqual(Contrast.hue(0x00FF00), 120, accuracy: 0.001)
        XCTAssertEqual(Contrast.hueDistance(0xFF0000, 0xFF0011), 4, accuracy: 0.1)
    }

    // MARK: Saved transcripts

    func testEveryLegacyColourMapsToItsNewToken() {
        let expected: [(UInt32, Hex, Bool)] = [
            (0x8C8C8C, S.muted, false), (0x5C5C5C, S.faint, false), (0xF08F7A, S.removed, false),
            (0x6E6E6E, S.muted, false), (0xA0A0A0, S.faint, false), (0xC2603D, S.accent, false), (0xC2391B, S.removed, false),
            (0x2F3133, S.selection, true), (0xE8E8E8, S.selection, true),
        ]
        for (old, token, fill) in expected {
            let found = SavedColour.token(for: old, among: fill ? SavedColour.fills : SavedColour.inks, legacy: fill ? SavedColour.legacyFills : SavedColour.legacyInks)
            XCTAssertEqual(found, token, String(format: "legacy %06X", old))
        }
        XCTAssertEqual(SavedColour.legacyInks.count + SavedColour.legacyFills.count, expected.count, "a legacy entry has no test")
    }

    /// A legacy value that is also a current value would be shadowed, and the old text would come back as the wrong token.
    func testLegacyValuesAreNotCurrentValues() {
        for (table, current) in [(SavedColour.legacyInks, SavedColour.inks), (SavedColour.legacyFills, SavedColour.fills)] {
            let values = Set(current.flatMap { [$0.dark, $0.light] })
            for old in table.keys { XCTAssertFalse(values.contains(old), String(format: "legacy %06X is a current value", old)) }
        }
    }

    /// Each current value, saved in either appearance, comes back as the token it was written with.
    func testCurrentColoursRoundTrip() {
        for (tokens, legacy) in [(SavedColour.inks, SavedColour.legacyInks), (SavedColour.fills, SavedColour.legacyFills)] {
            for token in tokens {
                for isDark in [true, false] {
                    XCTAssertEqual(SavedColour.token(for: token.value(dark: isDark), among: tokens, legacy: legacy), token, String(format: "%06X", token.value(dark: isDark)))
                }
            }
        }
        XCTAssertNil(SavedColour.token(for: 0x123456, among: SavedColour.inks, legacy: SavedColour.legacyInks))
    }
}
