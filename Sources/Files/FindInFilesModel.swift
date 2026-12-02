import AppKit

/// The Find in Files tool window's state: the query, the results as they stream in, and Replace with its undo.
///
/// Git searches off the main thread (`GitGrep.stream`), typing waits a moment and a new query stops the one before.
/// Open files with unsaved edits are searched from their text, not the disk. Replace goes through the editor: an
/// open file's buffer takes the change on its own undo history (and is saved when it had nothing unsaved before);
/// any other file is written only while the disk still holds what was read (`SaveCheck`), the safe way
/// (`FileSave`), in its own encoding and line endings (`TextFileFormat`); that writing is `MultiFileEdit`, which Rename
/// shares. The rules are in `FindInFiles.swift`.
@MainActor
final class FindInFilesModel: ObservableObject {
    @Published var query = FindQuery() { didSet { if query != oldValue { queryChanged() } } }
    @Published var replacement = ""
    /// The replace field is open: the results preview what Replace would do.
    @Published var replacing = false
    @Published private(set) var results = FindResults()
    @Published private(set) var searching = false
    /// Why the search found nothing to show: a broken regular expression, or git failing.
    @Published private(set) var problem: String?
    /// The selected result line (`FindHit.id`).
    @Published var selection: String?
    /// Files whose lines are folded away.
    @Published var folded: Set<String> = []
    /// What the last Replace changed, for Undo.
    @Published private(set) var lastReplace: MultiFileEdit.Record?
    /// The last Replace or Undo, in a line at the foot.
    @Published var note: String?
    /// Bumped to put the keyboard in the query field (⇧⌘F, ⇧⌘R).
    @Published private(set) var focusRequest = 0
    /// A Replace or its Undo is under way: one at a time.
    @Published private(set) var busy = false
    /// The matcher for the results shown: their highlights and the replace preview.
    private(set) var matcher: FindMatcher?

    /// Lines and files the user dismissed: Replace All leaves them alone. Cleared by a new query.
    private var dismissedLines: [String: Set<Int>] = [:]
    private var dismissedFiles: Set<String> = []
    private var searchTask: Task<Void, Never>?

    /// Results shown at most; the search stops there.
    static let limit = 5000
    /// Lines per file at most, so one generated file cannot fill the list.
    static let perFile = 500
    /// How long typing rests before the search starts.
    private static let settle: UInt64 = 120_000_000

    private weak var store: WorkspaceStore?

    private init(store: WorkspaceStore) {
        self.store = store
    }

    private static var models: [ObjectIdentifier: FindInFilesModel] = [:]

    /// The window's model, found by its workspace: the panel, the menu actions and the launch actions share it.
    static func of(_ store: WorkspaceStore) -> FindInFilesModel {
        if let model = models[ObjectIdentifier(store)] { return model }
        let model = FindInFilesModel(store: store)
        models[ObjectIdentifier(store)] = model
        return model
    }

    // MARK: The window

    private var controller: MainWindowController? { store.flatMap { MainWindowController.owning(workspace: $0) } }

    /// The working copy searched: the session's own worktree when it has one, else the repo, as Project shows.
    private func root() -> URL? { store?.activeWorkingCopy?.url }

    /// The folders the project tree skips, unless it shows them (View ▸ Show or Hide Skipped Folders).
    private func skipping() -> Set<String> {
        UserDefaults.standard.bool(forKey: "showIgnoredFiles") ? [] : SkippedFolders.names
    }

    /// The editor's buffers, by absolute path.
    private func buffers() -> [String: EditBuffer] { controller?.reader.buffers ?? [:] }

    /// Saves a buffer through the editor's own rules (`SaveCheck`); false when it did not write.
    private func save(_ buffer: EditBuffer, as action: LocalAction) -> Bool { controller?.reader.save(buffer, as: action) ?? false }

    /// How local history names this replace.
    private var replaceAction: LocalAction {
        LocalAction(kind: .replace, detail: LocalHistory.replaceDetail(find: query.text, with: replacement))
    }

    /// Asks before Replace All, as a sheet on the window.
    private func confirm(_ title: String, _ detail: String, done: @escaping (Bool) -> Void) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.addButton(withTitle: "Replace All")
        alert.addButton(withTitle: "Cancel")
        if let window = controller?.window, window.isVisible {
            alert.beginSheetModal(for: window) { done($0 == .alertFirstButtonReturn) }
        } else {
            done(alert.runModal() == .alertFirstButtonReturn)
        }
    }

    // MARK: Searching

    /// ⇧⌘F or ⇧⌘R: the field takes the keyboard, with the editor's selection as the text when there is one.
    func begin(with selection: String?, replacing: Bool) {
        if let selection, !selection.isEmpty, !selection.contains(where: \.isNewline) { query.text = selection }
        if replacing { self.replacing = true }
        focusPending = true
        focusRequest += 1
        if (results.isEmpty || searchedRoot != root()), !query.isEmpty { search() }
    }

    /// A focus request made before the panel was on screen, for it to take when it appears.
    var focusPending = false
    /// Where the results shown were found.
    private var searchedRoot: URL?

    /// The panel came back into view: results found in another working copy are searched again here.
    func appeared() {
        if !query.isEmpty, searchedRoot != root() { search() }
    }

    private func queryChanged() {
        dismissedLines = [:]
        dismissedFiles = []
        selection = nil
        search(after: Self.settle)
    }

    /// The working copy changed: the same query, searched there.
    func placeChanged() {
        results = FindResults()
        search()
    }

    /// Searches again now (the refresh button, after a replace) or once typing rests.
    func search(after delay: UInt64 = 0) {
        searchTask?.cancel()
        let query = self.query
        guard let root = root(), !query.isEmpty else {
            results = FindResults()
            matcher = nil
            searching = false
            problem = nil
            return
        }
        guard let matcher = try? FindMatcher(query) else {
            results = FindResults()
            self.matcher = nil
            searching = false
            problem = query.problem ?? "Not a valid regular expression"
            return
        }
        searching = true
        problem = nil
        searchedRoot = root
        searchTask = Task { [weak self] in
            if delay > 0 { try? await Task.sleep(nanoseconds: delay) }
            guard !Task.isCancelled else { return }
            await self?.run(query, matcher: matcher, in: root)
        }
    }

    private func run(_ query: FindQuery, matcher: FindMatcher, in root: URL) async {
        let rootPath = ReaderPaths.normal(root.path)
        let skipped = skipping()
        // Open files with unsaved edits: their own text, not what is on disk.
        var unsaved: [String: String] = [:]
        for (path, buffer) in buffers() where buffer.isDirty {
            guard let relative = ReaderPaths.relative(path, to: rootPath), query.maskAllows(relative),
                  !relative.split(separator: "/").contains(where: { skipped.contains(String($0)) }) else { continue }
            unsaved[relative] = buffer.storage.string
        }
        var fresh = FindResults()
        var failed = false
        let input = Unchecked((unsaved, matcher, Self.perFile))
        let local = await Task.detached(priority: .userInitiated) { () -> [FindHit] in
            let (unsaved, matcher, perFile) = input.value
            return unsaved.sorted { $0.key < $1.key }.flatMap { matcher.hits(in: $1, path: $0, limit: perFile) }
        }.value
        guard !Task.isCancelled else { return }
        fresh.add(local)
        for await event in GitGrep.stream(query.gitArguments(skipping: skipped, perFile: Self.perFile), in: root, limit: Self.limit) {
            guard !Task.isCancelled else { return }
            switch event {
            case .hits(let found):
                let hits = found.compactMap { hit -> FindHit? in
                    guard unsaved[hit.path] == nil else { return nil }
                    let ranges = matcher.ranges(in: hit.text)
                    return ranges.isEmpty ? nil : FindHit(path: hit.path, line: hit.line, text: hit.text, ranges: ranges)
                }
                fresh.add(hits)
                // The list keeps the last results until the first of the new ones are in, so it does not flash empty.
                publish(fresh, matcher: matcher)
            case .limitReached:
                fresh.limited = true
            case .failed:
                failed = true
            }
        }
        guard !Task.isCancelled else { return }
        publish(fresh, matcher: matcher)
        problem = failed && fresh.isEmpty ? "Git couldn't search for this" : nil
        searching = false
    }

    private func publish(_ fresh: FindResults, matcher: FindMatcher) {
        var shown = fresh
        for path in dismissedFiles { shown.remove(path: path) }
        for (path, lines) in dismissedLines { for line in lines { shown.remove(path: path, line: line) } }
        results = shown
        self.matcher = matcher
        if let selection, !shown.files.contains(where: { $0.hits.contains { $0.id == selection } }) { self.selection = nil }
    }

    // MARK: The list

    /// Every result line in the order shown (folded files' lines left out), for the arrow keys.
    var visibleHits: [FindHit] {
        results.files.flatMap { folded.contains($0.path) ? [] : $0.hits }
    }

    /// The arrow keys: the next or previous line, from the selection (or the first).
    func moveSelection(by step: Int) {
        let hits = visibleHits
        guard !hits.isEmpty else { return }
        let index = selection.flatMap { id in hits.firstIndex { $0.id == id } }
        let next = index.map { min(max($0 + step, 0), hits.count - 1) } ?? (step > 0 ? 0 : hits.count - 1)
        selection = hits[next].id
    }

    var selectedHit: FindHit? {
        guard let selection else { return nil }
        return results.files.lazy.flatMap(\.hits).first { $0.id == selection }
    }

    /// Return or a click: the file in the editor at that line.
    func open(_ hit: FindHit) {
        selection = hit.id
        guard let root = root() else { return }
        PaletteItems.open(root.appendingPathComponent(hit.path), line: hit.line)
    }

    /// Return in the query field: the selected line, or the first.
    func openSelected() {
        if let hit = selectedHit ?? visibleHits.first { open(hit) }
    }

    /// The ✕ on a line: out of the list, and out of Replace All.
    func dismiss(_ hit: FindHit) {
        dismissedLines[hit.path, default: []].insert(hit.line)
        results.remove(path: hit.path, line: hit.line)
    }

    /// The ✕ on a file.
    func dismiss(file path: String) {
        dismissedFiles.insert(path)
        results.remove(path: path)
    }

    func toggleFold(_ path: String) {
        if folded.contains(path) { folded.remove(path) } else { folded.insert(path) }
    }

    func foldAll() {
        folded = folded.count == results.files.count ? [] : Set(results.files.map(\.path))
    }

    /// What one result line becomes, for the preview: each match and its replacement.
    func preview(_ hit: FindHit) -> FindExcerpt {
        guard replacing, let matcher else { return FindExcerpt.make(hit.text, matches: hit.ranges) }
        let changes = matcher.preview(hit.text, replacement: replacement)
        return FindExcerpt.make(hit.text, matches: changes.map(\.range), replacements: changes.map(\.replacement))
    }

    // MARK: Replacing

    enum Scope: Equatable {
        case all
        case file(String)
        case line(String, Int)
    }

    /// One file's planned change (written by `MultiFileEdit`, which Rename shares).
    private typealias Planned = MultiFileEdit.Planned

    /// Replace in one file, one line, or everywhere (asked first, with the count).
    func replace(_ scope: Scope, confirmed: Bool = false) {
        guard !busy, let root = root(), let matcher, !query.isEmpty else { return }
        let template = replacement
        busy = true
        Task {
            let planned = await plan(scope, root: root, matcher: matcher, template: template)
            guard !planned.isEmpty else {
                note = "Nothing to replace"
                busy = false
                return
            }
            let matches = planned.reduce(0) { $0 + $1.edits.count }
            let files = planned.count
            if case .all = scope, !confirmed {
                let unsaved = planned.filter { if case .buffer(let buffer, _) = $0.source { buffer.isDirty } else { false } }.count
                var detail = "Undo is at the foot of Find in Files."
                if unsaved > 0 { detail = "Files with unsaved edits are changed in the editor and stay unsaved. " + detail }
                confirm("Replace \(FindResults.count(matches, "match", "matches")) in \(FindResults.count(files, "file", "files"))?", detail) { (go: Bool) in
                    guard go else {
                        self.busy = false
                        return
                    }
                    Task { await self.apply(planned, root: root, matches: matches) }
                }
            } else {
                await apply(planned, root: root, matches: matches)
            }
        }
    }

    /// The edits for each file in scope, from the text the editor or the disk has now. Disk files are read and
    /// matched off the main thread.
    private func plan(_ scope: Scope, root: URL, matcher: FindMatcher, template: String) async -> [Planned] {
        let rootPath = ReaderPaths.normal(root.path)
        let openBuffers = buffers()
        var paths: [String]
        var onlyLines: [String: Set<Int>] = [:]
        switch scope {
        case .all:
            let arguments = query.gitArguments(skipping: skipping(), filesOnly: true)
            paths = await Task.detached(priority: .userInitiated) { GitGrep.files(arguments, in: root) ?? [] }.value
            // Open files with unsaved edits may match where the disk does not.
            for (path, buffer) in openBuffers where buffer.isDirty {
                if let relative = ReaderPaths.relative(path, to: rootPath), query.maskAllows(relative), !paths.contains(relative) { paths.append(relative) }
            }
            paths.removeAll { dismissedFiles.contains($0) }
        case .file(let path):
            paths = [path]
        case .line(let path, let line):
            paths = [path]
            onlyLines[path] = [line]
        }
        var planned: [Planned] = []
        var onDisk: [String] = []
        for path in paths {
            let absolute = ReaderPaths.normal(root.appendingPathComponent(path).path)
            guard let buffer = openBuffers[absolute] else {
                onDisk.append(path)
                continue
            }
            let text = buffer.storage.string
            let edits = matcher.edits(in: text, replacement: template, lines: onlyLines[path], excluding: dismissedLines[path] ?? [])
            if !edits.isEmpty { planned.append(Planned(path: path, source: .buffer(buffer, text: text), edits: edits, newText: FindMatcher.apply(edits, to: text))) }
        }
        let input = Unchecked((onDisk, matcher, dismissedLines, onlyLines))
        let fromDisk = await Task.detached(priority: .userInitiated) { () -> Unchecked<[Planned]> in
            let (paths, matcher, dismissed, onlyLines) = input.value
            var planned: [Planned] = []
            for path in paths {
                guard let data = try? Data(contentsOf: root.appendingPathComponent(path)), let (text, format) = TextFileFormat.read(data) else { continue }
                let edits = matcher.edits(in: text, replacement: template, lines: onlyLines[path], excluding: dismissed[path] ?? [])
                if !edits.isEmpty { planned.append(Planned(path: path, source: .disk(data, format), edits: edits, newText: FindMatcher.apply(edits, to: text))) }
            }
            return Unchecked(planned)
        }.value.value
        return (planned + fromDisk).sorted { $0.path < $1.path }
    }

    /// Makes the planned changes. Buffers first, on the main thread; then the files on disk, off it.
    private func apply(_ planned: [Planned], root: URL, matches: Int) async {
        let outcome = await MultiFileEdit.apply(planned, root: root, action: replaceAction, actionName: "Replace in Files") { [weak self] buffer, action in
            self?.save(buffer, as: action) ?? false
        }
        lastReplace = outcome.record
        var words = "Replaced \(FindResults.count(outcome.edits, "match", "matches")) in \(FindResults.count(outcome.files, "file", "files"))"
        if outcome.leftUnsaved > 0 { words += "; \(FindResults.count(outcome.leftUnsaved, "file", "files")) left unsaved in the editor" }
        if outcome.skipped > 0 { words += "; \(FindResults.count(outcome.skipped, "file", "files")) changed meanwhile and left alone" }
        note = words
        search()
        busy = false
    }

    /// Undo for the last Replace: each file back as it was, unless it changed again since.
    func undoReplace() {
        guard !busy, let record = lastReplace else { return }
        lastReplace = nil
        busy = true
        Task {
            let (undone, kept) = await MultiFileEdit.undo(record, buffers: buffers(), actionName: "Undo Replace in Files", revertDetail: "Undid Replace in Files")
            note = "Undid the replace in \(FindResults.count(undone, "file", "files"))" + (kept > 0 ? "; \(FindResults.count(kept, "file", "files")) changed since and left as they are" : "")
            search()
            busy = false
        }
    }
}
