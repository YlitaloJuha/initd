import AppKit

/// Errors and warnings that runs print (`OutputScanner`, Core): kept per run configuration (`RunProblemStore`),
/// listed in the Problems tool window, marked in the editor, walked with F2 and ⇧F2.
///
///   -open "run:scripts/check.sh"     run a script; its output's places are links, its problems are listed and marked
///   -open "runlink:<n>[|<seconds>]"  follow the n-th link in the run output in front, as a click would
///   -open "runreport:<file>[|<seconds>]"  the run output in front as text, each link as [text → path#L12C5]
///   -open problemnext[:<n>]          F2 (n times) once the file in front has loaded; `problemprev` is ⇧F2
///   -open "problemtip:<line>"        the popover of the problem on that line, as the pointer on its mark shows it
///   -open "problemsreport:<file>"    the problems per run, and what the editor marks in the file in front, as text
extension MainWindowController {
    func wireRunProblems() {
        runs.onConfigurationStart = { run, configuration in
            RunProblemStore.shared.start(configuration: configuration, title: configuration.title, run: run.id)
        }
        runs.onDiagnostics = { id, diagnostics in RunProblemStore.shared.add(diagnostics, run: id) }
    }

    // MARK: Actions

    /// Go ▸ Next Problem (F2) and Previous Problem (⇧F2), as in JetBrains IDEs: the caret to the next error or warning
    /// in the file in front, going round at the ends, with its message.
    @objc func nextProblem(_ sender: Any?) { reader.moveToProblem(forward: true) }
    @objc func previousProblem(_ sender: Any?) { reader.moveToProblem(forward: false) }

    /// This area's part of `validateMenuItem`; nil for items that are not its own.
    func validateRunProblemsMenuItem(_ item: NSMenuItem) -> Bool? {
        switch item.action {
        case #selector(nextProblem(_:)), #selector(previousProblem(_:)):
            return main.overlay == nil && main.visible.reader && reader.canMoveToProblem
        default:
            return nil
        }
    }

    // MARK: Launch actions

    func runProblemsLaunchAction(_ name: String, _ argument: String) -> Bool {
        /// "<value>|<seconds>": the value, and how long to wait first (a run's output and a file take a moment).
        func split(_ argument: String, wait: Double) -> (String, Double) {
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            return (parts.first ?? "", parts.count > 1 ? Double(parts[1]) ?? wait : wait)
        }
        switch name {
        case "runlink":
            let (index, wait) = split(argument, wait: 2)
            DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
                guard let self, let n = Int(index), self.runOutput.links.indices.contains(n - 1) else { return }
                OutputLinks.open(self.runOutput.links[n - 1])
            }
        case "runreport":
            let (path, wait) = split(argument, wait: 2)
            DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
                guard let self else { return }
                try? self.runOutput.report.write(toFile: path, atomically: true, encoding: .utf8)
            }
        case "problemnext", "problemprev":
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
                guard let self else { return }
                for _ in 0..<(Int(argument) ?? 1) { self.reader.moveToProblem(forward: name == "problemnext") }
            }
        case "problemtip":
            // "problemtip:<line>[|<file.png>]": the popover is a floating panel, which window pictures leave out, so
            // it can also be drawn to a file once it shows.
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
                self?.reader.document.showGutterProblemTip(line: Int(parts.first ?? "") ?? 1)
            }
            if parts.count > 1 {
                DispatchQueue.main.asyncAfter(deadline: .now() + 4) { Tooltips.shared.writePicture(to: parts[1]) }
            }
        case "problemsreport":
            let (path, wait) = split(argument, wait: 1)
            DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
                guard let self else { return }
                try? self.problemsReport().write(toFile: path, atomically: true, encoding: .utf8)
            }
        default:
            return false
        }
        return true
    }

    /// The problems per run, and the ones marked in the file in front with the line each is on.
    private func problemsReport() -> String {
        var lines: [String] = []
        for group in RunProblemStore.shared.list.groups {
            lines.append("\(group.title): \(group.summary)")
            for problem in group.problems {
                lines.append("  \(problem.severity.rawValue) \(problem.path):\(problem.line)" + (problem.column.map { ":\($0)" } ?? "") + " \(problem.message)")
            }
        }
        let document = reader.document
        if let text = document.textView.textStorage?.string as NSString? {
            let index = LineIndex(text as String)
            let marked = document.problemPlaces.map { "  line \(index.line(containing: $0.range.location) + 1): \(text.substring(with: $0.range)) · \($0.mark.title) \($0.mark.message)" }
            lines.append("Marked in \(reader.active?.name ?? "nothing"): \(marked.count)")
            lines += marked
            let caret = document.textView.selectedRange().location
            lines.append("Caret on line \(index.line(containing: caret) + 1)")
        }
        return lines.joined(separator: "\n") + "\n"
    }
}
