import Foundation
import Combine

extension Notification.Name {
    /// The errors and warnings from runs changed (`RunProblemStore`): the editor marks the file in front again.
    static let runProblemsChanged = Notification.Name("initd.runProblemsChanged")
}

/// The errors and warnings runs printed, per run configuration (`RunProblemList`, Core): listed in the Problems tool
/// window under their run, and marked in the editor on their lines. A configuration that runs again starts over.
/// Problems arrive a line at a time; the editor hears about them at most a few times a second.
final class RunProblemStore: ObservableObject {
    static let shared = RunProblemStore()

    @Published private(set) var list = RunProblemList()
    private var notifyQueued = false

    /// A run began from a configuration: its group empties and comes first.
    func start(configuration: RunConfiguration, title: String, run: UUID) {
        list.start(configuration: configuration.id, title: title, run: run)
        changed()
    }

    func add(_ diagnostics: [Diagnostic], run: UUID) {
        if list.add(diagnostics, run: run) { changed() }
    }

    /// Forgets a configuration's problems (the group's ✕ in the Problems tool window).
    func clear(configuration id: String) {
        list.clear(configuration: id)
        changed()
    }

    /// The problems in one file, and the run each came from, in the order of the file.
    func problems(in path: String) -> [(problem: Diagnostic, source: String)] {
        list.problems(in: path).map { problem in
            (problem, list.groups.first { $0.problems.contains(problem) }?.title ?? "a run")
        }
    }

    private func changed() {
        guard !notifyQueued else { return }
        notifyQueued = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
            self?.notifyQueued = false
            NotificationCenter.default.post(name: .runProblemsChanged, object: nil)
        }
    }
}
