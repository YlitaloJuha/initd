import AppKit

/// Session ▸ Earlier Conversations: every conversation put aside for the repo in front, filled in as the menu opens.
final class EarlierConversationsMenu: NSMenu, NSMenuDelegate {
    init() {
        super.init(title: "Earlier Sessions")
        delegate = self
        autoenablesItems = false
    }

    required init(coder: NSCoder) { fatalError("not used") }

    private var chat: ChatViewController? {
        (NSApp.mainWindow?.windowController as? MainWindowController)?.chat
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        removeAllItems()
        let list = chat?.earlierConversations ?? []
        guard !list.isEmpty else {
            addItem(withTitle: "None yet", action: nil, keyEquivalent: "").isEnabled = false
            return
        }
        for item in list {
            let row = addItem(withTitle: item.displayTitle, action: #selector(reopen(_:)), keyEquivalent: "")
            row.subtitle = item.detail()
            row.target = self
            row.representedObject = item.id
            row.isEnabled = true
        }
    }

    @objc private func reopen(_ sender: NSMenuItem) {
        guard let chat, let id = sender.representedObject as? String,
              let item = chat.earlierConversations.first(where: { $0.id == id }) else { return }
        (NSApp.mainWindow?.windowController as? MainWindowController)?.main.reveal(.conversation)
        chat.reopen(item)
    }
}
