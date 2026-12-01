import Foundation

/// The brackets and quotes a language closes as they are typed.
struct PairSet: Equatable {
    struct Pair: Equatable {
        var open: unichar
        var close: unichar
    }

    var brackets: [Pair]
    var quotes: [unichar]

    static let none = PairSet(brackets: [], quotes: [])

    /// `()`, `[]` and `{}` everywhere but diffs; double quotes in code; single quotes where they make strings or
    /// characters (not Swift, Rust or JSON, where `'` is rare or a lifetime); backticks where they make strings.
    /// Markdown and plain text close brackets only, so apostrophes in prose stay single.
    static func of(_ language: SyntaxLanguage?) -> PairSet {
        let brackets = [Pair(open: 0x28, close: 0x29), Pair(open: 0x5B, close: 0x5D), Pair(open: 0x7B, close: 0x7D)]
        guard let language else { return PairSet(brackets: brackets, quotes: []) }
        switch language {
        case .diff: return .none
        case .markdown, .hashComments: return PairSet(brackets: brackets, quotes: [])
        default: break
        }
        var quotes: [unichar] = [0x22]
        let single: Set<SyntaxLanguage> = [.python, .javascript, .typescript, .tsx, .shell, .ruby, .php, .sql, .lua, .c, .cpp, .objc, .java,
                                           .kotlin, .csharp, .go, .css, .scss, .html, .xml, .twincat, .yaml, .toml, .structuredText,
                                           .dockerfile, .makefile]
        if single.contains(language) { quotes.append(0x27) }
        if [.javascript, .typescript, .tsx, .go, .shell].contains(language) { quotes.append(0x60) }
        return PairSet(brackets: brackets, quotes: quotes)
    }

    func bracket(opening unit: unichar) -> Pair? { brackets.first { $0.open == unit } }
    func bracket(closing unit: unichar) -> Pair? { brackets.first { $0.close == unit } }
}

/// Brackets and quotes as they are typed and deleted, and the bracket matching the one beside the caret. The rules
/// follow VS Code's defaults where they are stateless, and JetBrains IDEs' where VS Code would need to remember
/// which closers it inserted:
/// - an opener gets its closer when the caret is at the end of the line, before white space or before one of
///   `;:.,=}])>` (VS Code's `autoCloseBefore`); a quote also not after a letter or digit, nor inside a string or
///   comment;
/// - a closer typed in front of the same closer moves over it when the line has no more openers than closers
///   (so `foo(bar(|)` gets its second `)`), a quote when it ends the string the caret is in;
/// - an opener typed over a selection wraps it;
/// - Backspace between an empty pair deletes both; Return between brackets puts the closer on a line of its own.
enum BracketPairs {
    /// The characters before which an opener is closed at once.
    static let closeBefore: Set<unichar> = Set(";:.,=}])> \t\n\r".utf16)

    /// What typing `typed` at `caret` does, or nil when it is simply typed. `inStringOrComment` is only asked for
    /// a quote, so ordinary letters cost nothing at thousands of carets.
    static func typing(_ typed: unichar, in text: NSString, caret: Caret, pairs: PairSet, inStringOrComment: @autoclosure () -> Bool) -> CaretEdit? {
        let isQuote = pairs.quotes.contains(typed)
        let opener = pairs.bracket(opening: typed)
        guard isQuote || opener != nil || pairs.bracket(closing: typed) != nil else { return nil }
        if !caret.isEmpty {
            guard let close = isQuote ? typed : opener?.close else { return nil }
            let inner = text.substring(with: caret.range)
            let length = (inner as NSString).length
            let wrapped = String(utf16CodeUnits: [typed], count: 1) + inner + String(utf16CodeUnits: [close], count: 1)
            let selection = caret.anchor <= caret.head ? Caret(anchor: 1, head: 1 + length) : Caret(anchor: 1 + length, head: 1)
            return CaretEdit(range: caret.range, text: wrapped, selection: selection)
        }
        let at = caret.head
        let next: unichar? = at < text.length ? text.character(at: at) : nil
        if next == typed {
            if let pair = pairs.bracket(closing: typed), balance(of: pair, onLineAt: at, in: text) <= 0 {
                return CaretEdit(range: NSRange(location: at, length: 0), text: "", selection: Caret(1))
            }
            if isQuote, quotesBefore(at, quote: typed, in: text) % 2 == 1 {
                return CaretEdit(range: NSRange(location: at, length: 0), text: "", selection: Caret(1))
            }
        }
        let closes = next.map(closeBefore.contains) ?? true
        guard closes else { return nil }
        if let opener {
            return CaretEdit(range: NSRange(location: at, length: 0), text: String(utf16CodeUnits: [opener.open, opener.close], count: 2), selection: Caret(1))
        }
        if isQuote, quotesBefore(at, quote: typed, in: text) % 2 == 0, !inStringOrComment() {
            let previous: unichar? = at > 0 ? text.character(at: at - 1) : nil
            if let previous, TextLines.isWord(previous) || previous == typed { return nil }
            return CaretEdit(range: NSRange(location: at, length: 0), text: String(utf16CodeUnits: [typed, typed], count: 2), selection: Caret(1))
        }
        return nil
    }

    /// The pair Backspace at `caret` deletes, when the caret sits between an empty one: `(|)`, or `"|"` where the
    /// first quote opens a string.
    static func deletingPair(in text: NSString, caret: Int, pairs: PairSet) -> NSRange? {
        guard caret > 0, caret < text.length else { return nil }
        let previous = text.character(at: caret - 1), next = text.character(at: caret)
        if let pair = pairs.bracket(opening: previous), pair.close == next { return NSRange(location: caret - 1, length: 2) }
        if pairs.quotes.contains(previous), next == previous, quotesBefore(caret, quote: previous, in: text) % 2 == 1 {
            return NSRange(location: caret - 1, length: 2)
        }
        return nil
    }

    /// Return between a pair of brackets (`{|}`): the caret goes to a new line one level in, the closer to the line
    /// after it at the old indentation.
    static func newlineBetween(in text: NSString, caret: Int, pairs: PairSet, indent: IndentStyle, lineEnding: String) -> CaretEdit? {
        guard caret > 0, caret < text.length, let pair = pairs.bracket(opening: text.character(at: caret - 1)), text.character(at: caret) == pair.close else { return nil }
        let line = TextLines.bounds(at: caret, in: text)
        let lead = IndentStyle.leadingWhitespace(of: text.substring(with: NSRange(location: line.start, length: caret - line.start)))
        let inner = lineEnding + lead + indent.unit
        return CaretEdit(range: NSRange(location: caret, length: 0), text: inner + lineEnding + lead, selection: Caret((inner as NSString).length))
    }

    /// Openers minus closers of `pair` on the line holding `location`.
    static func balance(of pair: PairSet.Pair, onLineAt location: Int, in text: NSString) -> Int {
        let line = TextLines.bounds(at: location, in: text)
        var balance = 0
        for at in line.start..<line.contentEnd {
            let unit = text.character(at: at)
            if unit == pair.open { balance += 1 } else if unit == pair.close { balance -= 1 }
        }
        return balance
    }

    /// How many unescaped `quote`s come before `location` on its line: odd means `location` is inside a string.
    static func quotesBefore(_ location: Int, quote: unichar, in text: NSString) -> Int {
        let line = TextLines.bounds(at: location, in: text)
        var count = 0
        var escaped = false
        for at in line.start..<min(location, line.contentEnd) {
            let unit = text.character(at: at)
            if escaped {
                escaped = false
            } else if unit == 0x5C {
                escaped = true
            } else if unit == quote {
                count += 1
            }
        }
        return count
    }

    // MARK: Matching

    /// The brackets that pair up, by kind.
    private static let matching: [(open: unichar, close: unichar)] = [(0x28, 0x29), (0x5B, 0x5D), (0x7B, 0x7D)]

    /// The bracket beside the caret (the one before it first, as VS Code does) and the one it pairs with, counting
    /// only brackets for which `isCode` is true (not in strings or comments). The search stops after `limit`
    /// characters, so a stray bracket at the top of a long file costs a bounded look.
    static func match(in text: NSString, at caret: Int, limit: Int = 100_000, isCode: (Int) -> Bool) -> (open: Int, close: Int)? {
        for at in [caret - 1, caret] where at >= 0 && at < text.length {
            let unit = text.character(at: at)
            if let pair = matching.first(where: { $0.open == unit }), isCode(at) {
                return scan(text, from: at, open: pair.open, close: pair.close, forward: true, limit: limit, isCode: isCode).map { (at, $0) }
            }
            if let pair = matching.first(where: { $0.close == unit }), isCode(at) {
                return scan(text, from: at, open: pair.open, close: pair.close, forward: false, limit: limit, isCode: isCode).map { ($0, at) }
            }
        }
        return nil
    }

    /// Reads the text in chunks rather than a character at a time: a long scan is a few copies, not a call per character.
    private static func scan(_ text: NSString, from: Int, open: unichar, close: unichar, forward: Bool, limit: Int, isCode: (Int) -> Bool) -> Int? {
        let chunk = 4096
        var buffer = [unichar](repeating: 0, count: chunk)
        var depth = 0
        if forward {
            var at = from + 1
            let end = min(text.length, from + 1 + limit)
            while at < end {
                let count = min(chunk, end - at)
                text.getCharacters(&buffer, range: NSRange(location: at, length: count))
                for k in 0..<count where buffer[k] == open || buffer[k] == close {
                    guard isCode(at + k) else { continue }
                    if buffer[k] == open { depth += 1 } else if depth == 0 { return at + k } else { depth -= 1 }
                }
                at += count
            }
        } else {
            var end = from
            let start = max(0, from - limit)
            while end > start {
                let count = min(chunk, end - start)
                let at = end - count
                text.getCharacters(&buffer, range: NSRange(location: at, length: count))
                for k in stride(from: count - 1, through: 0, by: -1) where buffer[k] == open || buffer[k] == close {
                    guard isCode(at + k) else { continue }
                    if buffer[k] == close { depth += 1 } else if depth == 0 { return at + k } else { depth -= 1 }
                }
                end = at
            }
        }
        return nil
    }
}
