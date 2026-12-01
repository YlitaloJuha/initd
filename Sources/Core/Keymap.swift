import Foundation

extension KeyShortcut.Modifiers: Codable {}

extension KeyShortcut {
    /// One shortcut as a menu item holds it: the key equivalent and its modifiers. A letter is kept lower-case with
    /// Shift among the modifiers, so ⇧⌘F is one value however it was written. An empty key is no shortcut.
    struct Binding: Codable, Hashable {
        let key: String
        let modifiers: Modifiers

        init(key: String, modifiers: Modifiers) {
            if let letter = key.first, key.count == 1, letter.isLetter, letter.isUppercase {
                self.key = key.lowercased()
                self.modifiers = key.isEmpty ? [] : modifiers.union(.shift)
            } else {
                self.key = key
                self.modifiers = key.isEmpty ? [] : modifiers
            }
        }

        static let none = Binding(key: "", modifiers: [])

        var isEmpty: Bool { key.isEmpty }

        /// The keycaps: ["⇧", "⌘", "F"].
        var keys: [String] { KeyShortcut.keys(key, modifiers) }

        /// "⇧⌘F", for sentences and search.
        var text: String { keys.joined() }

        /// Whether it can be a menu shortcut without getting in the way of typing: it needs ⌘, ⌃ or ⌥, unless it
        /// is a function key. Shift alone would take a capital letter away from every text field.
        var isUsable: Bool {
            guard !key.isEmpty else { return false }
            if !modifiers.intersection([.command, .control, .option]).isEmpty { return true }
            return Self.isFunctionKey(key)
        }

        static func isFunctionKey(_ key: String) -> Bool {
            guard let scalar = key.unicodeScalars.first, key.unicodeScalars.count == 1 else { return false }
            return (0xF704...0xF726).contains(scalar.value)
        }

        /// A shortcut written as words joined by "+": "shift+cmd+f", "ctrl+r", "f7", "cmd+[" (for launch actions and
        /// tests). Nil when no key is named.
        init?(spec: String) {
            var modifiers: Modifiers = []
            var key: String?
            for part in spec.lowercased().split(separator: "+", omittingEmptySubsequences: false).map(String.init) {
                switch part {
                case "cmd", "command", "⌘": modifiers.insert(.command)
                case "shift", "⇧": modifiers.insert(.shift)
                case "opt", "option", "alt", "⌥": modifiers.insert(.option)
                case "ctrl", "control", "⌃": modifiers.insert(.control)
                case "": key = "+" // "cmd++"
                default:
                    if part.count > 1, part.hasPrefix("f"), let number = Int(part.dropFirst()), (1...35).contains(number) {
                        key = String(UnicodeScalar(0xF704 + UInt32(number) - 1)!)
                    } else {
                        key = Self.named[part] ?? part
                    }
                }
            }
            guard let key, !key.isEmpty else { return nil }
            self.init(key: key, modifiers: modifiers)
        }

        private static let named: [String: String] = [
            "return": "\r", "enter": "\r", "esc": "\u{1b}", "escape": "\u{1b}", "tab": "\t", "space": " ",
            "delete": "\u{8}", "up": "\u{F700}", "down": "\u{F701}", "left": "\u{F702}", "right": "\u{F703}",
        ]
    }
}

/// One main-menu command as the Keymap pane lists it.
struct KeymapCommand: Equatable, Identifiable {
    /// Stable across launches and titles: the action's name, and its tag when items share an action (Find…).
    let id: String
    let title: String
    /// Where it is in the menu bar: "Edit", "View ▸ Tool Windows".
    let menu: String
    /// The shortcut the menu is built with.
    let defaultBinding: KeyShortcut.Binding
    /// Second shortcuts that are always on (hidden menu items, such as ⌃- for Back); not changed here.
    var alternates: [KeyShortcut.Binding] = []

    /// The id for a menu item's action: "toggleWordWrap:", "performFindPanelAction:#12".
    static func id(action: String, tag: Int) -> String {
        tag == 0 ? action : "\(action)#\(tag)"
    }

    /// Whether a search finds it: words of the title or menu, or the shortcut as keys ("⇧⌘F", "cmd f" won't do).
    func matches(_ search: String, binding: KeyShortcut.Binding) -> Bool {
        let words = search.lowercased().split(separator: " ").map(String.init)
        guard !words.isEmpty else { return true }
        let compact = search.replacingOccurrences(of: " ", with: "").uppercased()
        if !binding.isEmpty, !compact.isEmpty, binding.text.uppercased().contains(compact) { return true }
        let haystack = (title + " " + menu).lowercased()
        return words.allSatisfy { haystack.contains($0) }
    }
}

/// The user's own shortcuts over the menu's: what each changed command has now (an empty binding takes its shortcut
/// away), with the rules for conflicts. Saved in the defaults as JSON and laid over the menu bar at launch and at
/// every change, so the palette's keycaps, tooltips and menus all show the same keys.
struct Keymap: Codable, Equatable {
    /// By command id. A command not here has its default.
    private(set) var overrides: [String: KeyShortcut.Binding] = [:]

    static let defaultsKey = "keymap"

    var isEmpty: Bool { overrides.isEmpty }

    func binding(for command: KeymapCommand) -> KeyShortcut.Binding {
        overrides[command.id] ?? command.defaultBinding
    }

    func isChanged(_ command: KeymapCommand) -> Bool {
        overrides[command.id].map { $0 != command.defaultBinding } ?? false
    }

    /// The other commands that already answer to `binding`, by their shortcut now or a second shortcut that is
    /// always on. Empty for no shortcut.
    func conflicts(_ binding: KeyShortcut.Binding, for id: String, in commands: [KeymapCommand]) -> [KeymapCommand] {
        guard !binding.isEmpty else { return [] }
        return commands.filter { $0.id != id && (self.binding(for: $0) == binding || $0.alternates.contains(binding)) }
    }

    /// Every shortcut that more than one command answers to, with those commands (for a check of the whole map).
    func clashes(in commands: [KeymapCommand]) -> [KeyShortcut.Binding: [String]] {
        var owners: [KeyShortcut.Binding: [String]] = [:]
        for command in commands {
            let bindings = Set([binding(for: command)] + command.alternates).filter { !$0.isEmpty }
            for binding in bindings { owners[binding, default: []].append(command.id) }
        }
        return owners.filter { $0.value.count > 1 }
    }

    /// Gives a command a shortcut. `takingFrom` lose theirs (the user chose to move it); a shortcut back at its
    /// default stops being an override.
    mutating func assign(_ binding: KeyShortcut.Binding, to command: KeymapCommand, takingFrom others: [KeymapCommand] = []) {
        set(binding, for: command)
        for other in others where other.id != command.id { set(.none, for: other) }
    }

    /// Back to the menu's own shortcut.
    mutating func reset(_ command: KeymapCommand) {
        overrides[command.id] = nil
    }

    mutating func resetAll() {
        overrides = [:]
    }

    private mutating func set(_ binding: KeyShortcut.Binding, for command: KeymapCommand) {
        overrides[command.id] = binding == command.defaultBinding ? nil : binding
    }

    // MARK: Saving

    func encoded() -> Data? { try? JSONEncoder().encode(self) }

    /// The saved map, or none when nothing is saved or it cannot be read.
    static func decode(_ data: Data?) -> Keymap {
        guard let data, let keymap = try? JSONDecoder().decode(Keymap.self, from: data) else { return Keymap() }
        return keymap
    }

    /// What the menu item with this id should have: its override, else its default.
    func binding(id: String, default original: KeyShortcut.Binding) -> KeyShortcut.Binding {
        overrides[id] ?? original
    }
}
