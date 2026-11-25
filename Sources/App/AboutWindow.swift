import AppKit
import SwiftUI

/// initd ▸ About initd: Glim, the name, the version and one line of what the app is. Flat, in the theme, instead of
/// the system's About panel (which draws the icon and credits in system colours).
enum AboutWindow {
    private static var window: NSWindow?

    static func show() {
        if window == nil {
            let host = NSHostingController(rootView: AboutView())
            host.sizingOptions = [.preferredContentSize] // the window is exactly as large as the view
            let window = NSWindow(contentViewController: host)
            window.title = "About initd"
            window.styleMask = [.titled, .closable, .fullSizeContentView]
            window.titlebarAppearsTransparent = true
            window.titleVisibility = .hidden
            window.isMovableByWindowBackground = true
            window.isReleasedWhenClosed = false
            window.backgroundColor = Theme.background
            window.appearance = Theme.appearance
            window.center()
            self.window = window
        }
        window?.makeKeyAndOrderFront(nil)
    }

    /// The window, for launch actions that picture it.
    static var current: NSWindow? { window }
}

private struct AboutView: View {
    private var version: String {
        let info = Bundle.main.infoDictionary ?? [:]
        let short = info["CFBundleShortVersionString"] as? String ?? "?"
        let build = info["CFBundleVersion"] as? String
        return "Version \(short)" + (build.map { " (\($0))" } ?? "")
    }

    var body: some View {
        VStack(spacing: Space.m) {
            GlimDrawingView(drawing: Glim.icon, cell: GlimCell.about)
                .padding(.bottom, Space.l)
            Text("initd")
                .textStyle(TextStyle.display)
                .foregroundStyle(Color.themeStrong)
            Text(version)
                .textStyle(TextStyle.callout)
                .monospacedDigit()
                .foregroundStyle(Color.themeMuted)
                .textSelection(.enabled)
            Text("A calm, files-first home for Claude Code across all your repos.")
                .textStyle(TextStyle.callout)
                .foregroundStyle(Color.themeText)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, Space.s)
        }
        .padding(.horizontal, Space.x5)
        .padding(.top, Space.x5)
        .padding(.bottom, Space.x4)
        .frame(width: Metric.emptyStateWidth)
        .fixedSize(horizontal: false, vertical: true)
        .background(Color.themeBackground)
        .accessibilityElement(children: .combine)
    }
}
