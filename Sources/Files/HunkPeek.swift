import AppKit

/// The change peek: a click on a change mark in a file's gutter (or F7) opens it under the change, in the code, as
/// VS Code's dirty-diff peek and JetBrains' change popup do. It says where the change is and what it did, shows the
/// lines as the last commit had them, and offers Revert (one undo step of the unsaved text) and the previous and next
/// change.
final class HunkPeekView: NSView, ZoneSizing {
    var onPrevious: (() -> Void)?
    var onNext: (() -> Void)?
    var onRevert: (() -> Void)?
    var onClose: (() -> Void)?

    /// Old lines shown at most; the rest are counted.
    static let maxLines = 20

    private var code: ZoneCodeView?
    private var bodyHeight: NSLayoutConstraint?

    /// `wraps`: whether the code around the peek wraps, so the old lines do too.
    init(hunk: LineHunk, index: Int, count: Int, fileName: String, canRevert: Bool, inset: CGFloat, wraps: Bool) {
        super.init(frame: .zero)
        let title = NSTextField(labelWithString: hunk.title)
        title.font = Theme.font(TextStyle.body.weight(.medium))
        title.textColor = Theme.strong
        let summary = NSTextField(labelWithString: hunk.summary)
        summary.toolTip = "Against the last commit"
        summary.font = Theme.font(TextStyle.callout)
        summary.textColor = Theme.muted
        summary.lineBreakMode = .byTruncatingTail
        summary.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        let position = NSTextField(labelWithString: "\(index + 1) of \(count)")
        position.font = Theme.font(TextStyle.callout, tabular: true)
        position.textColor = Theme.muted
        let previous = FlatButton(title: "Previous change", symbol: "chevron.up", kind: .ghost, size: .icon, target: self, action: #selector(previousPressed))
        let next = FlatButton(title: "Next change", symbol: "chevron.down", kind: .ghost, size: .icon, target: self, action: #selector(nextPressed))
        previous.addTip("Previous change", action: #selector(MainWindowController.previousChange(_:)))
        next.addTip("Next change", action: #selector(MainWindowController.nextChange(_:)))
        previous.isEnabled = count > 1
        next.isEnabled = count > 1
        let revert = FlatButton(title: "Revert", symbol: "arrow.uturn.backward", kind: .secondary, size: .compact, target: self, action: #selector(revertPressed))
        revert.setAccessibilityLabel("Revert change")
        revert.isEnabled = canRevert
        revert.addTip(canRevert ? "Puts these lines back as the last commit has them, unsaved" : "This file can't be edited here")
        let close = FlatButton(title: "Close", symbol: "xmark", kind: .ghost, size: .icon, target: self, action: #selector(closePressed))
        close.setAccessibilityLabel("Close change peek")

        let header = NSStackView(views: [title, summary, NSView(), position, previous, next, revert, close])
        header.orientation = .horizontal
        header.alignment = .centerY
        header.spacing = Space.s
        header.setCustomSpacing(Space.xxs, after: previous)
        header.setCustomSpacing(Space.m, after: next)
        header.translatesAutoresizingMaskIntoConstraints = false
        addSubview(header)

        let body: NSView
        if hunk.oldLines.isEmpty {
            let note = NSTextField(labelWithString: hunk.new.count == 1 ? "This line is new. Revert removes it." : "These lines are new. Revert removes them.")
            note.font = Theme.font(TextStyle.callout)
            note.textColor = Theme.muted
            body = note
        } else {
            var shown = Array(hunk.oldLines.prefix(Self.maxLines))
            let more = hunk.oldLines.count - shown.count
            if more > 0 { shown.append("… \(more) more lines") }
            let code = ZoneCodeView(lines: shown, fileName: fileName, band: Theme.removed.withAlphaComponent(DiffBand.line), inset: inset, wraps: wraps)
            code.setAccessibilityLabel(hunk.oldLines.count == 1 ? "1 line as the last commit has it" : "\(hunk.oldLines.count) lines as the last commit has them")
            self.code = code
            body = code
        }
        body.translatesAutoresizingMaskIntoConstraints = false
        addSubview(body)
        let height = body.heightAnchor.constraint(equalToConstant: TextStyle.callout.lineHeight)
        bodyHeight = height
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: topAnchor, constant: Space.xs),
            header.heightAnchor.constraint(equalToConstant: Metric.row),
            header.leadingAnchor.constraint(equalTo: leadingAnchor, constant: inset),
            header.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Space.l),
            body.topAnchor.constraint(equalTo: header.bottomAnchor, constant: Space.xxs),
            body.leadingAnchor.constraint(equalTo: leadingAnchor, constant: hunk.oldLines.isEmpty ? inset : 0),
            body.trailingAnchor.constraint(equalTo: trailingAnchor),
            height,
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel("Change \(index + 1) of \(count): \(hunk.title), \(hunk.summary)")
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    func zoneHeight(forWidth width: CGFloat) -> CGFloat {
        let body = code?.zoneHeight(forWidth: width) ?? TextStyle.callout.lineHeight
        bodyHeight?.constant = body
        return Space.xs + Metric.row + Space.xxs + body + Space.s
    }

    /// A step lighter than the code, with a line above and below, so it reads as set into the text.
    override func draw(_ dirtyRect: NSRect) {
        Theme.side.setFill()
        bounds.fill()
        Theme.border.setFill()
        NSRect(x: 0, y: 0, width: bounds.width, height: Stroke.hairline).fill()
        NSRect(x: 0, y: bounds.maxY - Stroke.hairline, width: bounds.width, height: Stroke.hairline).fill()
    }

    @objc private func previousPressed() { onPrevious?() }
    @objc private func nextPressed() { onNext?() }
    @objc private func revertPressed() { onRevert?() }
    @objc private func closePressed() { onClose?() }
}

/// How strongly changed lines are tinted outside the diff views: the same as theirs.
enum DiffBand {
    static let line: CGFloat = 0.13
}

extension FileViewController {
    /// Applies an edit to the file's text as one undo step, as typing would: the text stays unsaved until saved.
    @discardableResult
    func apply(_ edit: TextEdit, actionName: String) -> Bool {
        guard buffer != nil, textView.isEditable, let storage = textView.textStorage, NSMaxRange(edit.range) <= storage.length else { return false }
        textView.breakUndoCoalescing()
        guard textView.shouldChangeText(in: edit.range, replacementString: edit.replacement) else { return false }
        storage.replaceCharacters(in: edit.range, with: edit.replacement)
        textView.didChangeText()
        textView.breakUndoCoalescing()
        textView.undoManager?.setActionName(actionName)
        return true
    }

    /// The caret's line (1-based) in the code.
    var caretLine: Int {
        let text = textView.string as NSString
        return TextSelection(in: text, location: textView.selectedRange().location, length: 0).line
    }
}

extension EditBuffer {
    /// Applies an edit to a buffer whose tab may not be in front, as one undo step in its own history.
    func apply(_ edit: TextEdit, actionName: String) {
        guard NSMaxRange(edit.range) <= storage.length else { return }
        let old = (storage.string as NSString).substring(with: edit.range)
        let inverse = TextEdit(range: NSRange(location: edit.range.location, length: (edit.replacement as NSString).length), replacement: old)
        undo.registerUndo(withTarget: self) { buffer in buffer.apply(inverse, actionName: actionName) }
        undo.setActionName(actionName)
        storage.replaceCharacters(in: edit.range, with: edit.replacement)
    }
}
