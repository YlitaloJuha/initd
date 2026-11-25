import Foundation

/// UTF-16 code units the scanners compare against, and character classes over them.
/// Everything above ASCII counts as a letter, so identifiers in any script stay whole.
enum U {
    static let tab: UInt16 = 9, nl: UInt16 = 10, cr: UInt16 = 13, space: UInt16 = 32
    static let bang: UInt16 = 33, dquote: UInt16 = 34, hash: UInt16 = 35, dollar: UInt16 = 36, percent: UInt16 = 37
    static let amp: UInt16 = 38, squote: UInt16 = 39, lparen: UInt16 = 40, rparen: UInt16 = 41, star: UInt16 = 42
    static let plus: UInt16 = 43, comma: UInt16 = 44, minus: UInt16 = 45, dot: UInt16 = 46, slash: UInt16 = 47
    static let colon: UInt16 = 58, semicolon: UInt16 = 59, lt: UInt16 = 60, eq: UInt16 = 61, gt: UInt16 = 62
    static let question: UInt16 = 63, at: UInt16 = 64, lbracket: UInt16 = 91, backslash: UInt16 = 92, rbracket: UInt16 = 93
    static let underscore: UInt16 = 95, backtick: UInt16 = 96, lbrace: UInt16 = 123, pipe: UInt16 = 124, rbrace: UInt16 = 125
    static let tilde: UInt16 = 126

    @inline(__always) static func isDigit(_ c: UInt16) -> Bool { c &- 48 < 10 }
    @inline(__always) static func isHexDigit(_ c: UInt16) -> Bool { c &- 48 < 10 || (c | 0x20) &- 97 < 6 }
    @inline(__always) static func isLetter(_ c: UInt16) -> Bool { (c | 0x20) &- 97 < 26 }
    @inline(__always) static func isUpper(_ c: UInt16) -> Bool { c &- 65 < 26 }
    @inline(__always) static func isLower(_ c: UInt16) -> Bool { c &- 97 < 26 }
    @inline(__always) static func isIdentStart(_ c: UInt16) -> Bool {
        isLetter(c) || c == underscore || (c >= 0x80 && c != 0xA0 && c != 0xFEFF && c != 0x2028 && c != 0x2029)
    }
    @inline(__always) static func isIdentPart(_ c: UInt16) -> Bool { isIdentStart(c) || isDigit(c) }
    @inline(__always) static func isSpace(_ c: UInt16) -> Bool { c == space || c == tab || c == 12 || c == 0xA0 || c == 0xFEFF }
    @inline(__always) static func isNewline(_ c: UInt16) -> Bool { c == nl || c == cr }
    @inline(__always) static func lower(_ c: UInt16) -> UInt16 { isUpper(c) ? c | 0x20 : c }

    static func units(_ s: String) -> [UInt16] { Array(s.utf16) }
}

/// Things a word can do besides taking a colour.
struct WordFlags: OptionSet {
    let rawValue: UInt16
    /// Only a keyword when an identifier, a string or `{` follows: `type Foo` but not `{ type: 1 }` or `get(key)`.
    static let contextual = WordFlags(rawValue: 1 << 0)
    /// The next identifier is a function name (`def`, `func`, `function`).
    static let declaresFunction = WordFlags(rawValue: 1 << 1)
    /// The next identifier is a type name (`class`, `struct`, `extends`).
    static let declaresType = WordFlags(rawValue: 1 << 2)
    /// `let`, `var`, `const`: whatever was pending is over, and `const f = () =>` may name a function.
    static let declaresVariable = WordFlags(rawValue: 1 << 3)
    /// Python's soft keywords (`match`, `case`): keywords only at the start of a line.
    static let lineStart = WordFlags(rawValue: 1 << 4)
    /// Structured Text: `VAR…` and `STRUCT` open a declaration block, `END_VAR` and `END_STRUCT` close it.
    static let opensDeclarations = WordFlags(rawValue: 1 << 5)
    static let closesDeclarations = WordFlags(rawValue: 1 << 6)
    /// Structured Text: `FUNCTION`, `METHOD` …: the rest of the line declares, so `: INT` names a type.
    static let declarationLine = WordFlags(rawValue: 1 << 7)
    /// Structured Text: `OF` and `TO` inside declarations are followed by a type.
    static let typeFollowsInDeclarations = WordFlags(rawValue: 1 << 8)
}

/// A set of words with a colour each, looked up straight from the source buffer without making strings.
struct WordTable {
    struct Entry {
        let units: [UInt16]
        let kind: SyntaxKind
        let flags: WordFlags
    }

    private var buckets: [UInt32: [Entry]] = [:]
    let ignoresCase: Bool

    init(ignoresCase: Bool = false) {
        self.ignoresCase = ignoresCase
    }

    /// Adds space-separated words. A later entry for the same word replaces the earlier one.
    mutating func add(_ kind: SyntaxKind, _ words: String, _ flags: WordFlags = []) {
        for word in words.split(whereSeparator: { $0 == " " || $0 == "\n" }) {
            let units = U.units(ignoresCase ? word.lowercased() : String(word))
            let key = Self.key(units.count, units[0], units[units.count - 1])
            var bucket = buckets[key] ?? []
            bucket.removeAll { $0.units == units }
            bucket.append(Entry(units: units, kind: kind, flags: flags))
            buckets[key] = bucket
        }
    }

    /// Adds flags to words that are already in the table.
    mutating func flag(_ words: String, _ flags: WordFlags) {
        for word in words.split(separator: " ") {
            let units = U.units(ignoresCase ? word.lowercased() : String(word))
            let key = Self.key(units.count, units[0], units[units.count - 1])
            guard var bucket = buckets[key], let index = bucket.firstIndex(where: { $0.units == units }) else { continue }
            bucket[index] = Entry(units: units, kind: bucket[index].kind, flags: bucket[index].flags.union(flags))
            buckets[key] = bucket
        }
    }

    func lookup(_ c: UnsafeBufferPointer<UInt16>, _ start: Int, _ end: Int) -> Entry? {
        let length = end - start
        guard length > 0, length < 40, !buckets.isEmpty else { return nil }
        let first = ignoresCase ? U.lower(c[start]) : c[start]
        let last = ignoresCase ? U.lower(c[end - 1]) : c[end - 1]
        guard let bucket = buckets[Self.key(length, first, last)] else { return nil }
        candidates: for entry in bucket {
            for k in 0..<length {
                let unit = ignoresCase ? U.lower(c[start + k]) : c[start + k]
                if unit != entry.units[k] { continue candidates }
            }
            return entry
        }
        return nil
    }

    func contains(_ c: UnsafeBufferPointer<UInt16>, _ start: Int, _ end: Int) -> Bool { lookup(c, start, end) != nil }

    private static func key(_ length: Int, _ first: UInt16, _ last: UInt16) -> UInt32 {
        UInt32(truncatingIfNeeded: length) << 24 | UInt32(first & 0xFFF) << 12 | UInt32(last & 0xFFF)
    }
}

/// The scanning state shared by every language: the text, the cursor, the end of the region being scanned
/// (embedded code such as `<script>` or a markdown fence narrows it), and the tokens found so far.
struct Lexer {
    let c: UnsafeBufferPointer<UInt16>
    var i = 0
    var limit: Int
    var tokens: [SyntaxToken] = []
    /// How deep embedded scans (interpolations, JSX, fences) are nested; bounded so odd input cannot recurse forever.
    var nesting = 0

    init(_ buffer: UnsafeBufferPointer<UInt16>) {
        c = buffer
        limit = buffer.count
        tokens.reserveCapacity(min(buffer.count / 6 + 16, 1 << 20))
    }

    /// The unit at `k`, or 0 outside the region being scanned.
    @inline(__always) func at(_ k: Int) -> UInt16 { k >= 0 && k < limit ? c[k] : 0 }

    /// Records a run. Adjacent runs of the same kind merge; a run that would overlap the previous one is trimmed.
    mutating func emit(_ start: Int, _ end: Int, _ kind: SyntaxKind) {
        var start = start
        if let last = tokens.last {
            if start < last.end { start = last.end }
            guard end > start else { return }
            if last.kind == kind && last.end == start {
                tokens[tokens.count - 1] = SyntaxToken(location: last.location, length: end - last.location, kind: kind)
                return
            }
        }
        guard end > start else { return }
        tokens.append(SyntaxToken(location: start, length: end - start, kind: kind))
    }

    /// Scans a region of the text as another language, then carries on after it.
    mutating func scanEmbedded(_ language: SyntaxLanguage, from start: Int, to end: Int) {
        guard start < end, nesting < 6 else {
            i = max(i, end)
            return
        }
        let savedLimit = limit
        limit = min(end, savedLimit)
        i = start
        nesting += 1
        scan(language)
        nesting -= 1
        limit = savedLimit
        i = end
    }

    mutating func scan(_ language: SyntaxLanguage) {
        switch language {
        case .yaml: scanYAML()
        case .toml: scanINI(toml: true)
        case .ini: scanINI(toml: false)
        case .shell: scanShell()
        case .makefile: scanMakefile()
        case .dockerfile: scanDockerfile()
        case .markdown: scanMarkdown()
        case .css: scanCSS(scss: false)
        case .scss: scanCSS(scss: true)
        case .html: scanMarkup(html: true, cdata: nil)
        case .xml: scanMarkup(html: false, cdata: nil)
        case .twincat: scanMarkup(html: false, cdata: .structuredText)
        case .diff: scanDiff()
        case .hashComments: scanHashComments()
        default:
            if let spec = CodeSpec.of(language) { scanCode(spec) }
        }
    }

    // MARK: Small helpers

    /// The index of the next line break at or after `k`, or the end of the region.
    func lineEnd(from k: Int) -> Int {
        var j = k
        while j < limit, !U.isNewline(c[j]) { j += 1 }
        return j
    }

    /// The first index at or after `k` that is not a space or tab.
    func skipSpaces(from k: Int) -> Int {
        var j = k
        while j < limit, U.isSpace(c[j]) { j += 1 }
        return j
    }

    /// The first index at or after `k` that is not white space, line breaks included.
    func skipWhitespace(from k: Int) -> Int {
        var j = k
        while j < limit, U.isSpace(c[j]) || U.isNewline(c[j]) { j += 1 }
        return j
    }

    func identifierEnd(from k: Int, extra: UInt16 = 0, extra2: UInt16 = 0) -> Int {
        var j = k
        while j < limit {
            let x = c[j]
            guard U.isIdentPart(x) || (extra != 0 && x == extra) || (extra2 != 0 && x == extra2) else { break }
            j += 1
        }
        return j
    }

    func matches(_ word: [UInt16], at k: Int) -> Bool {
        guard k + word.count <= limit else { return false }
        for (offset, unit) in word.enumerated() where c[k + offset] != unit { return false }
        return true
    }

    /// Compares ASCII case-insensitively; `word` must be lower case.
    func matchesIgnoringCase(_ word: [UInt16], at k: Int) -> Bool {
        guard k + word.count <= limit else { return false }
        for (offset, unit) in word.enumerated() where U.lower(c[k + offset]) != unit { return false }
        return true
    }

    /// True when `[start, end)` holds exactly `word` (lower case, compared case-insensitively when asked).
    func word(_ start: Int, _ end: Int, is word: [UInt16], ignoringCase: Bool = false) -> Bool {
        end - start == word.count && (ignoringCase ? matchesIgnoringCase(word, at: start) : matches(word, at: start))
    }

    /// A capitalised name with at least one lower-case letter (`Cart`, `URLSession`), or a single capital (`T`):
    /// the shape of a type in most languages. `MAX_SIZE` and `ID` are not.
    func isTypeName(_ start: Int, _ end: Int) -> Bool {
        guard start < end, U.isUpper(c[start]) else { return false }
        if end - start == 1 { return true }
        for k in (start + 1)..<end where U.isLower(c[k]) { return true }
        return false
    }

    /// Emits a comment from the cursor to the end of the line.
    mutating func lineComment() {
        let end = lineEnd(from: i)
        emit(i, end, .comment)
        i = end
    }

    /// Emits a block comment from the cursor; `nests` follows Swift and Rust, where `/* /* */ */` is one comment.
    mutating func blockComment(open: [UInt16], close: [UInt16], nests: Bool) {
        let start = i
        var depth = 0
        i += open.count
        while i < limit {
            if matches(close, at: i) {
                i += close.count
                if depth == 0 { break }
                depth -= 1
            } else if nests && matches(open, at: i) {
                depth += 1
                i += open.count
            } else {
                i += 1
            }
        }
        emit(start, i, .comment)
    }

    /// Where a backslash escape ends, given the index just after the backslash.
    func escapeEnd(from j: Int) -> Int {
        let x = at(j)
        switch x {
        case 0: return j
        case U.cr: return at(j + 1) == U.nl ? j + 2 : j + 1
        case 117 where at(j + 1) == U.lbrace: // \u{…}
            var k = j + 2
            while k < limit, k < j + 12, c[k] != U.rbrace, !U.isNewline(c[k]) { k += 1 }
            return at(k) == U.rbrace ? k + 1 : j + 1
        case 117, 85, 120: // \uXXXX, \UXXXXXXXX, \xXX
            let most = x == 117 ? 4 : x == 85 ? 8 : 2
            var k = j + 1
            while k < limit, k <= j + most, U.isHexDigit(c[k]) { k += 1 }
            return k
        default:
            if x &- 48 < 8 { // octal
                var k = j + 1
                while k < limit, k < j + 3, c[k] &- 48 < 8 { k += 1 }
                return k
            }
            return (0xD800..<0xDC00).contains(x) ? j + 2 : j + 1
        }
    }
}
