import AppIntents
import Foundation

extension Notification.Name {
    /// From a Shortcuts action: userInfo holds "repo" and "message".
    static let intentAsk = Notification.Name("initd.intentAsk")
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

struct InitdShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: AskClaudeIntent(), phrases: ["Ask Claude in \(.applicationName)"], shortTitle: "Ask Claude", systemImageName: "text.bubble")
    }
}
