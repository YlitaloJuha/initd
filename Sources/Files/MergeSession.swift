import AppKit

extension Settings {
    /// `-mergeClaudeFixture <file.json>`: a recorded answer (`{"resolutions": [...]}`) for Ask Claude to resolve, in
    /// place of the model, for screenshots. `-mergeClaudeFixtureDelay <seconds>` holds the asking state that long.
    static let mergeClaudeFixture = "mergeClaudeFixture"
}

/// One conflicted file in the merge view: the three versions from git's index (`:1:` base, `:2:` yours, `:3:`
/// theirs), the result being made in the middle column, and what was decided for each chunk. The result is an
/// `EditBuffer` of its own (colours, undo, the file's format), not the editor's buffer of the file, so nothing
/// reaches the file until Mark resolved writes it through the save rules.
///
/// A chunk's status is never stored: it is read from its lines in the result each time (`MergeChunk.status`), so
/// typing and undo always leave it right. Only what lines cannot say is kept: Claude's answers and which chunks the
/// user decided on purpose.
@MainActor
final class MergeSession {
    let repo: URL
    /// Relative to the repo.
    let path: String
    let merge: ThreeWayMerge
    let buffer: EditBuffer
    let operation: MergeOperation?
    let yoursName: String?
    let theirsName: String?
    /// Where each line starts in yours and theirs (UTF-16), for their bands.
    let oursStarts: [Int]
    let theirsStarts: [Int]
    /// The result's lines, kept in step with the buffer's text, and where each chunk sits in them.
    private(set) var lines: [String]
    private(set) var ranges: [Range<Int>]
    private(set) var starts: [Int]
    /// Claude's answers by chunk, as shown in the result until the user accepts or changes them.
    private(set) var proposals: [Int: MergeResolve.Resolution] = [:]
    /// Chunks the user decided on purpose: a change left out, or Claude's answer accepted.
    private(set) var reviewed: Set<Int> = []
    /// The file as it was when the merge view read it: Mark resolved writes only while it still is (`SaveCheck`).
    private(set) var opened: Data
    /// Anything changed: the view draws again (once per run of the main loop).
    var onChange: (() -> Void)?
    /// True while an accept edits the result itself, so the edit is not tracked a second time.
    private var applying = false
    private var changeQueued = false
    private var observer: NSObjectProtocol?

    var url: URL { repo.appendingPathComponent(path) }
    var fileName: String { (path as NSString).lastPathComponent }

    private init(repo: URL, path: String, merge: ThreeWayMerge, buffer: EditBuffer, opened: Data, operation: MergeOperation?,
                 yoursName: String?, theirsName: String?) {
        self.repo = repo
        self.path = path
        self.merge = merge
        self.buffer = buffer
        self.opened = opened
        self.operation = operation
        self.yoursName = yoursName
        self.theirsName = theirsName
        oursStarts = VersionLines.starts(merge.ours)
        theirsStarts = VersionLines.starts(merge.theirs)
        let start = merge.start
        lines = start.lines
        ranges = start.ranges
        starts = VersionLines.starts(start.lines)
        // The result starts as the base, as JetBrains' merge does; set before anything watches, so it is no edit.
        buffer.storage.replaceCharacters(in: NSRange(location: 0, length: buffer.storage.length),
                                         with: NSAttributedString(string: VersionLines.join(start.lines), attributes: ReaderDocument.codeAttributes))
        observer = NotificationCenter.default.addObserver(forName: NSTextStorage.didProcessEditingNotification, object: buffer.storage, queue: nil) { [weak self] _ in
            MainActor.assumeIsolated { self?.storageEdited() }
        }
    }

    deinit {
        if let observer { NotificationCenter.default.removeObserver(observer) }
    }

    // MARK: Loading

    /// Reads the three versions and the file as it is now. A failure is a sentence for the view.
    static func load(repo: URL, path: String, operation: MergeOperation?, yoursName: String?, theirsName: String?) async -> Result<MergeSession, LoadFailure> {
        async let base = Shell.run("git", ["show", ":1:" + path], in: repo)
        async let ours = Shell.run("git", ["show", ":2:" + path], in: repo)
        async let theirs = Shell.run("git", ["show", ":3:" + path], in: repo)
        let (b, o, t) = await (base, ours, theirs)
        guard o.ok, t.ok else { return .failure(LoadFailure("No conflicts left in this file", "Git has no conflicting versions of it: it was resolved, or the merge was finished or stopped.")) }
        let url = repo.appendingPathComponent(path)
        guard let data = try? Data(contentsOf: url), TextFileFormat.read(data) != nil,
              let buffer = EditBuffer(path: ReaderPaths.normal(url.path), data: data, shown: nil, attributes: ReaderDocument.codeAttributes)
        else { return .failure(LoadFailure("This file can't be merged here", "It is not UTF-8 text. Accept yours or theirs for the whole file from the Commit tool window.")) }
        // A byte order mark belongs to the file's format, which the buffer keeps; the versions' text starts after it.
        func text(_ result: Shell.Result) -> String { result.output.hasPrefix("\u{FEFF}") ? String(result.output.dropFirst()) : result.output }
        let merge = ThreeWayMerge(base: b.ok ? text(b) : "", ours: text(o), theirs: text(t))
        return .success(MergeSession(repo: repo, path: path, merge: merge, buffer: buffer, opened: data, operation: operation,
                                     yoursName: yoursName, theirsName: theirsName))
    }

    struct LoadFailure: Error {
        let title: String
        let detail: String
        init(_ title: String, _ detail: String) {
            self.title = title
            self.detail = detail
        }
    }

    // MARK: Where things stand

    func content(_ index: Int) -> [String] {
        guard ranges.indices.contains(index) else { return [] }
        let range = ranges[index]
        return Array(lines[min(range.lowerBound, lines.count)..<min(range.upperBound, lines.count)])
    }

    func status(_ index: Int) -> MergeChunkStatus {
        merge.chunks[index].status(of: content(index), proposal: proposals[index]?.lines, reviewed: reviewed.contains(index))
    }

    var statuses: [MergeChunkStatus] { merge.chunks.indices.map(status) }

    /// Conflicts still showing the base, undecided.
    var conflictsLeft: Int { merge.conflicts.filter { status($0) == .pending }.count }
    /// Changes from one side (or both alike) not taken or left out yet.
    var changesLeft: Int { merge.chunks.indices.filter { !merge.chunks[$0].isConflict && status($0) == .pending }.count }
    /// Claude's answers the user has not accepted or changed.
    var proposedCount: Int { merge.chunks.indices.filter { status($0) == .proposed }.count }
    /// Every conflict decided and every answer of Claude's reviewed.
    var canMarkResolved: Bool { conflictsLeft == 0 && proposedCount == 0 }

    /// The chunk whose lines hold `line` of the result (0-based); a chunk with no lines holds the line after it.
    func chunk(atLine line: Int) -> Int? {
        ranges.firstIndex { $0.contains(line) || ($0.isEmpty && $0.lowerBound == line) }
    }

    /// The line of the result a UTF-16 offset is on.
    func line(atOffset offset: Int) -> Int {
        var low = 0, high = lines.count - 1
        while low < high {
            let middle = (low + high + 1) / 2
            if starts[middle] <= offset { low = middle } else { high = middle - 1 }
        }
        return low
    }

    /// The characters of lines `range` in a text with these line starts, line breaks included.
    static func characters(_ range: Range<Int>, starts: [Int], length: Int) -> NSRange {
        let from = min(starts[min(range.lowerBound, starts.count - 1)], length)
        let to = min(starts[min(range.upperBound, starts.count - 1)], length)
        return NSRange(location: from, length: max(0, to - from))
    }

    // MARK: Edits

    /// Puts `new` in place of chunk `index`'s lines in the result: one edit of the text view, so it is undone like
    /// typing. Never writes the file.
    func replace(_ index: Int, with new: [String], in textView: NSTextView) {
        guard let storage = textView.textStorage, storage === buffer.storage, ranges.indices.contains(index) else { return }
        let range = ranges[index]
        let edit = TextEdit.replacing(lines: range, of: lines, with: new)
        guard textView.shouldChangeText(in: edit.range, replacementString: edit.replacement) else { return }
        applying = true
        storage.replaceCharacters(in: edit.range, with: edit.replacement)
        applying = false
        lines.replaceSubrange(range, with: new)
        ranges = MergeTracking.replaced(index, count: new.count, in: ranges)
        starts = VersionLines.starts(lines)
        textView.didChangeText()
        queueChange()
    }

    /// Several edits as one undo step, named for the Edit menu.
    func group(_ name: String, in textView: NSTextView, _ body: () -> Void) {
        textView.breakUndoCoalescing()
        buffer.undo.beginUndoGrouping()
        body()
        buffer.undo.endUndoGrouping()
        buffer.undo.setActionName(name)
    }

    /// Takes a side (or both) into chunk `index`.
    func accept(_ choice: MergeChoice, at index: Int, in textView: NSTextView) {
        guard merge.chunks.indices.contains(index) else { return }
        reviewed.remove(index)
        replace(index, with: merge.chunks[index].lines(choice), in: textView)
        buffer.undo.setActionName(Self.actionName(choice))
    }

    /// Theirs after yours, or yours after theirs: the other side's arrow once one side is in.
    func append(_ side: MergeChoice, at index: Int, in textView: NSTextView) {
        guard merge.chunks.indices.contains(index) else { return }
        let chunk = merge.chunks[index]
        reviewed.remove(index)
        replace(index, with: side == .theirs ? chunk.oursLines + chunk.theirsLines : chunk.theirsLines + chunk.oursLines, in: textView)
        buffer.undo.setActionName("Accept Both")
    }

    /// Leaves a change out (or keeps a conflict's base on purpose): the base's lines, decided.
    func leaveOut(_ index: Int, in textView: NSTextView) {
        guard merge.chunks.indices.contains(index) else { return }
        if content(index) != merge.chunks[index].baseLines { replace(index, with: merge.chunks[index].baseLines, in: textView) }
        reviewed.insert(index)
        queueChange()
    }

    /// JetBrains' Apply All Non-Conflicting Changes: every change only one side made (or both alike) not yet decided.
    func applyNonConflicting(in textView: NSTextView) {
        let waiting = merge.chunks.indices.filter { !merge.chunks[$0].isConflict && status($0) == .pending }
        guard !waiting.isEmpty else { return }
        group("Apply Non-Conflicting Changes", in: textView) {
            for index in waiting { replace(index, with: merge.chunks[index].lines(.both), in: textView) }
        }
    }

    /// Claude's answers into the result, as Claude's: shown, not accepted.
    func show(_ answers: [Int: MergeResolve.Resolution], in textView: NSTextView) {
        guard !answers.isEmpty else { return }
        group("Claude's Answers", in: textView) {
            for (index, answer) in answers.sorted(by: { $0.key < $1.key }) {
                proposals[index] = answer
                reviewed.remove(index)
                replace(index, with: answer.lines, in: textView)
            }
        }
    }

    /// Accepts Claude's answer for one chunk, or for all of them.
    func acceptProposal(_ index: Int?) {
        let indexes = index.map { [$0] } ?? Array(proposals.keys)
        for index in indexes where status(index) == .proposed { reviewed.insert(index) }
        queueChange()
    }

    /// Takes Claude's answers that were not accepted back out: their conflicts show the base again.
    func discardProposals(in textView: NSTextView) {
        let waiting = proposals.keys.filter { status($0) == .proposed }.sorted()
        group("Discard Claude's Answers", in: textView) {
            for index in waiting { replace(index, with: merge.chunks[index].baseLines, in: textView) }
        }
        for index in waiting { proposals[index] = nil }
        queueChange()
    }

    private static func actionName(_ choice: MergeChoice) -> String {
        switch choice {
        case .yours: return "Accept Yours"
        case .theirs: return "Accept Theirs"
        case .both: return "Accept Both"
        case .base: return "Keep the Base"
        }
    }

    // MARK: Typing in the result

    /// An edit of the result that did not come from an accept (typing, paste, undo): each chunk keeps its place.
    private func storageEdited() {
        let storage = buffer.storage
        guard storage.editedMask.contains(.editedCharacters), !applying else { return }
        let edited = storage.editedRange
        let replacement = (storage.string as NSString).substring(with: edited)
        let (hunk, after) = MergeTracking.lineEdit(lines: lines, location: edited.location, length: edited.length - storage.changeInLength, replacement: replacement)
        lines = after
        if let trimmed = MergeTracking.trimmed(hunk) {
            ranges = ranges.map { MergeTracking.map($0, through: trimmed, editStart: hunk.old.lowerBound) }
        }
        starts = VersionLines.starts(lines)
        queueChange()
    }

    private func queueChange() {
        guard !changeQueued else { return }
        changeQueued = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.changeQueued = false
            self.onChange?()
        }
    }

    // MARK: Ask Claude

    /// The conflicts Claude is asked about: those still undecided, and Claude's own answers not yet accepted.
    var openForClaude: [Int] { merge.conflicts.filter { [.pending, .proposed].contains(status($0)) } }

    /// Asks Claude (or the recorded answer) for the open conflicts. The answers' count, or a sentence on why none.
    func askClaude(language: String?) async -> Result<[Int: MergeResolve.Resolution], AskFailure> {
        let open = openForClaude
        let waiting = merge.chunks.indices.filter { !merge.chunks[$0].isConflict && status($0) == .pending }
        let shown = MergeResolve.context(merge, result: lines, ranges: ranges, waiting: waiting)
        guard let request = MergeResolve.request(path: path, language: language, merge: merge, result: shown.lines, ranges: shown.ranges, open: open,
                                                 names: (yoursName, theirsName)) else {
            return .failure(AskFailure(open.isEmpty ? "No conflicts left to ask about." : "This file is too long to send."))
        }
        let object: [String: Any]
        switch await Self.answer(request) {
        case .success(let answer): object = answer
        case .failure(let failure): return .failure(AskFailure(Self.words(failure)))
        }
        let found = MergeResolve.resolutions(object, open: open, merge: merge, ranges: shown.ranges, resultCount: shown.lines.count)
        return found.isEmpty ? .failure(AskFailure("Claude's answer had no lines in it. Ask again?")) : .success(found)
    }

    struct AskFailure: Error {
        let text: String
        init(_ text: String) { self.text = text }
    }

    /// The model's answer, or the recorded one when `-mergeClaudeFixture` names a file.
    private static func answer(_ request: OneShotRequest) async -> Result<[String: Any], OneShot.Failure> {
        if let fixture = UserDefaults.standard.string(forKey: Settings.mergeClaudeFixture) {
            let wait = UserDefaults.standard.object(forKey: "mergeClaudeFixtureDelay") == nil ? 1.2 : UserDefaults.standard.double(forKey: "mergeClaudeFixtureDelay")
            try? await Task.sleep(nanoseconds: UInt64(max(0, wait) * 1_000_000_000))
            guard let data = FileManager.default.contents(atPath: fixture),
                  let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return .failure(.unreadable) }
            return .success(object)
        }
        return await OneShotRunner.runNow(request).map(\.object)
    }

    private static func words(_ failure: OneShot.Failure) -> String {
        switch failure {
        case .timedOut: return "Claude took too long. Ask again?"
        case .couldNotRun: return "Couldn't start Claude Code."
        case .cancelled: return "Stopped."
        case .failed, .unreadable, .noStructuredOutput: return "Couldn't get answers back. Ask again?"
        }
    }

    // MARK: Writing

    enum WriteOutcome: Equatable {
        case written
        /// The file changed on disk since the merge view read it: the user chooses.
        case changedOnDisk
        case failed(String)
    }

    /// Writes the result to the file in its own format (`TextFileFormat`, through `FileSave`), only while the file is
    /// what the merge view read, unless `anyway`.
    func write(anyway: Bool = false) -> WriteOutcome {
        let disk = try? Data(contentsOf: url)
        if !anyway, SaveCheck.decide(base: opened, disk: disk) == .conflict { return .changedOnDisk }
        let data = buffer.encoded()
        do {
            try FileSave.write(data, to: url)
        } catch {
            return .failed(error.localizedDescription)
        }
        opened = data
        buffer.markSaved(data)
        return .written
    }
}
