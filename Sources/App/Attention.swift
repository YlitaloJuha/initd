import AppKit
import Combine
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
        statusItem.button?.imagePosition = .imageLeading
        showGlim()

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
        appState = Glim.appState(sessions.map(\.state))
        showGlim()
        statusItem.isVisible = !shown.isEmpty || forcedState != nil
        guard !shown.isEmpty else {
            menuBarTitle = forcedState == nil ? "hidden" : "forced"
            statusItem.button?.title = ""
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
            item.image = Self.mark(session.state)
            menu.addItem(item)
        }
        statusItem.menu = menu
    }

    // MARK: Glim in the menu bar

    /// The most urgent state over all conversations.
    private var appState = Glim.State.quiet
    /// Set by the `glim:<state>` launch action to picture a state; nil follows the conversations.
    var forcedState: Glim.State? {
        didSet {
            showGlim()
            if let forcedState {
                statusItem.isVisible = true
                if menuBarTitle == "hidden" { menuBarTitle = "forced " + forcedState.rawValue }
            }
        }
    }

    /// What the menu bar's Glim shows now.
    var glimState: Glim.State { forcedState ?? appState }

    private var ticking: AnyCancellable?

    /// A template image (the system's black or white) for every state but needs you, which keeps its orange lamp
    /// and body. While Claude works it follows the shared clock; otherwise nothing ticks.
    private func showGlim() {
        let state = glimState
        if state == .working, ticking == nil {
            GlimClock.shared.start()
            ticking = GlimClock.shared.$frame.removeDuplicates().sink { [weak self] frame in self?.setImage(.working, frame: frame) }
        } else if state != .working, ticking != nil {
            ticking = nil
            GlimClock.shared.stop()
        }
        if state != .working { setImage(state, frame: 0) }
    }

    private func setImage(_ state: Glim.State, frame: Int) {
        let image = Glim.isTemplate(state) ? Glim.image(state, frame: frame, look: .template) : Glim.menuBarImage(state, frame: frame)
        image.accessibilityDescription = "initd: " + state.label
        statusItem.button?.image = image
    }

    /// The menu bar item's image as it would draw now, for a launch action that pictures it (a status item does not
    /// show in window pictures): its bitmap on a flat bar of the given appearance, `scale` pixels per point.
    func menuBarPicture(dark: Bool, scale: CGFloat) -> NSBitmapImageRep? {
        guard let image = statusItem.button?.image else { return nil }
        let bar = NSSize(width: image.size.width + 16, height: 24)
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(bar.width * scale), pixelsHigh: Int(bar.height * scale),
                                         bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                                         bytesPerRow: 0, bitsPerPixel: 0), let context = NSGraphicsContext(bitmapImageRep: rep) else { return nil }
        rep.size = bar
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = context
        context.cgContext.scaleBy(x: scale, y: scale) // the bitmap counts pixels; draw in points
        context.imageInterpolation = .none
        let appearance = NSAppearance(named: dark ? .darkAqua : .aqua)!
        appearance.performAsCurrentDrawingAppearance {
            // The flat greys of a menu bar without wallpaper behind it.
            NSColor(white: dark ? 0.165 : 0.925, alpha: 1).setFill()
            NSRect(origin: .zero, size: bar).fill()
            let target = NSRect(x: 8, y: (bar.height - image.size.height) / 2, width: image.size.width, height: image.size.height)
            if image.isTemplate {
                // What the system does with a template: its alpha in the bar's ink.
                let tinted = NSImage(size: image.size, flipped: false) { rect in
                    image.draw(in: rect)
                    (dark ? NSColor.white : NSColor.black).withAlphaComponent(0.9).set()
                    rect.fill(using: .sourceIn)
                    return true
                }
                tinted.draw(in: target)
            } else {
                image.draw(in: target)
            }
        }
        NSGraphicsContext.restoreGraphicsState()
        return rep
    }

    /// A menu row's mark: Glim in that conversation's state, still (the menu is read, not watched).
    private static func mark(_ state: NeedsYou.State) -> NSImage {
        let glim = Glim.state(state)
        return Glim.isTemplate(glim) ? Glim.image(glim, look: .template) : Glim.menuBarImage(glim)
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
