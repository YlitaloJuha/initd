import AppKit
import SwiftUI

final class AppDelegate: NSObject, NSApplicationDelegate {
    let store = WorkspaceStore()
    private var windowController: MainWindowController?
    private var settingsWindow: NSWindow?
    private var appearanceObserver: NSObjectProtocol?

    func applicationWillFinishLaunching(_ notification: Notification) {
        // Every tooltip (AppKit's toolTip and SwiftUI's help) goes through this one default. Registered, not set,
        // so a delay the user chose for all apps still wins.
        UserDefaults.standard.register(defaults: ["NSInitialToolTipDelay": Int(Motion.tooltipDelay * 1000)])
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.mainMenu = MainMenu.build()
        let controller = MainWindowController(store: store)
        windowController = controller
        controller.showWindow(nil)
        // `-background YES` keeps the app from taking focus on launch (scripts and tests).
        if !UserDefaults.standard.bool(forKey: "background") { NSApp.activate(ignoringOtherApps: true) }
        store.restore()
        // Follow the Appearance setting as soon as it changes.
        appearanceObserver = NotificationCenter.default.addObserver(forName: UserDefaults.didChangeNotification, object: nil, queue: .main) { _ in
            for window in NSApp.windows where window.appearance?.name != Theme.appearance?.name { window.appearance = Theme.appearance }
        }
    }

    /// initd ▸ Settings…
    @objc func showSettings(_ sender: Any?) {
        if settingsWindow == nil {
            let window = NSWindow(contentViewController: NSHostingController(rootView: SettingsView(store: store)))
            window.title = "Settings"
            window.styleMask = [.titled, .closable]
            window.isReleasedWhenClosed = false
            window.appearance = Theme.appearance
            window.center()
            settingsWindow = window
        }
        settingsWindow?.makeKeyAndOrderFront(nil)
    }

    /// initd ▸ About initd: Glim, the version and one line (AboutWindow.swift).
    @objc func showAbout(_ sender: Any?) {
        AboutWindow.show()
    }

    func applicationWillTerminate(_ notification: Notification) {
        windowController?.shutdown()
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag { windowController?.showWindow(nil) }
        return true
    }

    /// File ▸ Open Workspace… — pick the folder that holds your repos.
    @objc func openWorkspace(_ sender: Any?) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.prompt = "Open"
        panel.message = "Choose the folder that holds your repos."
        guard panel.runModal() == .OK, let url = panel.url else { return }
        store.setRoot(url)
    }
}
