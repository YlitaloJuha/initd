import AppKit

/// Settings ▸ Keymap without a keyboard (`-open settings:keymap` opens the pane):
///
///   -open keymapsearch:<text>            type into its search field
///   -open keymaprecord:<title>           that command's row waiting for keys
///   -open keymappress:<title>|<keys>     keys pressed for a command, as recording would take them ("shift+cmd+f",
///                                        "ctrl+r", "f7"): its shortcut now, or the question when another has them
///   -open keymapreplace / keymapcancel   answer that question
///   -open keymapreset:<title>            back to the menu's own (`keymapreset:all` for every one)
///   -open keymapreport:<file>            every command's shortcut now, as text, with any clashes
///   -open settingssnapshot:[<s>|]<png>   the Settings window drawn into a picture (for when the display sleeps)
extension MainWindowController {
    func keymapLaunchAction(_ name: String, _ argument: String) -> Bool {
        let keymap = KeymapStore.shared
        switch name {
        case "keymapsearch":
            keymap.search = argument
        case "keymaprecord":
            guard let command = keymap.command(titled: argument) else { break }
            keymap.startRecording(command.id)
        case "keymappress":
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            guard parts.count == 2, let command = keymap.command(titled: parts[0]), let binding = KeyShortcut.Binding(spec: parts[1]) else { break }
            keymap.startRecording(command.id)
            keymap.record(binding, for: command.id)
        case "keymapreplace":
            keymap.confirmPending()
        case "keymapcancel":
            keymap.cancelPending()
        case "keymapreset":
            if argument == "all" {
                keymap.resetAll()
            } else if let command = keymap.command(titled: argument) {
                keymap.reset(command.id)
            }
        case "settingssnapshot":
            // "settingssnapshot:[<seconds>|]<file.png>": the Settings window drawn into a PNG, as `snapshot` draws the
            // main one, for when the display sleeps.
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            let delay = parts.count == 2 ? Double(parts[0]) ?? 2 : 2
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) {
                guard let frame = NSApp.windows.first(where: { $0.title == "Settings" })?.contentView?.superview,
                      let rep = frame.bitmapImageRepForCachingDisplay(in: frame.bounds) else { return }
                frame.cacheDisplay(in: frame.bounds, to: rep)
                try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: parts.last ?? argument))
            }
        case "keymapreport":
            var lines = keymap.commands.map { command -> String in
                let binding = keymap.keymap.binding(for: command)
                let menu = keymap.menuBinding(command.id).map { $0 == binding ? "" : " (menu has \($0.text))" } ?? " (no menu item)"
                return "\(command.menu) | \(command.title) | \(binding.isEmpty ? "-" : binding.text)\(keymap.keymap.isChanged(command) ? " (changed)" : "")\(menu)"
            }
            for (binding, ids) in keymap.keymap.clashes(in: keymap.commands) { lines.append("clash \(binding.text): \(ids.joined(separator: ", "))") }
            if let pending = keymap.pending { lines.append("pending \(pending.binding.text) for \(pending.id), held by \(pending.others.map(\.id).joined(separator: ", "))") }
            try? (lines.joined(separator: "\n") + "\n").write(toFile: argument, atomically: true, encoding: .utf8)
        default:
            return false
        }
        return true
    }
}
