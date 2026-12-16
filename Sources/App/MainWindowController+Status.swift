import AppKit

/// Claude's slots in the status bar (model, context, plan usage) and the links the conversation pane needs from the
/// window to send a message: pins and the reader's file.
extension MainWindowController {
    /// Called once at the end of `wire()`.
    func wireClaudeStatus() {
        chat.wireComposer()
        let links = chat.links
        links.pins = { [weak self] id in self?.pins.pins(for: id) ?? [] }
        links.removePin = { [weak self] pin, id in self?.pins.remove(pin, from: id) }
        links.announced = { [weak self] id in self?.pins.announced(for: id) ?? [] }
        links.setAnnounced = { [weak self] keys, id in self?.pins.setAnnounced(keys, for: id) }
        links.statusChanged = { [weak self] in self?.updateClaudeStatus() }
        wireReview() // MainWindowController+Chat.swift
        wireComposerLinks() // MainWindowController+Composer.swift

        // Switching conversations refreshes the pane, which reports its status; follow it with the composer's
        // controls and Claude's slots.
        let previous = chat.onStatus
        chat.onStatus = { [weak self] text in
            previous?(text)
            self?.chat.refreshComposerControls()
            self?.updateClaudeStatus()
        }
        // A pin added or removed changes the chips above the composer.
        pins.objectWillChange.receive(on: RunLoop.main).sink { [weak self] _ in
            DispatchQueue.main.async { self?.chat.refreshComposerControls() }
        }.store(in: &bag)

        status.onModel = { [weak self] anchor in self?.popModelMenu(above: anchor) }
        status.onContext = { [weak self] anchor in self?.popContextMenu(above: anchor) }
        status.onUsage = { [weak self] anchor in self?.popUsageMenu(above: anchor) }
        // Any session's report, in any window, moves the usage shown here.
        PlanUsageStore.shared.$usage.receive(on: RunLoop.main).sink { [weak self] _ in
            DispatchQueue.main.async { self?.updateClaudeStatus() }
        }.store(in: &bag)
    }

    /// Puts the conversation in front's model, context and usage into the status bar. Quiet: nothing shows until the
    /// CLI has said it, and only 80 % or more earns the accent.
    func updateClaudeStatus() {
        // Plan usage is the account's, so it shows with no conversation in front too.
        let plan = PlanUsageStore.shared.current
        status.usageText = plan.text
        guard let conversation = chat.current else {
            status.model = nil
            status.context = nil
            let windows = plan.windows
            let claude = ClaudeStatus(fiveHour: windows.fiveHour, sevenDay: windows.sevenDay)
            status.usage = claude.usage
            status.usageHelp = claude.usageHelp()
            status.usageNeedsYou = claude.usageNeedsYou
            status.usageTip = plan.isEmpty ? nil : TipText.usage(claude)
            return
        }
        let claude = conversation.claudeStatus
        status.model = claude.modelName
        status.context = claude.context
        status.contextHelp = claude.contextHelp
        status.contextNeedsYou = claude.contextNeedsYou
        status.usage = claude.usage
        status.usageHelp = claude.usageHelp()
        status.usageNeedsYou = claude.usageNeedsYou
        status.modelTip = TipText.model(claude)
        status.contextTip = TipText.context(claude)
        status.usageTip = claude.usage == nil ? nil : TipText.usage(claude)
    }

    // MARK: Menus from the status bar

    private func popModelMenu(above anchor: NSView) {
        guard let conversation = chat.current else { return }
        let menu = NSMenu()
        let choices = conversation.provider == .codex ? CodexModels.available : ModelCatalog.choices
        for choice in choices {
            let item = addAction(to: menu, choice.name) { [weak self] in self?.chat.chooseModel(choice.id) }
            item.subtitle = choice.id
            item.state = conversation.chosenModel == choice.id ? .on : .off
        }
        menu.addItem(.separator())
        addAction(to: menu, conversation.provider.product + " default") { [weak self] in self?.chat.chooseModel(nil) }.state = conversation.chosenModel == nil ? .on : .off
        menu.popUp(above: anchor)
    }

    private func popContextMenu(above anchor: NSView) {
        guard let conversation = chat.current else { return }
        let menu = NSMenu()
        for part in conversation.claudeStatus.contextHelp.components(separatedBy: " · ") { addInfo(to: menu, part) }
        menu.addItem(.separator())
        if conversation.provider == .claude {
            addAction(to: menu, "Compact now") { [weak self] in self?.chat.send("/compact") }.isEnabled = !conversation.isRunning
        }
        addAction(to: menu, "New session") { [weak self] in self?.newSession(nil) }
        menu.popUp(above: anchor)
    }

    private func popUsageMenu(above anchor: NSView) {
        guard let conversation = chat.current else { return }
        let menu = NSMenu()
        for part in conversation.claudeStatus.usageHelp().components(separatedBy: " · ") { addInfo(to: menu, part) }
        menu.popUp(above: anchor)
    }

    private func addInfo(to menu: NSMenu, _ title: String) {
        let item = menu.addItem(withTitle: title, action: nil, keyEquivalent: "")
        item.isEnabled = false
    }

    @discardableResult
    func addAction(to menu: NSMenu, _ title: String, _ perform: @escaping () -> Void) -> NSMenuItem {
        let action = StatusMenuAction(perform)
        let item = menu.addItem(withTitle: title, action: #selector(StatusMenuAction.run(_:)), keyEquivalent: "")
        item.target = action
        item.representedObject = action
        return item
    }

    // MARK: The reader's file

    /// Only the editor's explicit Ask Claude actions attach the file or a frozen selection.
    @objc func askAboutReader(_ sender: Any?) {
        reader.askAboutActive()
    }

    func attachFromReader(_ prefix: String) {
        guard let reference = TurnContext.readerReference(prefix), let root = reader.rootPath ?? store.activeRepo?.url.path else {
            chat.previewComposer(prefix)
            return
        }
        let path = reference.path.hasPrefix("/") ? reference.path : (root as NSString).appendingPathComponent(reference.path)
        var item = ContextItem(kind: .file, value: path, title: (path as NSString).lastPathComponent, lines: reference.lines)
        if let lines = reference.lines, reader.active?.path == path, let repo = reader.repo,
           let selection = reader.toolSnapshot(of: repo).selection, selection.lines == lines {
            item.excerpt = selection.text
        }
        chat.attach(item)
    }
}

private final class StatusMenuAction: NSObject {
    private let perform: () -> Void
    init(_ perform: @escaping () -> Void) { self.perform = perform }
    @objc func run(_ sender: Any?) { perform() }
}
