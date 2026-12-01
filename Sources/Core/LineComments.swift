import Foundation

/// How a language writes comments: a line comment (`//`, `#`, `--`) and a block comment (`/*` `*/`, `<!--` `-->`).
/// The languages read by the shared code scanner take theirs from `CodeSpec`, so each token is written down once.
struct CommentTokens: Equatable {
    var line: String?
    var blockOpen: String?
    var blockClose: String?

    static let none = CommentTokens()

    var isEmpty: Bool { line == nil && blockOpen == nil }

    /// The tokens for a file. `fileName` tells a Windows `.ini` (`;`) from the other key-value files read as INI
    /// (`.env`, `.properties`, `.editorconfig`), which all take `#`.
    static func of(_ language: SyntaxLanguage?, fileName: String = "") -> CommentTokens {
        guard let language else { return .none }
        if let spec = CodeSpec.of(language) {
            let line = spec.lineComments.first.map { String(decoding: $0, as: UTF16.self) }
            let block = spec.blockComments.first.map { (String(decoding: $0.open, as: UTF16.self), String(decoding: $0.close, as: UTF16.self)) }
            return CommentTokens(line: line, blockOpen: block?.0, blockClose: block?.1)
        }
        switch language {
        case .yaml, .toml, .shell, .makefile, .dockerfile, .hashComments: return CommentTokens(line: "#")
        case .ini: return CommentTokens(line: fileName.lowercased().hasSuffix(".ini") ? ";" : "#")
        case .css: return CommentTokens(blockOpen: "/*", blockClose: "*/")
        case .scss: return CommentTokens(line: "//", blockOpen: "/*", blockClose: "*/")
        case .markdown, .html, .xml, .twincat: return CommentTokens(blockOpen: "<!--", blockClose: "-->")
        default: return .none
        }
    }

    /// The tokens at a place in a file: in a TwinCAT file, structured text inside a `<![CDATA[` section and XML
    /// outside it; elsewhere the file's own.
    static func at(_ location: Int, in text: NSString, language: SyntaxLanguage?, fileName: String = "") -> CommentTokens {
        guard language == .twincat else { return of(language, fileName: fileName) }
        let before = NSRange(location: 0, length: min(location, text.length))
        let open = text.range(of: "<![CDATA[", options: [.literal, .backwards], range: before)
        guard open.location != NSNotFound else { return of(.xml) }
        let close = text.range(of: "]]>", options: [.literal, .backwards], range: before)
        return close.location == NSNotFound || close.location < open.location ? of(.structuredText) : of(.xml)
    }
}

/// Toggle Line Comment (⌘/), as VS Code does it. For each caret's lines:
/// - when every line with text already starts with the comment token, the tokens (and one space after each) go;
/// - otherwise each line with text gets the token and a space, all at the same column: the least indentation among
///   them, rounded down to the indent width, so the comments line up;
/// - blank lines are left alone, unless every line is blank (then they are commented too, without a trailing space);
/// - a language with only block comments (CSS, HTML, markdown) wraps the lines' text in one block, or unwraps it.
/// A selection ending at the very start of a line does not take that line. All of it is one change for undo.
enum LineComments {
    /// Nil when nothing changes (no comment tokens, or only blank lines in a block-comment language).
    static func toggle(in text: NSString, carets: [Caret], primary: Int, tokens: (Int) -> CommentTokens, tabWidth: Int, indentWidth: Int) -> EditResult? {
        var changes: [TextChange] = []
        for group in LineEdits.groups(carets, in: text, touching: false) {
            let lines = LineEdits.lines(in: group, of: text)
            let found = tokens(group.location)
            if let token = found.line {
                changes += lineComment(lines, token: token, in: text, tabWidth: tabWidth, indentWidth: indentWidth)
            } else if let open = found.blockOpen, let close = found.blockClose {
                changes += blockComment(lines, open: open, close: close, in: text)
            }
        }
        guard !changes.isEmpty else { return nil }
        return EditResult(changes: changes.sorted { $0.range.location < $1.range.location }, mapping: carets, primary: primary)
    }

    private static func lineComment(_ lines: [TextLines.Bounds], token: String, in text: NSString, tabWidth: Int, indentWidth: Int) -> [TextChange] {
        let tokenLength = (token as NSString).length
        let filled = lines.filter { !TextLines.isBlank($0, in: text) }
        func starts(_ line: TextLines.Bounds) -> Int { NSMaxRange(TextLines.indentation(of: line, in: text)) }
        func hasToken(_ line: TextLines.Bounds) -> Bool {
            let at = starts(line)
            return at + tokenLength <= line.contentEnd && text.substring(with: NSRange(location: at, length: tokenLength)) == token
        }
        if filled.isEmpty {
            // Only blank lines: comment them all, the token after what white space there is.
            return lines.map { TextChange(range: NSRange(location: $0.contentEnd, length: 0), text: token) }
        }
        if filled.allSatisfy(hasToken) {
            return filled.map { line in
                let at = starts(line)
                var length = tokenLength
                if at + length < line.contentEnd, text.character(at: at + length) == 0x20 { length += 1 }
                return TextChange(range: NSRange(location: at, length: length), text: "")
            }
        }
        let least = filled.map { TextLines.column(of: starts($0), in: text, tabWidth: tabWidth) }.min() ?? 0
        let column = indentWidth > 0 ? least / indentWidth * indentWidth : least
        return filled.map { line in
            // Walk the indentation to the column; a tab that would carry past it is not split.
            var at = line.start, visual = 0
            while at < line.contentEnd, visual < column {
                let next = text.character(at: at) == 0x09 ? visual + tabWidth - visual % tabWidth : visual + 1
                if next > column { break }
                visual = next
                at += 1
            }
            return TextChange(range: NSRange(location: at, length: 0), text: token + " ")
        }
    }

    private static func blockComment(_ lines: [TextLines.Bounds], open: String, close: String, in text: NSString) -> [TextChange] {
        guard let first = lines.first(where: { !TextLines.isBlank($0, in: text) }), let last = lines.last(where: { !TextLines.isBlank($0, in: text) }) else { return [] }
        let start = NSMaxRange(TextLines.indentation(of: first, in: text))
        var end = last.contentEnd
        while end > start, TextLines.isBlank(text.character(at: end - 1)) { end -= 1 }
        let body = text.substring(with: NSRange(location: start, length: end - start))
        let openLength = (open as NSString).length, closeLength = (close as NSString).length
        if body.hasPrefix(open), body.hasSuffix(close), (body as NSString).length >= openLength + closeLength {
            var head = openLength, tail = closeLength
            if start + head < end - tail, text.character(at: start + head) == 0x20 { head += 1 }
            if end - tail > start + head, text.character(at: end - tail - 1) == 0x20 { tail += 1 }
            return [TextChange(range: NSRange(location: start, length: head), text: ""), TextChange(range: NSRange(location: end - tail, length: tail), text: "")]
        }
        return [TextChange(range: NSRange(location: start, length: 0), text: open + " "), TextChange(range: NSRange(location: end, length: 0), text: " " + close)]
    }
}
