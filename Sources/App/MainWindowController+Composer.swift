import AppKit

/// The composer's links to the window: slash commands that open the window's controls, the + menu's pins, and the
/// files an `@` mention completes from. The rules for which command does what are `Core/SlashCommands.swift`.
extension MainWindowController {
    /// Called once, from `wireClaudeStatus`.
    func wireComposerLinks() {
        let links = chat.links
        links.slashAction = { [weak self] action in self?.performSlash(action) }
        links.pinFiles = { [weak self] urls in
            for url in urls { self?.pin(Pin(kind: .file, title: url.lastPathComponent, value: url.path)) }
        }
        links.mentionPaths = { [weak self] query, reply in
            guard let root = self?.chat.current?.target.workingCopy else { return reply([]) }
            let skipping = self?.paletteContext.skipping ?? SkippedFolders.names
            Task {
                let list = await FileIndexStore.shared.list(for: root, skipping: skipping, maxAge: FileSource.maxAge)
                let paths = Self.mentionPaths(query, in: list)
                await MainActor.run { reply(paths) }
            }
        }
    }

    /// The best files for `query`; for a bare `@`, the files nearest the top of the repo (README, the manifests).
    nonisolated static func mentionPaths(_ query: String, in list: FileList, limit: Int = 8) -> [String] {
        guard query.isEmpty else { return list.search(query, limit: limit).map(\.path) }
        return list.paths.sorted { a, b in
            let (da, db) = (a.filter { $0 == "/" }.count, b.filter { $0 == "/" }.count)
            return da != db ? da < db : a.lowercased() < b.lowercased()
        }.prefix(limit).map { $0 }
    }

    private func performSlash(_ action: SlashAction) {
        guard let record = chat.current?.record else { return }
        switch action {
        case .newSession: presentNewSession()
        case .sessions: showTool(.sessions)
        case .rename(let name):
            if let name { chat.rename(record.id, to: name) } else { rename(record) }
        case .closeSession: archive(record)
        case .memory:
            let file = URL(fileURLWithPath: record.workingCopy).appendingPathComponent("CLAUDE.md")
            if FileManager.default.fileExists(atPath: file.path) {
                openInReader(.file, path: file.path, keep: true)
            } else {
                chat.appendNote("/memory: this repo has no CLAUDE.md yet. /init writes one.")
            }
        case .settings(let pane):
            UserDefaults.standard.set(pane, forKey: Settings.pane)
            NSApp.sendAction(#selector(AppDelegate.showSettings(_:)), to: nil, from: nil)
        default: break // the conversation pane answers the rest itself
        }
    }

    // MARK: Launch actions

    func composerLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "plusmenu": // "plusmenu" opens the + menu; "plusmenu:<file>" writes it as text, submenus indented
            if argument.isEmpty {
                // After the other actions: an open menu holds the main thread until it closes.
                DispatchQueue.main.async { [weak self] in self?.chat.composer.showPlusMenu(nil) }
            } else {
                Self.writeNestedMenu(chat.composer.plusMenu(), to: argument)
            }
        case "pluscommands": // "pluscommands" or "pluscommands:skills": that submenu of the + menu, opened on its own for a picture
            let title = argument == "skills" ? "Skills" : "Commands"
            guard let sub = chat.composer.plusMenu().items.first(where: { $0.title == title })?.submenu else { break }
            DispatchQueue.main.async { [weak self] in
                guard let chip = self?.chat.composer else { return }
                sub.popUp(above: chip)
            }
        case "plusattach": // "plusattach:<path>[,<path>]": as Attach files or pictures with those chosen
            chat.composer.onAttachFiles?(argument.split(separator: ",").map { URL(fileURLWithPath: String($0)) })
        case "pluspin": // "pluspin:<path>": as Pin a file or folder with it chosen
            chat.composer.onPinFiles?([URL(fileURLWithPath: argument)])
        case "mention": // "mention" as the + menu's Mention a file; "mention:<text>" also types it, so the file list opens
            chat.focusComposer()
            chat.composer.startMention()
            if !argument.isEmpty { chat.composer.textView.insertText(argument, replacementRange: chat.composer.textView.selectedRange()) }
        default: return false
        }
        return true
    }

    private static func writeNestedMenu(_ menu: NSMenu, to path: String) {
        func lines(_ menu: NSMenu, indent: String) -> [String] {
            menu.items.flatMap { item -> [String] in
                if item.isSeparatorItem { return [indent + "---"] }
                let line = indent + [item.title, item.subtitle ?? "", item.isEnabled ? "" : "(disabled)"].filter { !$0.isEmpty }.joined(separator: " | ")
                return [line] + (item.submenu.map { lines($0, indent: indent + "    ") } ?? [])
            }
        }
        try? (lines(menu, indent: "").joined(separator: "\n") + "\n").write(toFile: path, atomically: true, encoding: .utf8)
    }
}
