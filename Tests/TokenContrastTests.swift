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
        (S.hint, S.raised, 3.0, "composer hint on raised"),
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

    func testBlackCanvasAndDividers() {
        XCTAssertEqual(S.background.dark, 0)
        XCTAssertEqual(S.side.dark, S.background.dark)
        XCTAssertEqual(S.frame.dark, S.background.dark)
        XCTAssertEqual(S.text.dark, 0xF5F5F5)
        XCTAssertEqual(S.raised.dark, 0x111111)
        XCTAssertEqual(S.focusRing.dark, 0x346BF1)
        XCTAssertGreaterThanOrEqual(Contrast.ratio(S.border.dark, S.background.dark), 1.2)
        XCTAssertGreaterThanOrEqual(Contrast.ratio(S.side.light, S.frame.light), 1.2)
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

    // MARK: Derived variants

    /// The hand-picked values the derived variants replaced. The rules must stay close to them (3 of 255 per
    /// channel), so deriving them did not change the look. The accent's variants were checked the same way against
    /// the orange ones; the rules carried over to the blue accent unchanged, so there is nothing hand-picked left to
    /// compare them with. `testAccentVariantsKeepTheirRoles` checks what they are for instead.
    func testDerivedVariantsStayCloseToTheValuesTheyReplaced() {
        let replaced: [(Hex, Hex, String)] = [
            // A subtle step above the near-black control.
            (S.controlHover, Hex(dark: 0x242424, light: 0xDADADA), "control hover"),
        ]
        for (derived, old, name) in replaced {
            for isDark in [true, false] {
                let a = derived.value(dark: isDark), b = old.value(dark: isDark)
                let off = [16, 8, 0].map { abs(Int((a >> UInt32($0)) & 0xFF) - Int((b >> UInt32($0)) & 0xFF)) }.max() ?? 0
                XCTAssertLessThanOrEqual(off, 3, String(format: "\(name) (\(isDark ? "dark" : "light")): %06X, was %06X", a, b))
            }
        }
    }

    /// The states read in the right order: hover moves away from the background, pressed is darker than the accent,
    /// and the border carries more accent than the wash.
    func testDerivedStatesAreOrdered() {
        for isDark in [true, false] {
            let bg = S.background.value(dark: isDark)
            func lum(_ hex: Hex) -> Double { Contrast.luminance(hex.value(dark: isDark)) }
            XCTAssertLessThan(lum(S.accentHover), lum(S.accent))
            XCTAssertLessThan(lum(S.accentPressed), lum(S.accent))
            XCTAssertGreaterThan(Contrast.ratio(S.accentBorder.value(dark: isDark), bg), Contrast.ratio(S.accentWash.value(dark: isDark), bg))
            XCTAssertGreaterThan(Contrast.ratio(S.controlHover.value(dark: isDark), bg), Contrast.ratio(S.control.value(dark: isDark), bg))
        }
    }

    func testMixArithmetic() {
        XCTAssertEqual(Hex.mix(0x000000, 0xFFFFFF, 0), 0x000000)
        XCTAssertEqual(Hex.mix(0x000000, 0xFFFFFF, 1), 0xFFFFFF)
        XCTAssertEqual(Hex.mix(0x000000, 0xFFFFFF, 0.5), 0x808080)
        XCTAssertEqual(Hex.mix(0x1F1F1F, 0xD97757, 0.4), 0x694235, "exactly the old accent border")
        // A new accent carries through to its variants.
        let violet = Hex(dark: 0x9B7BFF, light: 0x6A4FD6)
        XCTAssertEqual(S.background.mixed(with: violet, 0.4).dark, Hex.mix(S.background.dark, 0x9B7BFF, 0.4))
    }

    // MARK: Saved transcripts

    /// Hover moves away from the background, pressed is darker, the wash stays a faint tint and the border sits
    /// between the wash and the accent.
    func testAccentVariantsKeepTheirRoles() {
        func luminance(_ hex: UInt32) -> Double { Contrast.ratio(hex, 0x000000) }
        for isDark in [true, false] {
            let accent = S.accent.value(dark: isDark), background = S.background.value(dark: isDark)
            let hover = S.accentHover.value(dark: isDark), pressed = S.accentPressed.value(dark: isDark)
            let side = isDark ? "dark" : "light"
            XCTAssertNotEqual(hover, accent, "hover (\(side))")
            XCTAssertLessThan(luminance(pressed), luminance(hover), "hover (\(side))")
            XCTAssertLessThan(luminance(pressed), luminance(accent), "pressed (\(side))")
            XCTAssertLessThan(Contrast.ratio(S.accentWash.value(dark: isDark), background), 1.25, "wash (\(side))")
            XCTAssertGreaterThan(Contrast.ratio(S.accentBorder.value(dark: isDark), background), Contrast.ratio(S.accentWash.value(dark: isDark), background), "border (\(side))")
            XCTAssertLessThan(Contrast.ratio(S.accentBorder.value(dark: isDark), background), Contrast.ratio(accent, background), "border (\(side))")
        }
    }

    func testEveryLegacyColourMapsToItsNewToken() {
        let expected: [(UInt32, Hex, Bool)] = [
            (0xBCBEC4, S.text, false),
            (0xDFE1E5, S.strong, false),
            (0xA1A4AA, S.muted, false),
            (0x909399, S.faint, false),
            (0x5A96F7, S.accent, false),
            (0x1E1F22, S.background, true),
            (0x2E3034, S.raised, true),
            (0x26282B, S.codeBackground, true),
            (0x28395E, S.selection, true),
            (0x393B40, S.border, true),
            (0x4E5157, S.inputBorder, true),
            (0x2D2F33, S.promptFill, true),
            (0x252D3C, S.accentWash, true),
            (0x8C8C8C, S.muted, false), (0x5C5C5C, S.faint, false), (0xF08F7A, S.removed, false),
            (0x6E6E6E, S.muted, false), (0xA0A0A0, S.faint, false), (0xC2603D, S.accent, false), (0xC2391B, S.removed, false),
            (0x2F3133, S.selection, true), (0xE8E8E8, S.selection, true), (0xFAF2EF, S.accentWash, true),
            // Dark Modern, before the Islands palette.
            (0xCCCCCC, S.text, false), (0xE6E6E6, S.strong, false), (0xA1A1A1, S.muted, false), (0x878787, S.faint, false),
            (0x4DAAFC, S.link, false), (0xE06C75, S.removed, false),
            // The old sidebar grey maps to the background: transcripts never paint `side` (see `SavedColour.fills`).
            (0x1F1F1F, S.background, true), (0x181818, S.background, true), (0x252526, S.raised, true), (0x2C2C2C, S.codeBackground, true),
            (0x37373D, S.selection, true), (0x2B2B2B, S.border, true), (0x3D3D3D, S.inputBorder, true), (0x282828, S.promptFill, true),
            (0x352A26, S.accentWash, true),
            // The orange accent, its wash and the blue links, before the accent turned blue.
            (0xD97757, S.accent, false), (0xB5532F, S.accent, false), (0x589DF6, S.link, false), (0x005FB8, S.link, false),
            (0x342A28, S.accentWash, true), (0xF9F1EE, S.accentWash, true),
        ]
        XCTAssertEqual(S.accentWash.light, 0xEEF3FC, "the derived light wash; the older ones are the legacy entries above")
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
