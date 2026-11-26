import AppKit

/// The model watcher on the window's surfaces: the drifting state in the status bar's Claude slot (with Glim), the
/// menu of reasons behind it, and the launch actions that show each state. The conversation's side is
/// `ChatViewController+Watcher.swift`.
extension MainWindowController {
    /// The status bar's words for the conversation in front, or nil when the watcher is off or sees nothing.
    func watcherStatus(_ conversation: Conversation) -> (text: String, help: String)? {
        guard WatcherSettings.enabled, conversation.ladder.showsDrifting, let text = conversation.ladder.statusText else { return nil }
        var help = (conversation.ladder.reading?.reasons ?? []).joined(separator: "; ")
        help += (help.isEmpty ? "" : ". ") + "Symptoms that often come with a struggling session, not a measure of answer quality."
        return (text, help)
    }

    /// The reasons, what the check said and cost, and what can be done, as a menu over the status bar.
    func driftMenu() -> NSMenu? {
        guard let conversation = chat.current, WatcherSettings.enabled, conversation.ladder.showsDrifting else { return nil }
        let ladder = conversation.ladder
        let menu = NSMenu()
        for reason in ladder.reading?.reasons ?? [] { info(menu, "• " + reason) }
        switch ladder.stage {
        case .judging: info(menu, "A check on Opus 5.5 is reading a digest of this session…")
        case .signalsOnly(_, let why): info(menu, why)
        default: if let summary = conversation.verdict?.summary, !summary.isEmpty { info(menu, "Check: " + summary) }
        }
        info(menu, ladder.costLine)
        info(menu, "Symptoms, not a measure of answer quality.")
        menu.addItem(.separator())
        if case .offerCompact = ladder.stage {
            action(menu, "Compact, keeping what the check listed") { [weak self] in self?.chat.performDrift(.compact) }
        }
        action(menu, "Dismiss") { [weak self] in self?.chat.performDrift(.dismiss) }
        let kinds = ladder.reading?.signals.map(\.kind) ?? []
        if !kinds.isEmpty {
            let item = menu.addItem(withTitle: "Not useful", action: nil, keyEquivalent: "")
            let sub = NSMenu()
            for kind in kinds { action(sub, "Stop counting " + kind.title.lowercased()) { [weak self] in self?.chat.performDrift(.mute(kind)) } }
            item.submenu = sub
        }
        action(menu, "Model watcher settings…") { NSApp.sendAction(#selector(AppDelegate.showSettings(_:)), to: nil, from: nil) }
        return menu
    }

    func popDriftMenu(above anchor: NSView) {
        driftMenu()?.popUp(above: anchor)
    }

    private func info(_ menu: NSMenu, _ title: String) {
        let item = menu.addItem(withTitle: title, action: nil, keyEquivalent: "")
        item.isEnabled = false
    }

    private func action(_ menu: NSMenu, _ title: String, _ perform: @escaping () -> Void) {
        let target = WatcherMenuAction(perform)
        let item = menu.addItem(withTitle: title, action: #selector(WatcherMenuAction.run(_:)), keyEquivalent: "")
        item.target = target
        item.representedObject = target
    }

    // MARK: Launch actions

    func watcherLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        // "drift:compact|suggest|judging|signals": the conversation in front in that state, without a model or a CLI.
        // Needs -modelWatcher YES, as the setting would.
        case "drift": chat.previewDrift(argument)
        // With the fake CLI and scripts/fixtures/stream/drift.jsonl (and -fakeJudge): accepts the compact once the
        // card offers it, as the Compact button would.
        case "driftaccept": chat.acceptDriftCompactWhenOffered()
        // "driftsend:<text>": the next message, once the watcher's compact has finished.
        case "driftsend": chat.sendAfterDriftCompact(argument)
        // "driftsuggest:<title>": chooses that suggestion once the card shows it ("driftsuggest:Start fresh with a handoff").
        case "driftsuggest": chat.chooseDriftSuggestionWhenOffered(argument)
        // "driftreport:<seconds>|<file>": what the watcher holds and shows, written that many seconds later.
        case "driftreport":
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            let delay = parts.count == 2 ? Double(parts[0]) ?? 2 : 2
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
                guard let self, let path = parts.last else { return }
                var text = self.chat.driftReport()
                text += "status bar: " + (self.status.claude.map { "\($0)" } ?? "none") + "\n"
                if let menu = self.driftMenu() {
                    text += "menu:\n" + menu.items.map { $0.isSeparatorItem ? "  ---" : "  " + $0.title + ($0.submenu.map { " ▸ " + $0.items.map(\.title).joined(separator: ", ") } ?? "") }.joined(separator: "\n") + "\n"
                }
                try? text.write(toFile: path, atomically: true, encoding: .utf8)
            }
        default: return false
        }
        return true
    }
}

private final class WatcherMenuAction: NSObject {
    private let perform: () -> Void
    init(_ perform: @escaping () -> Void) { self.perform = perform }
    @objc func run(_ sender: Any?) { perform() }
}
