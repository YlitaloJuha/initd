import AppKit

/// View ▸ Git Blame in the editor: whether the gutter shows blame, and the blame of the file in front. Git is asked
/// off the main thread when a file shows, after it is saved, and a moment after typing stops; for a file with
/// unsaved edits git blames the editor's own text (`--contents -`), so the lines line up and the new ones say they
/// are not committed. Off by default, and on for this launch only once turned on.
@MainActor
final class ReaderBlame {
    private weak var reader: ReaderViewController?
    private(set) var isOn = false
    private var token = 0
    /// The tab whose blame the gutter shows.
    private var shownFor: String?
    private var editWork: DispatchWorkItem?
    private var observer: NSObjectProtocol?
    /// How long typing rests before git is asked again.
    private static let settle: TimeInterval = 0.6

    private static var all: [ObjectIdentifier: ReaderBlame] = [:]

    /// The reader's blame: its menu item, the gutter and the launch actions share it.
    static func of(_ reader: ReaderViewController) -> ReaderBlame {
        if let blame = all[ObjectIdentifier(reader)] { return blame }
        let blame = ReaderBlame(reader: reader)
        all[ObjectIdentifier(reader)] = blame
        return blame
    }

    private init(reader: ReaderViewController) {
        self.reader = reader
        // Any storage: the reader puts each edited file's own storage in the view; only the one shown counts.
        observer = NotificationCenter.default.addObserver(forName: NSTextStorage.didProcessEditingNotification, object: nil, queue: nil) { [weak self] note in
            guard let storage = note.object as? NSTextStorage, storage.editedMask.contains(.editedCharacters) else { return }
            MainActor.assumeIsolated { self?.edited(storage) }
        }
    }

    private var ruler: LineNumberRuler? { reader?.document.textView.enclosingScrollView?.verticalRulerView as? LineNumberRuler }

    func toggle() { set(!isOn) }

    func set(_ on: Bool) {
        isOn = on
        refresh()
    }

    private func edited(_ storage: NSTextStorage) {
        guard isOn, let reader, storage === reader.document.textView.textStorage else { return }
        editWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.refresh() }
        editWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.settle, execute: work)
    }

    /// The blame of the tab in front, or none: called when a file shows and after it is saved.
    func refresh() {
        token += 1
        guard let reader, let ruler else { return }
        wire(ruler)
        guard isOn, let tab = reader.active, tab.kind == .file, reader.document.isCode, let repo = reader.gitRepo,
              let root = reader.gitRootPath, let relative = ReaderPaths.relative(tab.path, to: root) else {
            ruler.blame = nil
            shownFor = nil
            return
        }
        if shownFor != tab.id { ruler.blame = nil }
        // Unsaved edits: git blames them as they would be saved (only when that is UTF-8 text git can read).
        let contents = reader.buffers[tab.path].flatMap { $0.isDirty ? String(data: $0.encoded(), encoding: .utf8) : nil }
        let token = self.token
        let place = repo.url
        Task { @MainActor in
            let result = await Shell.run("git", FileBlame.arguments(path: relative, contents: contents != nil), in: place, input: contents)
            let output = result.ok ? result.output : ""
            let blame = await Task.detached(priority: .userInitiated) { FileBlame(porcelain: output) }.value
            guard token == self.token, self.reader?.active?.id == tab.id else { return }
            self.shownFor = tab.id
            ruler.blame = blame
        }
    }

    private func wire(_ ruler: LineNumberRuler) {
        guard ruler.onToggleBlame == nil else { return }
        ruler.onToggleBlame = { [weak self] in self?.toggle() }
        ruler.blameIsOn = { [weak self] in self?.isOn ?? false }
        ruler.onBlameClick = { [weak self] block in self?.open(block) }
    }

    /// A block's commit and what it did to this file, in the editor (read-only); an uncommitted block, the file's
    /// changes since the last commit. The file's own tab is kept, so it is there to come back to.
    func open(_ block: FileBlame.Block) {
        guard let reader, let tab = reader.active, let repo = reader.gitRepo, let root = reader.gitRootPath,
              let relative = ReaderPaths.relative(tab.path, to: root) else { return }
        if reader.activeIsPreview { reader.keepActive() }
        guard let commit = block.commit else {
            NotificationCenter.default.post(name: .openDiff, object: relative)
            return
        }
        let controller = reader.view.window?.windowController as? MainWindowController
        controller?.openRevisionDiff(DiffSubject(.commit(hash: commit.hash, subject: commit.summary), file: commit.filename.isEmpty ? relative : commit.filename), in: repo)
    }

    // MARK: Launch actions

    /// The gutter's blame as text: each block's lines, date, author and summary.
    var report: String {
        guard let blame = ruler?.blame, let ruler, let scroll = ruler.scrollView else { return isOn ? "loading\n" : "off\n" }
        let frames = "ruler \(NSStringFromRect(ruler.frame)) thickness \(ruler.ruleThickness) clip \(NSStringFromRect(scroll.contentView.frame)) bounds \(NSStringFromRect(scroll.contentView.bounds)) text \(NSStringFromRect(reader?.document.textView.frame ?? .zero))\n"
        return frames + blame.blocks.map { block in
            let label = FileBlame.label(block.commit)
            return "\(block.lines.lowerBound)-\(block.lines.upperBound) \(label.date) \(label.author) \(block.commit?.shortHash ?? "") \(block.commit?.summary ?? "")"
        }.joined(separator: "\n") + "\n"
    }

    /// Once the gutter has blame, runs `action` with the ruler (launch actions come before git answers).
    func whenShown(tries: Int = 40, _ action: @escaping (LineNumberRuler, FileBlame) -> Void) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
            guard let self else { return }
            if let ruler = self.ruler, let blame = ruler.blame {
                action(ruler, blame)
            } else if tries > 0 {
                self.whenShown(tries: tries - 1, action)
            }
        }
    }
}
