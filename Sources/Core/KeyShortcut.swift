import Foundation

/// A menu item's key equivalent as the keys to draw on keycaps, in the Mac's order: ⌃ ⌥ ⇧ ⌘, then the key.
/// `keys("p", [.shift, .command])` → ["⇧", "⌘", "P"]. An upper-case key equivalent implies Shift, as in AppKit.
enum KeyShortcut {
    struct Modifiers: OptionSet, Hashable {
        let rawValue: Int
        static let control = Modifiers(rawValue: 1)
        static let option = Modifiers(rawValue: 2)
        static let shift = Modifiers(rawValue: 4)
        static let command = Modifiers(rawValue: 8)
    }

    static func keys(_ keyEquivalent: String, _ modifiers: Modifiers) -> [String] {
        guard let key = keyEquivalent.first else { return [] }
        var modifiers = modifiers
        if key.isLetter, key.isUppercase { modifiers.insert(.shift) }
        var keys: [String] = []
        if modifiers.contains(.control) { keys.append("⌃") }
        if modifiers.contains(.option) { keys.append("⌥") }
        if modifiers.contains(.shift) { keys.append("⇧") }
        if modifiers.contains(.command) { keys.append("⌘") }
        keys.append(name(of: keyEquivalent))
        return keys
    }

    /// The glyph or name of one key.
    static func name(of key: String) -> String {
        guard let scalar = key.unicodeScalars.first else { return "" }
        switch scalar.value {
        case 0x0D, 0x03: return "↩"
        case 0x1B: return "⎋"
        case 0x08, 0x7F: return "⌫"
        case 0xF728: return "⌦"
        case 0x09: return "⇥"
        case 0x20: return "Space"
        case 0xF700: return "↑"
        case 0xF701: return "↓"
        case 0xF702: return "←"
        case 0xF703: return "→"
        case 0xF729: return "↖"
        case 0xF72B: return "↘"
        case 0xF72C: return "⇞"
        case 0xF72D: return "⇟"
        case 0xF704...0xF726: return "F\(scalar.value - 0xF704 + 1)"
        default: return key.uppercased()
        }
    }
}
