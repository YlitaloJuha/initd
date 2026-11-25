import SwiftUI

/// The one health signal outside the health view: a small red triangle after a repo's name in the sidebar when a
/// secret may be committed there. Clicking it opens that repo's health. Appearing starts a quiet secrets scan of the
/// repo (once per launch), and the scan runs again when a Claude turn there ends.
struct SecretMark: View {
    let repo: Repo
    let workspace: WorkspaceStore
    /// Claude has a turn running in this repo; when it ends, files may have changed.
    var claudeRunning = false
    @ObservedObject private var health = HealthStore.shared

    var body: some View {
        HStack(spacing: 0) {
            if let place = health.alarms[repo.id] {
                Button {
                    MainWindowController.owning(workspace: workspace)?.showHealth(of: repo)
                } label: {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .font(.system(size: IconSize.small))
                        .foregroundStyle(Color.themeRemoved)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("A secret may be committed here (\(place)). Click to open Health.")
                .accessibilityLabel("Secret found in \(repo.name)")
            }
        }
        .onAppear { health.scanSecrets(repo) }
        .onChange(of: claudeRunning) { _, running in
            if !running { health.scanSecrets(repo, force: true) }
        }
    }
}
