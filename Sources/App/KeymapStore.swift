import AppKit
import Carbon.HIToolbox

/// Settings ▸ Keymap's state, and the one place the user's shortcuts meet the menu bar. At launch it reads every
/// main-menu command and the shortcut it was built with (`MainMenu.build` calls `install`), then lays the saved
/// overrides over them; every change is saved and laid over again. Tooltips, the palette's keycaps and the menus
/// read the menu items, so they all follow. The rules (conflicts, saving) are `Core/Keymap.swift`.
@MainActor
final class KeymapStore: ObservableObject {
    static let shared = KeymapStore()

    /// Every titled main-menu command, in menu order.
    @Published private(set) var commands: [KeymapCommand] = []
    @Published private(set) var keymap: Keymap
    @Published var search = ""
    /// The command whose row waits for keys.
    @Published private(set) var recording: String?
    /// A recorded shortcut that other commands already have, waiting for Replace or Cancel.
    @Published private(set) var pending: Pending?
    /// Why the last keys pressed could not be a shortcut, under that command's row.
    @Published private(set) var refusal: (id: String, text: String)?

    struct Pending: Equatable {
        let id: String
        let binding: KeyShortcut.Binding
        let others: [KeymapCommand]
    }

    /// The menu items of each command (the visible one; second shortcuts on hidden items stay as built).
    private var items: [String: [NSMenuItem]] = [:]
    private var monitor: Any?

    private init() {
        keymap = Self.remembers ? Keymap.decode(UserDefaults.standard.data(forKey: Keymap.defaultsKey)) : Keymap()
    }

    /// Screenshot runs (`-windowSize`) neither read nor write the saved shortcuts, as with the tool-window layout:
    /// pictures never depend on the last run, and never change what the next ordinary launch has.
    private static var remembers: Bool {
        UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)["windowSize"] == nil
    }

    // MARK: The menu bar

    /// Reads the freshly built menu's commands and defaults, and puts the user's shortcuts on it.
    func install(on menu: NSMenu) {
        var found: [KeymapCommand] = []
        var alternates: [String: [KeyShortcut.Binding]] = [:]
        items = [:]
        func walk(_ menu: NSMenu, _ path: [String]) {
            for item in menu.items where !item.isSeparatorItem {
                if let submenu = item.submenu {
                    // Earlier Sessions fills itself as it opens: its items are sessions, not commands.
                    if !(submenu is EarlierConversationsMenu) { walk(submenu, path + [submenu.title]) }
                    continue
                }
                guard let action = item.action else { continue }
                var id = KeymapCommand.id(action: NSStringFromSelector(action), tag: item.tag)
                let binding = Self.binding(of: item)
                if item.title.isEmpty {
                    if !binding.isEmpty { alternates[id, default: []].append(binding) }
                    continue
                }
                if items[id] != nil { id += "|" + item.title }
                items[id] = [item]
                found.append(KeymapCommand(id: id, title: item.title, menu: path.joined(separator: " ▸ "), defaultBinding: binding))
            }
        }
        walk(menu, [])
        commands = found.map { command in
            var command = command
            command.alternates = alternates[command.id] ?? []
            return command
        }
        apply()
    }

    /// The shortcut a menu item has now.
    static func binding(of item: NSMenuItem) -> KeyShortcut.Binding {
        KeyShortcut.Binding(key: item.keyEquivalent, modifiers: modifiers(item.keyEquivalentModifierMask))
    }

    static func modifiers(_ flags: NSEvent.ModifierFlags) -> KeyShortcut.Modifiers {
        var modifiers: KeyShortcut.Modifiers = []
        if flags.contains(.control) { modifiers.insert(.control) }
        if flags.contains(.option) { modifiers.insert(.option) }
        if flags.contains(.shift) { modifiers.insert(.shift) }
        if flags.contains(.command) { modifiers.insert(.command) }
        return modifiers
    }

    static func flags(_ modifiers: KeyShortcut.Modifiers) -> NSEvent.ModifierFlags {
        var flags: NSEvent.ModifierFlags = []
        if modifiers.contains(.control) { flags.insert(.control) }
        if modifiers.contains(.option) { flags.insert(.option) }
        if modifiers.contains(.shift) { flags.insert(.shift) }
        if modifiers.contains(.command) { flags.insert(.command) }
        return flags
    }

    /// Every command's menu item gets the shortcut it has now: the user's, else the menu's own.
    private func apply() {
        for command in commands {
            let binding = keymap.binding(for: command)
            for item in items[command.id] ?? [] {
                item.keyEquivalent = binding.key
                item.keyEquivalentModifierMask = Self.flags(binding.modifiers)
            }
        }
    }

    private func save() {
        if !Self.remembers {
            // Nothing written in a screenshot run.
        } else if keymap.isEmpty {
            UserDefaults.standard.removeObject(forKey: Keymap.defaultsKey)
        } else if let data = keymap.encoded() {
            UserDefaults.standard.set(data, forKey: Keymap.defaultsKey)
        }
        apply()
    }

    func command(_ id: String) -> KeymapCommand? { commands.first { $0.id == id } }

    /// What the command's menu item answers to now (for checking that a change reached the menu bar).
    func menuBinding(_ id: String) -> KeyShortcut.Binding? { items[id]?.first.map(Self.binding(of:)) }

    /// The command with this title (for launch actions), the first when several share it.
    func command(titled title: String) -> KeymapCommand? {
        commands.first { $0.title.caseInsensitiveCompare(title) == .orderedSame }
    }

    // MARK: Changing shortcuts

    /// A click on a row: the next keys pressed become its shortcut. Escape stops; Delete takes the shortcut away.
    func startRecording(_ id: String) {
        recording = id
        pending = nil
        refusal = nil
        guard monitor == nil else { return }
        // A local monitor sees keys before the menu does, so a shortcut in use can still be recorded.
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            let taken = MainActor.assumeIsolated { self?.recorded(event) ?? false }
            return taken ? nil : event
        }
    }

    func stopRecording() {
        recording = nil
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }

    /// A key pressed while a row records: true when it was taken (every key is, so none reaches the menu).
    private func recorded(_ event: NSEvent) -> Bool {
        guard let id = recording else { return false }
        let plain = event.modifierFlags.intersection([.command, .control, .option, .shift]).isEmpty
        if plain, Int(event.keyCode) == kVK_Escape {
            stopRecording()
            return true
        }
        if plain, Int(event.keyCode) == kVK_Delete || Int(event.keyCode) == kVK_ForwardDelete {
            stopRecording()
            assign(.none, to: id)
            return true
        }
        if let binding = Self.binding(from: event) { record(binding, for: id) }
        return true
    }

    /// Keys pressed for a command: its shortcut now, or a question when others have it, or a reason it can't be.
    func record(_ binding: KeyShortcut.Binding, for id: String) {
        guard binding.isUsable else {
            refusal = (id, "\(binding.text) would get in the way of typing. Add ⌘, ⌃ or ⌥.")
            return
        }
        stopRecording()
        refusal = nil
        guard let command = command(id) else { return }
        let others = keymap.conflicts(binding, for: id, in: commands)
        if others.isEmpty {
            assign(binding, to: id)
        } else {
            pending = Pending(id: command.id, binding: binding, others: others)
        }
    }

    /// The keys of a key press, as a menu item would hold them. Shift that made another character ("}" from "]") is
    /// part of the key, as AppKit's menus have it; on a letter it stays a modifier.
    static func binding(from event: NSEvent) -> KeyShortcut.Binding? {
        guard let key = event.charactersIgnoringModifiers, !key.isEmpty else { return nil }
        var modifiers = modifiers(event.modifierFlags)
        let isLetter = key.count == 1 && key.first?.isLetter == true
        if modifiers.contains(.shift), !isLetter, let unshifted = event.characters(byApplyingModifiers: []), unshifted != key {
            modifiers.remove(.shift)
        }
        return KeyShortcut.Binding(key: key, modifiers: modifiers)
    }

    func assign(_ binding: KeyShortcut.Binding, to id: String) {
        guard let command = command(id) else { return }
        keymap.assign(binding, to: command)
        pending = nil
        save()
    }

    /// Replace: the pending shortcut moves to its command, and the others lose it.
    func confirmPending() {
        guard let pending, let command = command(pending.id) else { return }
        keymap.assign(pending.binding, to: command, takingFrom: pending.others)
        self.pending = nil
        save()
    }

    func cancelPending() {
        pending = nil
    }

    func reset(_ id: String) {
        guard let command = command(id) else { return }
        keymap.reset(command)
        save()
    }

    func resetAll() {
        stopRecording()
        pending = nil
        refusal = nil
        keymap.resetAll()
        save()
    }

    /// The commands a search finds, grouped by menu in menu order.
    var groups: [(menu: String, commands: [KeymapCommand])] {
        var groups: [(menu: String, commands: [KeymapCommand])] = []
        for command in commands where command.matches(search, binding: keymap.binding(for: command)) {
            if let last = groups.indices.last, groups[last].menu == command.menu {
                groups[last].commands.append(command)
            } else {
                groups.append((command.menu, [command]))
            }
        }
        return groups
    }
}
