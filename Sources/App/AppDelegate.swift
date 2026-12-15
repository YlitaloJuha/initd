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
        // Long lines wrap unless the user turns it off (⌥Z), so code and diffs stay in view.
        UserDefaults.standard.register(defaults: ["NSInitialToolTipDelay": Int(Motion.tooltipDelay * 1000), Settings.wrapCode: true])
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
            let host = NSHostingController(rootView: SettingsView(store: store))
            host.sizingOptions = [] // the window's size is the user's, not the content's
            let window = NSWindow(contentViewController: host)
            window.title = "Settings"
            window.styleMask = [.titled, .closable, .miniaturizable, .resizable]
            window.isReleasedWhenClosed = false
            window.appearance = Theme.appearance
            window.contentMinSize = NSSize(width: Metric.settingsMinWidth, height: Metric.settingsMinHeight)
            // A third of the screen's width and two thirds of its height the first time; after that, as left.
            if !window.setFrameUsingName("initd.settings"), let screen = (NSApp.keyWindow?.screen ?? NSScreen.main)?.visibleFrame {
                let size = NSSize(width: max(screen.width / 3, Metric.settingsMinWidth), height: max(screen.height * 2 / 3, Metric.settingsMinHeight))
                window.setFrame(NSRect(x: screen.midX - size.width / 2, y: screen.midY - size.height / 2, width: size.width, height: size.height), display: false)
            }
            window.setFrameAutosaveName("initd.settings")
            settingsWindow = window
        }
        settingsWindow?.makeKeyAndOrderFront(nil)
    }

    /// initd ▸ About initd: Glim, the version and one line (AboutWindow.swift).
    @objc func showAbout(_ sender: Any?) {
        AboutWindow.show()
    }

    /// Files with unsaved edits are asked about first (Save / Don't Save / Cancel).
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard let controller = windowController, controller.reader.hasUnsavedChanges else { return .terminateNow }
        controller.confirmQuit { NSApp.reply(toApplicationShouldTerminate: $0) }
        return .terminateLater
    }

    func applicationWillTerminate(_ notification: Notification) {
        windowController?.shutdown()
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag { windowController?.showWindow(nil) }
        return true
    }

    /// File ▸ Open… accepts individual documents as well as a session folder.
    @objc func openWorkspace(_ sender: Any?) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = true
        panel.allowsMultipleSelection = false
        panel.prompt = "Open"
        panel.message = "Choose a file or a folder to open."
        guard panel.runModal() == .OK, let url = panel.url else { return }
        if url.hasDirectoryPath {
            store.setRoot(url)
        } else {
            if store.root.map({ ReaderPaths.contains($0.path, url.path) }) != true {
                store.setRoot(url.deletingLastPathComponent())
            }
            windowController?.showSelection()
            windowController?.openInReader(.file, path: url.path, keep: true)
        }
    }
}
