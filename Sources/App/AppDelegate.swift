import AppKit

final class AppDelegate: NSObject, NSApplicationDelegate {
    let store = WorkspaceStore()
    private var windowController: MainWindowController?

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.mainMenu = MainMenu.build()
        let controller = MainWindowController(store: store)
        windowController = controller
        controller.showWindow(nil)
        // `-background YES` keeps the app from taking focus on launch (scripts and tests).
        if !UserDefaults.standard.bool(forKey: "background") { NSApp.activate(ignoringOtherApps: true) }
        store.restore()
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
