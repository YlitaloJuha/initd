import AppKit
import SwiftUI

extension Settings {
    /// `-renameFixture <file.json>`: a recorded answer (`{"summary": "…", "exceptions": […]}`) for Rename's check, in
    /// place of the model, for screenshots. `-renameFixtureDelay <seconds>` holds the checking state that long.
    static let renameFixture = "renameFixture"
}

/// One rename (⇧F6) from the name at the caret to the change written: the places found across the repo (while the
/// field takes the new name), Claude's judgement of which are the symbol, the user's ticks, and the rename written
/// through the editor (`MultiFileEdit`, as Replace in Files writes) with an Undo. The rules are `Core/Rename.swift`;
/// the field is `RenameField`; the preview shows in the Usages tool window (`RenamePanel`), as JetBrains shows a
/// refactoring's preview in its Find window.
@MainActor
final class RenameModel: ObservableObject {
    enum Stage: Equatable {
        case idle
        /// The field is up; the places are found meanwhile.
        case naming
        /// Every place as a change, to tick or untick, then Rename.
        case preview
        case applying
        /// Written: what changed, with Undo.
        case done
    }

    /// Where Claude's check stands.
    enum Check: Equatable {
        /// The places are still being found.
        case waiting
        /// The places settle it: why Claude is not asked.
        case settled(String)
        case checking
        /// Claude's sentence on what the symbol is.
        case answered(String)
        case failed(String)
        /// Not checked: stopped, or nothing to ask.
        case unchecked(String)
    }

    @Published private(set) var stage: Stage = .idle
    @Published private(set) var name = ""
    @Published private(set) var newName = ""
    @Published private(set) var survey: RenameSurvey?
    @Published private(set) var check: Check = .waiting
    /// The places to rename, by id.
    @Published private(set) var ticked: Set<String> = []
    /// Claude's exceptions, by place id.
    @Published private(set) var verdicts: [String: RenameJudge.Verdict] = [:]
    /// Files among those changed that already use the new name.
    @Published private(set) var clashes: [String] = []
    @Published var folded: Set<String> = []
    /// The place last opened from the list.
    @Published private(set) var picked: String?
    /// What the rename (or its undo) did.
    @Published private(set) var note: String?
    @Published private(set) var record: MultiFileEdit.Record?
    @Published private(set) var undoing = false

    /// The bottom tool window the preview took the place of (nil: that side was hidden), put back when the rename
    /// ends; `tookBottom` is false when Usages was showing already.
    var bottomBefore: ToolWindow?
    var tookBottom = false

    /// The editor's buffers by absolute path, and its save; set by the window.
    var buffers: () -> [String: EditBuffer] = { [:] }
    var save: (EditBuffer, LocalAction) -> Bool = { _, _ in false }
    /// Opens a place in the editor with the name selected.
    var openPlace: ((RenamePlace, String) -> Void)?
    /// The rename ended (Cancel, Close, Escape in the field): the window puts back what the preview took the place of.
    var onClose: (() -> Void)?
    /// Files were written (absolute paths): the symbol index reads them again.
    var onWritten: (([String]) -> Void)?

    private(set) var language: CodeLanguage?
    private var root: URL?
    /// Places whose tick the user set: Claude's answer leaves them as they are.
    private var touched: Set<String> = []
    private var findTask: Task<Void, Never>?
    private var checkTask: Task<Void, Never>?
    /// Bumped by each rename, so an answer for an earlier one is dropped.
    private var generation = 0

    var showsPreview: Bool { stage == .preview || stage == .applying || stage == .done }
    var finding: Bool { stage != .idle && survey == nil }
    /// Something is under way: the search, Claude's check, the writing or its undo.
    var working: Bool { finding || check == .checking || stage == .applying || undoing }
    var files: [RenameFile] { survey?.files ?? [] }
    var placeCount: Int { survey?.count ?? 0 }
    var tickedCount: Int { ticked.count }
    /// Places Claude was not shown: there were too many for one call.
    var unjudged: Int { if case .answered = check { survey?.judge?.left ?? 0 } else { 0 } }

    var canRename: Bool {
        guard stage == .preview, check != .checking, let survey, !survey.failed, !survey.truncated else { return false }
        return !ticked.isEmpty
    }

    // MARK: Starting

    /// ⇧F6 on `name`: the places are searched for at once, while the field takes the new name. `open` holds the
    /// editor's open files by path inside the repo; `picked` is where the caret's name is.
    func begin(name: String, root: URL, skipping: Set<String>, open: [String: String], picked: (path: String, line: Int, column: Int)) {
        close(quietly: true)
        generation += 1
        let generation = generation
        self.name = name
        self.root = root
        language = CodeLanguage.of(fileName: picked.path)
        stage = .naming
        findTask = Task { [weak self] in
            let survey = await Task.detached(priority: .userInitiated) {
                RenameSearch.run(name, in: root, skipping: skipping, open: open, picked: picked)
            }.value
            guard let self, self.generation == generation, self.stage != .idle else { return }
            self.survey = survey
            self.ticked = Set(survey.places.map(\.id))
            if self.stage == .preview { self.review() }
        }
    }

    /// Why `text` will not do as the new name; nil when it will.
    func problem(_ text: String) -> String? { RenameName.problem(text, old: name, language: language) }

    /// Return in the field: the preview opens (Claude's check starts once the places are in).
    @discardableResult
    func submit(_ text: String) -> Bool {
        guard stage == .naming, problem(text) == nil else { return false }
        newName = text
        stage = .preview
        if survey != nil { review() }
        return true
    }

    private func review() {
        guard let survey else { return }
        lookForClashes()
        if survey.failed || survey.truncated || survey.places.isEmpty {
            check = .unchecked("")
        } else if let reason = survey.settled {
            check = .settled(reason)
        } else if survey.judge != nil {
            askClaude()
        } else {
            check = .unchecked("Not checked by Claude.")
        }
    }

    private func lookForClashes() {
        guard let survey, let root else { return }
        let paths = survey.files.map(\.path), newName = newName, generation = generation
        let open = openTexts()
        Task { [weak self] in
            let found = await Task.detached(priority: .utility) { RenameSearch.clashes(newName, in: root, paths: paths, open: open) }.value
            guard let self, self.generation == generation else { return }
            self.clashes = found
        }
    }

    /// The open files' text by path inside the repo.
    private func openTexts() -> [String: String] {
        guard let root else { return [:] }
        let rootPath = ReaderPaths.normal(root.path)
        var texts: [String: String] = [:]
        for (path, buffer) in buffers() {
            if let relative = ReaderPaths.relative(path, to: rootPath) { texts[relative] = buffer.storage.string }
        }
        return texts
    }

    // MARK: Claude's check

    /// Asks Claude which places are the symbol (or asks again). Places the user ticked or unticked keep their tick.
    func askClaude() {
        guard stage == .preview, let survey, let judge = survey.judge, let picked = survey.picked else { return }
        checkTask?.cancel()
        check = .checking
        let generation = generation
        checkTask = Task { [weak self] in
            let answer = await Self.answer(judge.request)
            guard !Task.isCancelled, let self, self.generation == generation, self.stage == .preview else { return }
            switch answer {
            case .success(let object):
                let judgement = RenameJudge.judgement(object, prepared: judge, picked: picked)
                self.verdicts = judgement.verdicts
                for place in survey.places where !self.touched.contains(place.id) {
                    if judgement.verdicts[place.id] != nil { self.ticked.remove(place.id) } else { self.ticked.insert(place.id) }
                }
                self.check = .answered(judgement.summary.isEmpty ? "Claude checked every place." : judgement.summary)
            case .failure(let failure):
                self.check = .failed(Self.words(failure))
            }
        }
    }

    /// Stops the check: the places stay as found, for the user to decide.
    func stopCheck() {
        guard check == .checking else { return }
        checkTask?.cancel()
        checkTask = nil
        check = .unchecked("Stopped: not checked by Claude.")
    }

    /// The recorded answer, a cached one, or the model's. A real answer is cached by everything that decides it.
    private static func answer(_ request: OneShotRequest) async -> Result<[String: Any], OneShot.Failure> {
        if let fixture = UserDefaults.standard.string(forKey: Settings.renameFixture) {
            let delay = UserDefaults.standard.object(forKey: "renameFixtureDelay") == nil ? 1.2 : UserDefaults.standard.double(forKey: "renameFixtureDelay")
            try? await Task.sleep(nanoseconds: UInt64(max(0, delay) * 1_000_000_000))
            guard let data = FileManager.default.contents(atPath: fixture),
                  let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return .failure(.unreadable) }
            return .success(object)
        }
        let key = request.key
        if let cached = OneShotCache.shared.value(for: key), let object = try? JSONSerialization.jsonObject(with: Data(cached.utf8)) as? [String: Any] {
            return .success(object)
        }
        let result = await OneShotRunner.runNow(request)
        if case .success(let reply) = result, let data = try? JSONSerialization.data(withJSONObject: reply.object, options: [.sortedKeys]) {
            OneShotCache.shared.set(String(decoding: data, as: UTF8.self), for: key, job: request.job, model: reply.model, costUSD: reply.costUSD)
        }
        return result.map(\.object)
    }

    private static func words(_ failure: OneShot.Failure) -> String {
        switch failure {
        case .timedOut: return "Claude took too long to check."
        case .couldNotRun: return "Couldn't start Claude Code to check."
        case .cancelled: return "Stopped: not checked by Claude."
        case .failed, .unreadable, .noStructuredOutput: return "Couldn't get Claude's check back."
        }
    }

    // MARK: Ticks

    func toggle(_ place: RenamePlace) {
        guard stage == .preview else { return }
        touched.insert(place.id)
        if ticked.contains(place.id) { ticked.remove(place.id) } else { ticked.insert(place.id) }
    }

    /// A file's box: unticks every place when all are ticked, ticks them all otherwise.
    func toggle(file: RenameFile) {
        guard stage == .preview else { return }
        let ids = file.places.map(\.id)
        touched.formUnion(ids)
        if tick(of: file) == .all { ticked.subtract(ids) } else { ticked.formUnion(ids) }
    }

    func tick(of file: RenameFile) -> CommitPlan.Tick {
        let count = file.places.filter { ticked.contains($0.id) }.count
        return count == 0 ? .none : count == file.places.count ? .all : .some
    }

    func toggleFold(_ path: String) {
        if folded.contains(path) { folded.remove(path) } else { folded.insert(path) }
    }

    func open(_ place: RenamePlace) {
        picked = place.id
        openPlace?(place, name)
    }

    /// The n-th place in the list's order (from 1), for launch actions.
    func place(_ number: Int) -> RenamePlace? {
        let places = files.flatMap(\.places)
        return places.indices.contains(number - 1) ? places[number - 1] : nil
    }

    // MARK: Renaming

    /// Rename: the ticked places, each file from its text as it is now. A file whose text moved on since the places
    /// were found is left alone, and said so.
    func apply() {
        guard canRename, let survey, let root else { return }
        stage = .applying
        let name = name, newName = newName, ticked = ticked
        Task {
            let (planned, moved) = await plan(survey, root: root, ticked: ticked, name: name, newName: newName)
            let action = LocalAction(kind: .rename, detail: LocalHistory.replaceDetail(find: name, with: newName))
            let outcome = await MultiFileEdit.apply(planned, root: root, action: action, actionName: "Rename") { [weak self] buffer, action in
                self?.save(buffer, action) ?? false
            }
            record = outcome.record
            var words = outcome.edits == 0 ? "Nothing was renamed"
                : "Renamed \(name) to \(newName) in \(RenamePlaces.count(outcome.edits)) in \(FindResults.count(outcome.files, "file", "files"))"
            if outcome.leftUnsaved > 0 { words += "; \(FindResults.count(outcome.leftUnsaved, "file", "files")) left unsaved in the editor" }
            let leftAlone = outcome.skipped + moved
            if leftAlone > 0 { words += "; \(FindResults.count(leftAlone, "file", "files")) changed meanwhile and left alone" }
            note = words
            stage = .done
            onWritten?(planned.map { ReaderPaths.normal(root.appendingPathComponent($0.path).path) })
        }
    }

    /// The edits for each file with ticked places: open files from their buffer, the rest read off the main thread.
    private func plan(_ survey: RenameSurvey, root: URL, ticked: Set<String>, name: String, newName: String) async -> ([MultiFileEdit.Planned], Int) {
        let open = buffers()
        var planned: [MultiFileEdit.Planned] = []
        var onDisk: [(path: String, places: [RenamePlace])] = []
        var moved = 0
        for file in survey.files {
            let chosen = file.places.filter { ticked.contains($0.id) }
            guard !chosen.isEmpty else { continue }
            guard let buffer = open[ReaderPaths.normal(root.appendingPathComponent(file.path).path)] else {
                onDisk.append((file.path, chosen))
                continue
            }
            let text = buffer.storage.string
            guard let edits = RenamePlaces.edits(chosen, name: name, newName: newName, in: text) else {
                moved += 1
                continue
            }
            planned.append(MultiFileEdit.Planned(path: file.path, source: .buffer(buffer, text: text), edits: edits, newText: FindMatcher.apply(edits, to: text)))
        }
        let work = onDisk
        let fromDisk = await Task.detached(priority: .userInitiated) { () -> Unchecked<([MultiFileEdit.Planned], Int)> in
            var planned: [MultiFileEdit.Planned] = []
            var moved = 0
            for (path, places) in work {
                guard let data = try? Data(contentsOf: root.appendingPathComponent(path)), let (text, format) = TextFileFormat.read(data),
                      let edits = RenamePlaces.edits(places, name: name, newName: newName, in: text) else {
                    moved += 1
                    continue
                }
                planned.append(MultiFileEdit.Planned(path: path, source: .disk(data, format), edits: edits, newText: FindMatcher.apply(edits, to: text)))
            }
            return Unchecked((planned, moved))
        }.value.value
        return (planned + fromDisk.0, moved + fromDisk.1)
    }

    /// Undo: every file back as it was before the rename, unless it changed again since.
    func undo() {
        guard stage == .done, let record, !undoing else { return }
        self.record = nil
        undoing = true
        let name = name
        Task {
            let (undone, kept) = await MultiFileEdit.undo(record, buffers: buffers(), actionName: "Undo Rename", revertDetail: "Undid the rename of \(name)")
            undoing = false
            note = "Undid the rename in \(FindResults.count(undone, "file", "files"))"
                + (kept > 0 ? "; \(FindResults.count(kept, "file", "files")) changed since and left as they are" : "")
            onWritten?(record.changes.map { change in
                switch change {
                case .file(let path, _, _), .buffer(let path, _, _): return path
                }
            })
        }
    }

    /// Cancel, Close or Escape: the rename ends; nothing is written that was not already.
    func close() { close(quietly: false) }

    private func close(quietly: Bool) {
        let wasIdle = stage == .idle
        findTask?.cancel()
        checkTask?.cancel()
        generation += 1
        stage = .idle
        survey = nil
        check = .waiting
        ticked = []
        verdicts = [:]
        clashes = []
        folded = []
        picked = nil
        note = nil
        record = nil
        newName = ""
        touched = []
        if !quietly, !wasIdle { onClose?() }
    }

    // MARK: Reports

    /// The preview as text, for launch actions: each place ticked [x] or not [ ], its change as [-old-]{+new+}.
    func reportText() -> String {
        var lines = ["rename \(name) → \(newName.isEmpty ? "?" : newName): \(stage)"]
        lines.append("check: \(check)")
        if let survey {
            lines.append("places: \(tickedCount) of \(survey.count) ticked in \(survey.files.count) files" + (survey.truncated ? " (too many)" : "")
                         + (survey.unreadable.isEmpty ? "" : "; unreadable: \(survey.unreadable.joined(separator: ", "))"))
            if let judge = survey.judge {
                lines.append("claude is shown \(judge.items.count) items, \(judge.left) places left out")
                for item in judge.items.prefix(60) {
                    lines.append("  item \(item.number): \(item.places[0].id)" + (item.places.count > 1 ? " and \(item.places.count - 1) alike" : ""))
                }
            }
            for file in survey.files {
                lines.append(file.path + " (\(tick(of: file)))")
                for place in file.places {
                    let box = ticked.contains(place.id) ? "[x]" : "[ ]"
                    let excerpt = RenamePanel.excerpt(place, name: name, newName: newName, renamed: ticked.contains(place.id) && !newName.isEmpty)
                    let marked = excerpt.segments.map { segment -> String in
                        switch segment.kind {
                        case .plain: return segment.text
                        case .match: return "[" + segment.text + "]"
                        case .removed: return "[-" + segment.text + "-]"
                        case .inserted: return "{+" + segment.text + "+}"
                        }
                    }.joined()
                    var line = "  \(box) \(place.line):\(place.column + 1) \(marked)"
                    if place.isDeclaration { line += "  (declaration)" }
                    if let verdict = verdicts[place.id] { line += "  — \(verdict.kind.rawValue): \(verdict.reason)" }
                    lines.append(line)
                }
            }
        } else if stage != .idle {
            lines.append("finding places…")
        }
        if !clashes.isEmpty { lines.append("clashes: " + clashes.joined(separator: ", ")) }
        if let note { lines.append("note: " + note + (record != nil ? " (undo)" : "")) }
        return lines.joined(separator: "\n") + "\n"
    }
}
