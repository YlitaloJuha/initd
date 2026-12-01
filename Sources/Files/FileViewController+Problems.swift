import AppKit

extension NSAttributedString.Key {
    /// A `ProblemMark` on the characters a run's error or warning is about. A temporary attribute of the text view's
    /// layout manager, never part of the text: it moves with edits, each editor group has its own, and saving or
    /// undoing never sees it. `BlockLayoutManager` draws it as a wavy line, `LineNumberRuler` as a mark in the gutter.
    static let problem = NSAttributedString.Key("initd.problem")
}

/// What one problem says, as the editor shows it: red for an error, amber for a warning.
final class ProblemMark: NSObject {
    let severity: Diagnostic.Severity
    let message: String
    /// The run it came from: "build.sh".
    let source: String

    init(_ problem: Diagnostic, source: String) {
        severity = problem.severity
        message = problem.message
        self.source = source
    }

    var colour: NSColor { severity == .error ? Theme.removed : Theme.modified }
    var title: String { severity == .error ? "Error" : "Warning" }
    /// The popover over its wavy line or its gutter mark.
    var detail: TipDetail { TipDetail(title, lines: [message], note: "From \(source)") }
}

/// The errors and warnings runs printed about the file in front: wavy lines under the code, marks in the gutter, and
/// the caret's moves from one to the next (F2, ⇧F2). The reader decides what is shown (`showRunProblems`).
extension FileViewController {
    private var problemRuler: LineNumberRuler? { textView.enclosingScrollView?.verticalRulerView as? LineNumberRuler }

    /// Marks these problems in the code on screen, in place of any before. Only code is marked: a rendered page's
    /// lines are not the file's.
    func setProblems(_ problems: [(problem: Diagnostic, source: String)]) {
        guard let manager = textView.layoutManager, let storage = textView.textStorage else { return }
        manager.removeTemporaryAttribute(.problem, forCharacterRange: NSRange(location: 0, length: storage.length))
        var count = 0
        if isCode, !problems.isEmpty {
            let text = storage.string as NSString
            let starts = LineIndex(storage.string).starts
            // Warnings first, so an error on the same characters is the one that shows.
            for (problem, source) in problems.sorted(by: { $0.problem.severity == .warning && $1.problem.severity == .error }) {
                guard let range = ProblemSpan.range(line: problem.line, column: problem.column, starts: starts, in: text) else { continue }
                manager.addTemporaryAttribute(.problem, value: ProblemMark(problem, source: source), forCharacterRange: range)
                count += 1
            }
        }
        problemRuler?.problemCount = count
        textView.needsDisplay = true
    }

    /// Where each problem marked in the text starts, and its mark, in the order of the text.
    var problemPlaces: [(range: NSRange, mark: ProblemMark)] {
        guard let manager = textView.layoutManager, let storage = textView.textStorage, (problemRuler?.problemCount ?? 0) > 0 else { return [] }
        let whole = NSRange(location: 0, length: storage.length)
        var found: [(NSRange, ProblemMark)] = []
        var index = 0
        while index < storage.length {
            var effective = NSRange()
            let value = manager.temporaryAttribute(.problem, atCharacterIndex: index, longestEffectiveRange: &effective, in: whole)
            if let mark = value as? ProblemMark { found.append((effective, mark)) }
            index = max(NSMaxRange(effective), index + 1)
        }
        return found
    }

    var hasProblems: Bool { isCode && (problemRuler?.problemCount ?? 0) > 0 }

    /// F2 and ⇧F2: the caret to the next (or previous) problem, going round at the ends, with its message shown as
    /// it would be under the pointer. False when there is none to go to.
    @discardableResult
    func moveToProblem(forward: Bool) -> Bool {
        let places = problemPlaces
        let caret = textView.selectedRange().location
        guard let start = RunProblemList.next(after: caret, in: places.map(\.range.location), forward: forward),
              let place = places.first(where: { $0.range.location == start }) else { return false }
        scroll(toCharacter: start, placement: .third, mark: false, select: true)
        showProblemTip(place.range, mark: place.mark)
        return true
    }

    /// The popover of a problem, over its wavy line.
    func showProblemTip(_ range: NSRange, mark: ProblemMark) {
        guard let manager = textView.layoutManager, let container = textView.textContainer else { return }
        let glyphs = manager.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
        var rect = manager.boundingRect(forGlyphRange: glyphs, in: container)
        rect.origin.x += textView.textContainerOrigin.x
        rect.origin.y += textView.textContainerOrigin.y
        Tooltips.shared.hovering(true, view: textView, content: TipContent(detail: mark.detail, part: "problem \(range.location)", rect: rect))
    }

    /// The popover of the problem marked on a line (1-based), over its mark in the gutter (the `problemtip` launch
    /// action, since a pointer cannot be moved in a screenshot run).
    func showGutterProblemTip(line: Int) {
        problemRuler?.showTip(line: line)
    }

    /// Puts the caret at a column (1-based) of a line, kept inside the line. For places a compiler printed.
    func placeCaret(line: Int, column: Int) {
        guard isCode, let text = textView.textStorage?.string as NSString?, text.length > 0 else { return }
        let start = Self.start(ofLine: line, in: text)
        let lineRange = text.lineRange(for: NSRange(location: start, length: 0))
        var end = NSMaxRange(lineRange)
        while end > start, [0x0A, 0x0D].contains(text.character(at: end - 1)) { end -= 1 }
        textView.setSelectedRange(NSRange(location: min(start + max(0, column - 1), end), length: 0))
    }
}
