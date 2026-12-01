import AppKit

/// One file open for editing: its own text storage and undo history, so a tab keeps its edits and its undo while
/// another tab is in front. The reader puts a buffer's storage into the document view while its tab shows.
///
/// `base` (the bytes last read or written) is what "unsaved" and "changed on disk" are measured against; the rules
/// are `DiskChange` and `SaveCheck`, the format `TextFileFormat`. Colours keep up with typing in two steps: the
/// edited lines at once, then the whole file off the main thread a moment after typing stops, putting on only the
/// colours that changed (`SyntaxRepaint`).
final class EditBuffer: NSObject, NSTextStorageDelegate {
    enum Conflict { case changed, deleted }

    let path: String
    let storage = NSTextStorage()
    let undo = UndoManager()
    let format: TextFileFormat
    let indent: IndentStyle
    let language: SyntaxLanguage?
    /// The file as last read or written; nil when it was deleted and the user kept their text.
    var base: Data?
    /// The file changed (or went) on disk while there were unsaved edits, and the user has not chosen yet.
    var conflict: Conflict?
    /// Where the caret was when the tab was last left.
    var selection = NSRange(location: 0, length: 0)
    private(set) var isDirty = false

    /// Unsaved or not changed (after an edit, an undo back to the saved text, or a save).
    var onDirtyChange: ((EditBuffer) -> Void)?
    /// The text changed (typing, undo, replace).
    var onEdit: ((EditBuffer) -> Void)?

    /// The text as last read or written, to tell unsaved edits from none (also after undoing them all).
    private var savedText: NSString
    private let attributes: [NSAttributedString.Key: Any]
    private var styles: [SyntaxKind: [NSAttributedString.Key: Any]] = [:]
    private var tokens: [SyntaxToken] = []
    /// The `version` the tokens were read from.
    private var tokensVersion = -1
    private var span = EditSpan()
    /// Counts edits to the text: the editor's folds kept for a tab in the background come back only for the same text.
    private(set) var version = 0

    /// The tokens of the whole text as it is now, when the last full pass is current (code folding reuses them).
    var currentTokens: [SyntaxToken]? { tokensVersion == version ? tokens : nil }
    /// Lines edited since the text view last finished an edit: coloured at once.
    private var pendingLines: NSRange?
    private var colourWork: DispatchWorkItem?
    private var dirtyCheckQueued = false
    /// True while the buffer itself changes attributes, which are not edits.
    private var painting = false

    /// Larger edits (a paste, Replace All) skip the instant colours and wait for the full pass.
    private static let instantLimit = 4_000
    /// How long after the last keystroke the whole file is coloured again.
    private static let settle: TimeInterval = 0.12

    /// A buffer for the file at `path`, read from `data`. `shown` is the same text as the reader already has it
    /// (coloured or plain); it is used when it matches, so opening a tab does not colour it twice. Nil when the
    /// file cannot be saved exactly as it was read (`TextFileFormat.read`): it stays read-only.
    init?(path: String, data: Data, shown: NSAttributedString?, attributes: [NSAttributedString.Key: Any]) {
        guard let (text, format) = TextFileFormat.read(data) else { return nil }
        self.path = path
        self.format = format
        self.base = data
        self.attributes = attributes
        indent = IndentStyle.detect(in: text)
        language = Highlighter.language(fileName: (path as NSString).lastPathComponent, text: text)
        savedText = NSString(string: text)
        super.init()
        // Two Foundation strings compare in one pass; a Swift string on one side would be read a character at a time.
        if let shown, (shown.string as NSString).isEqual(to: savedText as String) {
            storage.setAttributedString(shown)
        } else {
            storage.setAttributedString(NSAttributedString(string: text, attributes: attributes))
        }
        storage.delegate = self
        undo.levelsOfUndo = 200
        buildStyles()
        colourAll()
    }

    // MARK: Saving

    /// The bytes a save writes now.
    func encoded() -> Data { format.write(storage.string) }

    /// After a save of `data`: nothing is unsaved, and the disk holds `data`.
    func markSaved(_ data: Data) {
        base = data
        savedText = storage.string as NSString
        conflict = nil
        setDirty(false)
    }

    /// Keep mine: the version on disk (`disk`, nil when deleted) is known and set aside; the next save replaces it.
    func keepMine(over disk: Data?) {
        base = disk
        conflict = nil
    }

    /// The disk caught up with the editor (`DiskChange.adopt`).
    func adopt(_ disk: Data) {
        base = disk
        savedText = storage.string as NSString
        conflict = nil
        setDirty(false)
    }

    /// Unsaved edits brought back from a backup (`UnsavedBackup`) after the app quit without saving them: the text
    /// becomes `edited`, and `base` is what they were made against, so a change on disk since shows as a conflict
    /// when the disk is checked. There is no undo back to the file; Reload is the way back.
    func restore(edited: Data, base: Data?) {
        guard let (text, _) = TextFileFormat.read(edited) else { return }
        storage.replaceCharacters(in: NSRange(location: 0, length: storage.length), with: NSAttributedString(string: text, attributes: attributes))
        self.base = base
        setDirty(!(storage.string as NSString).isEqual(to: savedText as String))
    }

    /// What a backup of these edits holds now.
    func backup() -> UnsavedBackup {
        UnsavedBackup(path: path, base: base, edited: encoded(), saved: Date())
    }

    /// Something to keep when the tab is not in front: unsaved edits, or an undo history worth coming back to.
    var isWorthKeeping: Bool { isDirty || undo.canUndo || undo.canRedo || conflict != nil }

    private func setDirty(_ dirty: Bool) {
        guard dirty != isDirty else { return }
        isDirty = dirty
        onDirtyChange?(self)
    }

    /// Compared once per run of the main loop, not per keystroke: the lengths usually differ, which is instant.
    private func queueDirtyCheck() {
        guard !dirtyCheckQueued else { return }
        dirtyCheckQueued = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.dirtyCheckQueued = false
            self.setDirty(!(self.storage.string as NSString).isEqual(to: self.savedText as String))
        }
    }

    // MARK: Edits

    func textStorage(_ textStorage: NSTextStorage, didProcessEditing editedMask: NSTextStorageEditActions, range editedRange: NSRange, changeInLength delta: Int) {
        guard editedMask.contains(.editedCharacters), !painting else { return }
        version += 1
        span.record(editedRange, changeInLength: delta)
        pendingLines = pendingLines.map { NSUnionRange(Self.shifted($0, by: editedRange, delta), editedRange) } ?? editedRange
        // The text view's own edits end with `textDidChange` (`finishEdit`); anything else is caught here.
        DispatchQueue.main.async { [weak self] in self?.finishEdit() }
        queueDirtyCheck()
        scheduleColours()
    }

    /// After an edit: the edited lines get their colours at once, before the text is drawn.
    func finishEdit() {
        guard let pending = pendingLines else { return }
        pendingLines = nil
        colourLines(pending)
        onEdit?(self)
    }

    /// A range of earlier edits, moved as a later edit moved the text.
    private static func shifted(_ range: NSRange, by edit: NSRange, _ delta: Int) -> NSRange {
        let replacedEnd = NSMaxRange(edit) - delta
        var start = range.location, end = NSMaxRange(range)
        if start >= replacedEnd { start += delta } else if start > edit.location { start = edit.location }
        if end >= replacedEnd { end += delta } else if end > edit.location { end = NSMaxRange(edit) }
        return NSRange(location: start, length: max(0, end - start))
    }

    // MARK: Colours

    private func buildStyles() {
        let base = attributes[.font] as? NSFont
        for kind in SyntaxKind.allCases {
            var style: [NSAttributedString.Key: Any] = [.foregroundColor: Highlighter.color(for: kind)]
            if let base, let font = Highlighter.styled(base, kind) { style[.font] = font }
            styles[kind] = style
        }
    }

    /// The instant step: the edited lines, read on their own. Skipped when a comment or string runs into or out
    /// of them, where a line alone would read wrong; the text typed there already has the colour around it, and
    /// the full pass follows.
    private func colourLines(_ edited: NSRange) {
        let text = storage.string as NSString
        let length = text.length
        guard length > 0 else { return }
        let clamped = NSRange(location: min(edited.location, length), length: max(0, min(NSMaxRange(edited), length) - min(edited.location, length)))
        let lines = text.lineRange(for: clamped)
        guard lines.length > 0 else { return }
        painting = true
        storage.beginEditing()
        // Plain first: whatever came with a paste goes, and the colours start from the code's own.
        storage.setAttributes(attributes, range: lines)
        if let language, lines.length <= Self.instantLimit, !runsAcross(lines, in: text) {
            for token in Tokenizer.tokens(in: text.substring(with: lines), language: language) {
                storage.addAttributes(styles[token.kind]!, range: NSRange(location: lines.location + token.location, length: token.length))
            }
        }
        storage.endEditing()
        painting = false
    }

    /// True when the line break before or after `lines` was coloured, so a token spans it.
    private func runsAcross(_ lines: NSRange, in text: NSString) -> Bool {
        let plain = attributes[.foregroundColor] as? NSColor
        func coloured(_ index: Int) -> Bool {
            guard index >= 0, index < storage.length else { return false }
            return storage.attribute(.foregroundColor, at: index, effectiveRange: nil) as? NSColor != plain
        }
        let end = NSMaxRange(lines)
        return coloured(lines.location - 1) || (end < text.length && coloured(end - 1))
    }

    private func scheduleColours() {
        guard language != nil else { return }
        colourWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.colourAll() }
        colourWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.settle, execute: work)
    }

    /// The full step, off the main thread. Only the range whose tokens changed is painted; if the text changed
    /// again meanwhile, the result is dropped and the next pass (already scheduled) does it.
    private func colourAll() {
        guard let language else { return }
        let snapshot = (storage.string as NSString).copy() as! NSString
        let expected = version
        let old = tokens
        let span = span
        let length = snapshot.length
        let input = Unchecked(snapshot)
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let new = Tokenizer.tokens(in: input.value, language: language)
            let repaint = SyntaxRepaint.range(old: old, new: new, span: span, length: length)
            DispatchQueue.main.async {
                guard let self, self.version == expected else { return }
                self.tokens = new
                self.tokensVersion = expected
                self.span = EditSpan()
                // A buffer made from text that was already coloured needs only its tokens.
                if old.isEmpty, span.isEmpty, self.isColoured(new) { return }
                if let repaint { self.paint(repaint) }
            }
        }
    }

    /// Whether the storage already shows these tokens (checked on a few of them).
    private func isColoured(_ tokens: [SyntaxToken]) -> Bool {
        guard !tokens.isEmpty else { return true }
        let picks = [tokens[0], tokens[tokens.count / 2], tokens[tokens.count - 1]]
        return picks.allSatisfy { token in
            token.end <= storage.length && (storage.attribute(.foregroundColor, at: token.location, effectiveRange: nil) as? NSColor) == Highlighter.color(for: token.kind)
        }
    }

    /// Puts the current tokens' colours on `range`, widened to whole lines.
    private func paint(_ range: NSRange) {
        let text = storage.string as NSString
        guard text.length > 0 else { return }
        let start = min(range.location, text.length)
        let lines = text.lineRange(for: NSRange(location: start, length: min(NSMaxRange(range), text.length) - start))
        guard lines.length > 0 else { return }
        // The first token that ends inside the range, by binary search: tokens are sorted and never overlap.
        var low = 0, high = tokens.count
        while low < high {
            let middle = (low + high) / 2
            if tokens[middle].end <= lines.location { low = middle + 1 } else { high = middle }
        }
        painting = true
        storage.beginEditing()
        storage.setAttributes(attributes, range: lines)
        var index = low
        while index < tokens.count, tokens[index].location < NSMaxRange(lines) {
            let clipped = NSIntersectionRange(tokens[index].range, lines)
            if clipped.length > 0 { storage.addAttributes(styles[tokens[index].kind]!, range: clipped) }
            index += 1
        }
        storage.endEditing()
        painting = false
    }
}
