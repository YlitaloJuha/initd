import AppKit

/// The errors and warnings runs printed (`RunProblemStore`), on the file in front: marked when it shows and again
/// whenever a run finds more, and walked with F2 and ⇧F2 (Go ▸ Next Problem, Previous Problem).
extension ReaderViewController {
    func wireRunProblems() {
        NotificationCenter.default.addObserver(forName: .runProblemsChanged, object: nil, queue: .main) { [weak self] _ in
            guard let self, let tab = self.state.active, self.loaded?.id == tab.id else { return }
            self.showRunProblems(for: tab)
        }
    }

    /// Marks the problems in a file tab's code once it is on screen; anything else has none.
    func showRunProblems(for tab: ReaderTab) {
        let problems = tab.kind == .file && loaded?.id == tab.id ? RunProblemStore.shared.problems(in: ReaderPaths.normal(tab.path)) : []
        document.setProblems(problems)
    }

    /// True while the code in front has a problem to go to.
    var canMoveToProblem: Bool { loaded?.id == state.active?.id && document.hasProblems }

    func moveToProblem(forward: Bool) {
        guard canMoveToProblem else { return }
        document.moveToProblem(forward: forward)
    }
}
