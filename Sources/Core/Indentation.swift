import Foundation

/// How a file indents: with tabs, or with a number of spaces per level. Worked out from the file itself, so Tab
/// inserts what the file already uses and Return keeps a line's indentation.
struct IndentStyle: Equatable {
    var usesTabs: Bool
    /// Columns per level. For tabs, how wide a tab shows (the reader's tab stops are four spaces apart).
    var width: Int

    /// When a file says nothing (no indented lines): four spaces.
    static let fallback = IndentStyle(usesTabs: false, width: 4)
    static let tabWidth = 4

    /// One level of indentation.
    var unit: String { usesTabs ? "\t" : String(repeating: " ", count: width) }

    // MARK: Detecting

    /// Reads the indentation of the first `lineLimit` lines. Tabs win when more lines start with a tab than with
    /// spaces. For spaces, the width is the step seen most often between one indented line and the next (two to
    /// eight; a one-space step is the ` * ` of a doc comment, not a level).
    static func detect(in text: String, lineLimit: Int = 10_000) -> IndentStyle {
        var tabLines = 0, spaceLines = 0
        var steps: [Int: Int] = [:]
        var previous = 0
        var seen = 0
        for raw in text.utf8.split(separator: 10, omittingEmptySubsequences: false) {
            seen += 1
            if seen > lineLimit { break }
            var spaces = 0
            var startsWithTab = false
            var rest: UInt8?
            for byte in raw {
                if byte == 32 { spaces += 1; continue }
                if byte == 9 { if spaces == 0 { startsWithTab = true }; break }
                rest = byte
                break
            }
            if startsWithTab { tabLines += 1; continue }
            guard let first = rest, first != 13 else { continue } // blank, or only whitespace
            if spaces > 0 { spaceLines += 1 }
            if first == UInt8(ascii: "*") { continue } // inside a block comment: aligned, not indented
            let step = abs(spaces - previous)
            if (2...8).contains(step) { steps[step, default: 0] += 1 }
            previous = spaces
        }
        if tabLines > spaceLines { return IndentStyle(usesTabs: true, width: tabWidth) }
        guard let best = steps.max(by: { $0.value != $1.value ? $0.value < $1.value : $0.key > $1.key }) else { return fallback }
        return IndentStyle(usesTabs: false, width: best.key)
    }

    // MARK: Typing

    /// The leading spaces and tabs of a line (or of the part of it before the caret).
    static func leadingWhitespace(of line: String) -> String {
        String(line.prefix { $0 == " " || $0 == "\t" })
    }

    /// What Return inserts: the line break, then the indentation of the line up to the caret. `beforeCaret` is
    /// the line's text from its start to the caret, so Return inside the indentation keeps only what is left of it.
    static func newline(beforeCaret: String, lineEnding: String) -> String {
        lineEnding + leadingWhitespace(of: beforeCaret)
    }

    /// The column after `text`, a tab reaching the next tab stop.
    func column(after text: String) -> Int {
        var column = 0
        for character in text {
            if character == "\t" { column += Self.tabWidth - column % Self.tabWidth } else { column += 1 }
        }
        return column
    }

    /// What Tab inserts with the caret after `beforeCaret` (the line's text up to the caret): a tab, or spaces up
    /// to the next multiple of the width.
    func tabInsertion(beforeCaret: String) -> String {
        if usesTabs { return "\t" }
        let column = column(after: beforeCaret)
        return String(repeating: " ", count: width - column % width)
    }

    /// The line one level further in. Blank lines stay as they are.
    func indented(_ line: String) -> String {
        line.allSatisfy { $0 == " " || $0 == "\t" } ? line : unit + line
    }

    /// The line one level further out: one leading tab, or up to `width` leading spaces.
    func outdented(_ line: String) -> String {
        if line.hasPrefix("\t") { return String(line.dropFirst()) }
        let spaces = line.prefix(while: { $0 == " " }).count
        return String(line.dropFirst(min(spaces, width)))
    }
}
