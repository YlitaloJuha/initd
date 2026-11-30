import AppKit

/// The Agent Sessions tool window's actions (the view is `SessionsPanel`, its rules `SessionTree` in Sources/Core).
/// A session's row opens it as its tab does; its menu is the tab's menu; a changed file opens the session's diff.
///
///   -open tool:sessions             show the tool window (⌘8)
///   -open sessionunfold:<n>         fold out the n-th session of the tree (1 is the first), as its chevron does
///   -open sessionclick:<n>          click the n-th session's row
///   -open sessionfile:<n>|<k>       click the k-th changed file of the n-th session
///   -open sessionsearch:<text>      search the tree
///   -open sessiontree:<file>        the tree as text, one row a line
///   -open sessiontip:<n>[|<file.png>] the n-th session's detail popover, shown for real by the tree
extension MainWindowController {
    /// A file the session changed, in the editor: the session's diff of it, from before its first change to after its
    /// latest turn, read in the folder the session works in.
    func openSessionDiff(_ file: TurnFile, of record: SessionRecord) {
        guard let subject = SessionTree.diff(file, of: record),
              let repo = store.repos.first(where: { $0.id == record.repo }) else { return }
        let place = record.hasOwnWorkingCopy
            ? Repo(url: URL(fileURLWithPath: record.workingCopy), branch: record.branch, nameOverride: repo.name)
            : repo
        if store.selectedID != repo.id { store.selectedID = repo.id }
        openRevisionDiff(subject, in: place)
    }

    /// The tree's sessions as the panel lists them: by project, open ones then those put aside (when shown).
    private func sessionTreeRows() -> [SessionRecord] {
        let model = SessionTreeModel.of(store)
        return SessionTree.projects(chat.sessions.records, repos: store.repos.map { ($0.id, $0.name) }, selected: store.activeRepo?.id,
                                    current: chat.sessions.currentID, filter: model.searching ? model.filter : "")
            .flatMap { $0.sessions + (model.showsPutAside ? $0.putAside : []) }
    }

    private func sessionTreeRow(_ argument: Substring) -> SessionRecord? {
        let rows = sessionTreeRows()
        guard let n = Int(argument), rows.indices.contains(n - 1) else { return nil }
        return rows[n - 1]
    }

    func sessionTreeLaunchAction(_ name: String, _ argument: String) -> Bool {
        let model = SessionTreeModel.of(store)
        switch name {
        case "sessionunfold":
            guard let record = sessionTreeRow(Substring(argument)) else { break }
            model.unfolded.insert(record.id)
            if record.archived { model.asideOpen.insert(record.repo) }
        case "sessionclick":
            guard let record = sessionTreeRow(Substring(argument)) else { break }
            if record.archived { reopenSession(record) } else { selectSessionTab(record.id) }
        case "sessionfile":
            let parts = argument.split(separator: "|")
            guard parts.count == 2, let record = sessionTreeRow(parts[0]), let k = Int(parts[1]),
                  let files = record.changes?.files, files.indices.contains(k - 1) else { break }
            model.unfolded.insert(record.id)
            model.selectedFile = record.id + "|" + files[k - 1].path
            openSessionDiff(files[k - 1], of: record)
        case "sessiontip":
            let parts = argument.split(separator: "|", maxSplits: 1)
            guard let first = parts.first, let record = sessionTreeRow(first), let content = window?.contentView else { break }
            let state = activity.conversations.first { $0.id == record.id }?.state ?? .idle
            let parent = record.parentID.flatMap { chat.sessions.record($0)?.displayTitle }
            // Over the left tool window's top, where the tree's first rows are.
            let rect = NSRect(x: content.bounds.minX + Metric.toolStrip, y: content.bounds.maxY - 3 * Metric.rowTwoLine,
                              width: Metric.tooltipWidth, height: Metric.rowTwoLine)
            let tip = TipContent(detail: TipText.session(record, state: state, parentTitle: parent, reopens: record.archived),
                                 part: "sessiontip", rect: rect)
            Tooltips.shared.hovering(true, view: content, content: tip)
            if parts.count > 1 {
                let file = String(parts[1])
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { Tooltips.shared.writePicture(to: file) }
            }
        case "sessionsearch":
            model.searching = true
            model.filter = argument
        case "sessiontree":
            let states = Dictionary(activity.conversations.map { ($0.id, $0.state) }, uniquingKeysWith: { first, _ in first })
            var lines: [String] = []
            for project in SessionTree.projects(chat.sessions.records, repos: store.repos.map { ($0.id, $0.name) }, selected: store.activeRepo?.id,
                                                current: chat.sessions.currentID) {
                lines.append("## " + project.name)
                for record in project.sessions + project.putAside {
                    let state = states[record.id] ?? .idle
                    lines.append([record.archived ? "aside" : SessionTabs.mark(state).rawValue, SessionTree.label(record, state: state)].joined(separator: " | "))
                    for file in record.changes?.files ?? [] {
                        lines.append("    \(file.letter) \(file.path) +\(file.added ?? 0) −\(file.removed ?? 0)")
                    }
                }
            }
            try? (lines.joined(separator: "\n") + "\n").write(toFile: argument, atomically: true, encoding: .utf8)
        default:
            return false
        }
        return true
    }
}
