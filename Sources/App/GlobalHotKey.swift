import AppKit
import Carbon.HIToolbox

private var hotKeyHandlers: [UInt32: () -> Void] = [:]

/// A system-wide shortcut that works while another app is in front.
/// Uses the Carbon hot key API, which needs no accessibility permission.
final class GlobalHotKey {
    private var reference: EventHotKeyRef?
    private let id: UInt32
    private static var installed = false
    private static var nextID: UInt32 = 1

    /// `keyCode` is a virtual key code such as `kVK_Space`; `modifiers` are Carbon flags such as `controlKey | optionKey`.
    init(keyCode: Int, modifiers: Int, handler: @escaping () -> Void) {
        id = Self.nextID
        Self.nextID += 1
        hotKeyHandlers[id] = handler

        if !Self.installed {
            Self.installed = true
            var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
            InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
                var pressed = EventHotKeyID()
                GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil, MemoryLayout<EventHotKeyID>.size, nil, &pressed)
                hotKeyHandlers[pressed.id]?()
                return noErr
            }, 1, &spec, nil, nil)
        }
        let hotKeyID = EventHotKeyID(signature: OSType(0x494E_4954), id: id) // "INIT"
        RegisterEventHotKey(UInt32(keyCode), UInt32(modifiers), hotKeyID, GetApplicationEventTarget(), 0, &reference)
    }

    deinit {
        if let reference { UnregisterEventHotKey(reference) }
        hotKeyHandlers[id] = nil
    }
}

/// The user's home repo holds what is theirs rather than a project's. Its rules are given to every session.
enum HouseRules {
    private static let names = ["house-rules.md", "HOUSE_RULES.md", "CLAUDE.md"]

    static func file(in home: URL) -> URL? {
        names.map { home.appendingPathComponent($0) }.first { FileManager.default.fileExists(atPath: $0.path) }
    }

    static func load(from home: URL) -> (name: String, text: String)? {
        guard let file = file(in: home), let text = try? String(contentsOf: file, encoding: .utf8), !text.isEmpty else { return nil }
        return (file.lastPathComponent, String(text.prefix(30_000)))
    }
}
