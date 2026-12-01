import AppKit

/// Edit ▸ Find in Files… (⇧⌘F) and Replace in Files… (⇧⌘R), as in JetBrains IDEs: the Find in Files tool window on
/// the left (`FindInFilesPanel`, its state `FindInFilesModel`, the rules `Core/FindInFiles.swift`), the query taken
/// from the editor's selection when there is one.
///
///   -open findinfiles:<text>          the tool window with that text searched
///   -open findoptions:<case,word,regex>  turn those toggles on (any of them, comma-separated)
///   -open findmask:<globs>            the file mask ("*.ts, !*.test.ts")
///   -open replaceinfiles:<text>|<new> Replace open, with the preview of each line
///   -open findselect:<n>              the n-th result line selected, as the arrow keys would
///   -open findopen                    Return: the selected line (or the first) in the editor
///   -open findreplace:all             Replace all without asking (`findreplace:ask` as the button does, asking
///                                     first; `findreplace:file=<path>` one file)
///   -open findundo                    the foot's Undo
///   -open findreport:<file>           the summary, the results and the foot's note as text
///   -open findwait:<seconds>          the next ones wait that long (for `type:` and other edits to finish)
/// Each runs in turn, once the search or replace before it has finished.
extension MainWindowController {
    var findInFilesModel: FindInFilesModel { FindInFilesModel.of(store) }

    @objc func findInFiles(_ sender: Any?) {
        showTool(.findInFiles)
        findInFilesModel.begin(with: selectedEditorText(), replacing: false)
    }

    @objc func replaceInFiles(_ sender: Any?) {
        showTool(.findInFiles)
        findInFilesModel.begin(with: selectedEditorText(), replacing: true)
    }

    /// The text selected in the file in front, when the editor shows and something is selected.
    private func selectedEditorText() -> String? {
        guard tools.layout.isShown(.editor), reader.active?.kind == .file else { return nil }
        let view = reader.document.textView
        let range = view.selectedRange()
        guard range.length > 0, range.length < 500 else { return nil }
        return (view.string as NSString).substring(with: range)
    }

    /// The menu items of this area (and the editor's Git Blame): nil for anything else.
    func validateEditorToolsMenuItem(_ item: NSMenuItem) -> Bool? {
        switch item.action {
        case #selector(findInFiles(_:)), #selector(replaceInFiles(_:)):
            return store.activeWorkingCopy != nil
        case #selector(toggleBlame(_:)):
            return validateBlameMenuItem(item)
        default:
            return nil
        }
    }

    func findInFilesLaunchAction(_ name: String, _ argument: String) -> Bool {
        let model = findInFilesModel
        switch name {
        case "findinfiles":
            findStep {
                self.showTool(.findInFiles)
                model.query.text = argument
                model.search()
            }
        case "findoptions":
            findStep {
                let options = Set(argument.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) })
                model.query.matchCase = options.contains("case")
                model.query.wholeWord = options.contains("word")
                model.query.regex = options.contains("regex")
                model.search()
            }
        case "findmask":
            findStep {
                model.query.mask = argument
                model.search()
            }
        case "replaceinfiles":
            findStep {
                let parts = argument.split(separator: "|", maxSplits: 1, omittingEmptySubsequences: false).map(String.init)
                self.showTool(.findInFiles)
                model.replacing = true
                model.replacement = parts.count > 1 ? parts[1] : ""
                model.query.text = parts[0]
                model.search()
            }
        case "findwait":
            findStep { FindSteps.holdUntil = Date().addingTimeInterval(Double(argument) ?? 1) }
        case "findselect":
            let times = max(1, Int(argument) ?? 1)
            findStep { for _ in 0..<times { model.moveSelection(by: 1) } }
        case "findopen":
            findStep { model.openSelected() }
        case "findreplace":
            findStep {
                if argument.hasPrefix("file=") {
                    model.replace(.file(String(argument.dropFirst(5))))
                } else if argument == "ask" {
                    model.replace(.all) // the button: asks first
                } else {
                    model.replace(.all, confirmed: true)
                }
            }
        case "findundo":
            findStep { model.undoReplace() }
        case "findreport":
            findStep {
                var lines = [model.results.summary]
                for file in model.results.files {
                    lines.append(file.path)
                    for hit in file.hits {
                        let excerpt = model.preview(hit)
                        let marked = excerpt.segments.map { segment -> String in
                            switch segment.kind {
                            case .plain: return segment.text
                            case .match: return "[" + segment.text + "]"
                            case .removed: return "[-" + segment.text + "-]"
                            case .inserted: return "{+" + segment.text + "+}"
                            }
                        }.joined()
                        lines.append("  \(hit.line)\(model.selection == hit.id ? "*" : ""): \(marked)")
                    }
                }
                if let note = model.note { lines.append("note: " + note + (model.lastReplace != nil ? " (undo)" : "")) }
                try? (lines.joined(separator: "\n") + "\n").write(toFile: argument, atomically: true, encoding: .utf8)
            }
        default:
            return false
        }
        return true
    }

    /// Launch actions come all at once; each of these runs in turn, once the search (or replace) before it has
    /// finished and any `findwait` is over.
    private func findStep(_ step: @escaping () -> Void) {
        FindSteps.queue.append(step)
        runFindSteps()
    }

    private func runFindSteps(waited: TimeInterval = 0) {
        guard !FindSteps.running, !FindSteps.queue.isEmpty else { return }
        FindSteps.running = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
            guard let self else { return }
            let model = self.findInFilesModel
            FindSteps.running = false
            if (model.searching || model.busy || Date() < FindSteps.holdUntil), waited < 15 {
                self.runFindSteps(waited: waited + 0.25)
                return
            }
            FindSteps.queue.removeFirst()()
            self.runFindSteps()
        }
    }
}

/// The launch actions waiting their turn (`findStep`).
@MainActor
private enum FindSteps {
    static var queue: [() -> Void] = []
    static var running = false
    static var holdUntil = Date.distantPast
}
