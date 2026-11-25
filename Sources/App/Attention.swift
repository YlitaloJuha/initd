import AppKit
import UserNotifications

/// Everything that tells you something needs you while the window is not in front:
/// the Dock badge, a menu bar item, and notifications you can answer in place.
/// It stays quiet otherwise: the menu bar item only exists while a conversation is not idle.
/// What it shows comes from one place, the needs-you state of each conversation (`NeedsYou` in Sources/Core).
final class Attention: NSObject, UNUserNotificationCenterDelegate {
    /// One conversation and its state.
    struct SessionLine {
        let id: String
        let title: String
        let state: NeedsYou.State
    }

    /// (conversation id, allow) from a notification's buttons.
    var onAnswer: ((String, Bool) -> Void)?
    /// Bring this conversation forward.
    var onOpen: ((String) -> Void)?

    private let statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private var askedForPermission = false
    private static let permissionCategory = "permission"

    override init() {
        super.init()
        statusItem.isVisible = false
        statusItem.button?.image = NSImage(systemSymbolName: "sparkle", accessibilityDescription: "initd")
        statusItem.button?.imagePosition = .imageLeading

        let center = UNUserNotificationCenter.current()
        center.delegate = self
        let allow = UNNotificationAction(identifier: "allow", title: "Allow", options: [])
        let deny = UNNotificationAction(identifier: "deny", title: "Deny", options: [])
        center.setNotificationCategories([UNNotificationCategory(identifier: Self.permissionCategory, actions: [allow, deny], intentIdentifiers: [])])
    }

    // MARK: Badge and menu bar

    /// What the menu bar item says now ("2 need you", "1 ready", "1 working"), or "hidden". For launch-action reports.
    private(set) var menuBarTitle = "hidden"

    /// The Dock badge counts conversations that need you, nothing else. The menu bar item shows while any
    /// conversation is not idle, each with its state line.
    func update(_ sessions: [SessionLine]) {
        let waiting = sessions.filter(\.state.needsYou).count
        let label = waiting > 0 ? "\(waiting)" : nil
        if NSApp.dockTile.badgeLabel != label { NSApp.dockTile.badgeLabel = label }

        let shown = sessions.filter { $0.state != .idle && $0.state != .stopped }
            .sorted { ($0.state.rank, $0.title) < ($1.state.rank, $1.title) }
        statusItem.isVisible = !shown.isEmpty
        guard !shown.isEmpty else {
            menuBarTitle = "hidden"
            return
        }
        let ready = shown.filter { if case .ready = $0.state { return true } else { return false } }.count
        let working = shown.filter { if case .working = $0.state { return true } else { return false } }.count
        let failed = shown.count - waiting - ready - working
        menuBarTitle = waiting > 0 ? "\(waiting) need you" : failed > 0 ? "\(failed) stopped" : ready > 0 ? "\(ready) ready" : "\(working) working"
        statusItem.button?.title = " " + menuBarTitle

        let menu = NSMenu()
        for session in shown {
            let item = NSMenuItem(title: session.title, action: #selector(open(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = session.id
            item.subtitle = session.state.line
            item.image = NSImage(systemSymbolName: Self.symbol(session.state), accessibilityDescription: nil)
            menu.addItem(item)
        }
        statusItem.menu = menu
    }

    private static func symbol(_ state: NeedsYou.State) -> String {
        switch state {
        case .waiting: return "exclamationmark.circle"
        case .failed: return "exclamationmark.triangle"
        case .ready: return "checkmark.circle"
        case .working: return "circle.dotted"
        case .idle, .stopped: return "circle"
        }
    }

    @objc private func open(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String else { return }
        NSApp.activate(ignoringOtherApps: true)
        onOpen?(id)
    }

    // MARK: Notifications

    /// One notice per change into a state that wants attention (`NeedsYou.Tracker` never repeats one). Only while the
    /// app is in the background, and never for scripts (`-background YES`): in front, the window already shows it.
    /// Clicking opens the conversation; a permission keeps its Allow and Deny buttons.
    func notify(_ notice: NeedsYou.Notice) {
        guard !NSApp.isActive, !UserDefaults.standard.bool(forKey: "background") else { return }
        let center = UNUserNotificationCenter.current()
        let post = {
            let content = UNMutableNotificationContent()
            content.title = notice.title
            content.body = notice.body
            content.userInfo = ["conversation": notice.conversationID]
            content.threadIdentifier = notice.conversationID
            switch notice.level {
            case .timeSensitive: content.interruptionLevel = .timeSensitive
            case .active: content.interruptionLevel = .active
            case .passive: content.interruptionLevel = .passive
            }
            if notice.isPermission { content.categoryIdentifier = Self.permissionCategory }
            // The notice's key as the identifier: should the same thing be posted again, it replaces the first.
            center.add(UNNotificationRequest(identifier: notice.key, content: content, trigger: nil))
        }
        if askedForPermission {
            post()
        } else {
            askedForPermission = true
            center.requestAuthorization(options: [.alert, .badge, .sound]) { granted, _ in if granted { post() } }
        }
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse, withCompletionHandler done: @escaping () -> Void) {
        let id = response.notification.request.content.userInfo["conversation"] as? String
        let action = response.actionIdentifier
        DispatchQueue.main.async {
            guard let id else { return done() }
            switch action {
            case "allow": self.onAnswer?(id, true)
            case "deny": self.onAnswer?(id, false)
            default:
                NSApp.activate(ignoringOtherApps: true)
                self.onOpen?(id)
            }
            done()
        }
    }
}
