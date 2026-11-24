import AppKit
import UserNotifications

/// Everything that tells you something needs you while the window is not in front:
/// the Dock badge, a menu bar item, and notifications you can answer in place.
/// It stays quiet otherwise: the menu bar item only exists while something is running or waiting.
final class Attention: NSObject, UNUserNotificationCenterDelegate {
    struct SessionLine {
        let id: String
        let title: String
        let waiting: Bool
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

    func update(_ sessions: [SessionLine]) {
        let waiting = sessions.filter(\.waiting).count
        NSApp.dockTile.badgeLabel = waiting > 0 ? "\(waiting)" : nil

        statusItem.isVisible = !sessions.isEmpty
        guard !sessions.isEmpty else { return }
        let working = sessions.count - waiting
        statusItem.button?.title = waiting > 0 ? " \(waiting) waiting" : " \(working)"

        let menu = NSMenu()
        for session in sessions.sorted(by: { $0.waiting && !$1.waiting }) {
            let item = NSMenuItem(title: session.title, action: #selector(open(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = session.id
            item.subtitle = session.waiting ? "Waiting for you" : "Working"
            item.image = NSImage(systemSymbolName: session.waiting ? "exclamationmark.circle" : "circle.dotted", accessibilityDescription: nil)
            menu.addItem(item)
        }
        statusItem.menu = menu
    }

    @objc private func open(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? String else { return }
        NSApp.activate(ignoringOtherApps: true)
        onOpen?(id)
    }

    // MARK: Notifications

    /// Only notifies while the app is in the background; in front, the window already shows it.
    func notify(title: String, body: String, conversationID: String, isPermission: Bool) {
        guard !NSApp.isActive else { return }
        let center = UNUserNotificationCenter.current()
        let post = {
            let content = UNMutableNotificationContent()
            content.title = title
            content.body = body
            content.userInfo = ["conversation": conversationID]
            content.threadIdentifier = conversationID
            if isPermission {
                content.categoryIdentifier = Self.permissionCategory
                content.interruptionLevel = .timeSensitive
            }
            center.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil))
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
