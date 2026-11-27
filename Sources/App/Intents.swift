import AppIntents
import Foundation

extension Notification.Name {
    /// From a Shortcuts action: userInfo holds "repo" and "message".
    static let intentAsk = Notification.Name("initd.intentAsk")
    static let intentCatchUp = Notification.Name("initd.intentCatchUp")
}

/// Shortcuts and Spotlight: "Ask Claude in a Repo".
struct AskClaudeIntent: AppIntent {
    static var title: LocalizedStringResource = "Ask Claude in a Repo"
    static var description = IntentDescription("Sends a message to Claude in one of your repos and brings initd forward.")
    static var openAppWhenRun = true

    @Parameter(title: "Repo", description: "The repo's folder name")
    var repo: String

    @Parameter(title: "Message")
    var message: String

    @MainActor
    func perform() async throws -> some IntentResult {
        // If this launched the app, give the window a moment to find the repos.
        try? await Task.sleep(nanoseconds: 900_000_000)
        NotificationCenter.default.post(name: .intentAsk, object: nil, userInfo: ["repo": repo, "message": message])
        return .result()
    }
}

/// Shortcuts and Spotlight: "Open Home" (what needs you, and every repo).
struct OpenCatchUpIntent: AppIntent {
    static var title: LocalizedStringResource = "Open Home"
    static var description = IntentDescription("Shows what needs you and what changed in your repos while you were away.")
    static var openAppWhenRun = true

    @MainActor
    func perform() async throws -> some IntentResult {
        try? await Task.sleep(nanoseconds: 300_000_000)
        NotificationCenter.default.post(name: .intentCatchUp, object: nil)
        return .result()
    }
}

struct InitdShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: OpenCatchUpIntent(), phrases: ["Catch me up in \(.applicationName)"], shortTitle: "Home", systemImageName: "house")
        AppShortcut(intent: AskClaudeIntent(), phrases: ["Ask Claude in \(.applicationName)"], shortTitle: "Ask Claude", systemImageName: "text.bubble")
    }
}
