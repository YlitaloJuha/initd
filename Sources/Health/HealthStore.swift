import Foundation
import Combine

/// Repo health for the whole app: the last report per repo, which checks are hidden, and the one alarm allowed
/// outside the health view, a secret that may be committed (`alarms`, shown as a mark on the repo's sidebar row).
/// Checks run detached at utility priority and only read files and ask git, so nothing here blocks the main thread
/// or runs a repo's own code.
final class HealthStore: ObservableObject {
    static let shared = HealthStore()

    struct Entry: Equatable {
        let report: HealthReport
        let checkedAt: Date
    }

    /// The last full report per repo (hidden checks included; read them through `report(for:)`).
    @Published private(set) var entries: [Repo.ID: Entry] = [:]
    /// Repos whose full check is running now.
    @Published private(set) var checking: Set<Repo.ID> = []
    /// Repo -> where a secret may be committed (`tools/upload.py:3`). The only health state shown outside Health.
    @Published private(set) var alarms: [Repo.ID: String] = [:]
    @Published private(set) var hidden: HealthHidden
    /// The repo whose health is in front.
    @Published var shownRepoID: Repo.ID?
    /// Check ids whose "Why?" is open in the health view.
    @Published var openWhy: Set<String> = []
    /// Groups whose passing checks are listed.
    @Published var expandedPassing: Set<String> = []

    private var secretsQueue: [Repo] = []
    private var scanningSecrets = false
    private var secretsScanned: Set<Repo.ID> = []
    /// The last secrets results per repo, so hiding a check can lift the mark without checking again.
    private var lastSecrets: [Repo.ID: [HealthResult]] = [:]

    init(defaults: UserDefaults = .standard) {
        hidden = HealthHidden(stored: defaults.dictionary(forKey: TeachingSettings.hiddenChecks))
    }

    /// The report with hidden checks taken out.
    func report(for repoID: Repo.ID) -> HealthReport? {
        entries[repoID].map { hidden.filter($0.report, repo: repoID) }
    }

    /// Runs every check for a repo, replacing the last report when it finishes.
    func check(_ repo: Repo) {
        guard !checking.contains(repo.id) else { return }
        checking.insert(repo.id)
        let url = repo.url
        let options = TeachingSettings.healthOptions
        Task.detached(priority: .utility) {
            let report = HealthChecks.run(GitRepoFiles(root: url), options: options)
            await MainActor.run {
                self.entries[repo.id] = Entry(report: report, checkedAt: Date())
                self.checking.remove(repo.id)
                self.secretsScanned.insert(repo.id)
                self.updateAlarm(repo.id, report.results)
            }
        }
    }

    /// The two secrets checks only, one repo at a time, for the sidebar mark. Once per launch per repo unless forced
    /// (after a Claude turn ends there).
    func scanSecrets(_ repo: Repo, force: Bool = false) {
        guard force || !secretsScanned.contains(repo.id), !secretsQueue.contains(where: { $0.id == repo.id }) else { return }
        secretsScanned.insert(repo.id)
        secretsQueue.append(repo)
        drainSecrets()
    }

    private func drainSecrets() {
        guard !scanningSecrets, !secretsQueue.isEmpty else { return }
        scanningSecrets = true
        let repo = secretsQueue.removeFirst()
        let url = repo.url
        Task.detached(priority: .utility) {
            let results = HealthChecks.secrets(GitRepoFiles(root: url))
            await MainActor.run {
                self.updateAlarm(repo.id, results)
                self.scanningSecrets = false
                self.drainSecrets()
            }
        }
    }

    private func updateAlarm(_ repoID: Repo.ID, _ results: [HealthResult]) {
        lastSecrets[repoID] = results.filter { $0.check.alarm }
        let alarm = results.first { $0.isAlarm && !hidden.isHidden($0.id, in: repoID) }
        let place = alarm.map { $0.evidence.first ?? $0.check.title }
        if alarms[repoID] != place { alarms[repoID] = place }
    }

    // MARK: Not useful

    func hide(_ id: String, in repoID: Repo.ID) {
        hidden.hide(id, in: repoID)
        saveHidden(repoID)
    }

    func show(_ id: String, in repoID: Repo.ID) {
        hidden.show(id, in: repoID)
        saveHidden(repoID)
    }

    func showAll(in repoID: Repo.ID) {
        for id in hidden.hidden(in: repoID) { hidden.show(id, in: repoID) }
        saveHidden(repoID)
    }

    private func saveHidden(_ repoID: Repo.ID) {
        UserDefaults.standard.set(hidden.stored, forKey: TeachingSettings.hiddenChecks)
        if let results = lastSecrets[repoID] { updateAlarm(repoID, results) }
    }
}
