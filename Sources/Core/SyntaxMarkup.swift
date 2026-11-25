import Foundation

private let commentOpen = U.units("<!--"), commentClose = U.units("-->")
private let cdataOpen = U.units("<![CDATA["), cdataClose = U.units("]]>")
private let scriptWord = U.units("script"), styleWord = U.units("style")
private let scriptClose = U.units("</script"), styleClose = U.units("</style")
private let important = U.units("important"), urlWord = U.units("url")

// MARK: JSX

extension Lexer {
    /// A JSX element at `<`. Returns false, consuming nothing, when it is really a type parameter list (`<T,>(x) =>`).
    mutating func jsxElement(_ spec: CodeSpec) -> Bool {
        let start = i
        if at(i + 1) != U.gt {
            let nameEnd = identifierEnd(from: i + 1, extra: U.dot, extra2: U.minus)
            let after = skipSpaces(from: nameEnd)
            if at(after) == U.comma || matches(U.units("extends"), at: after) { return false }
        }
        guard nesting < 24 else { return false }
        nesting += 1
        defer { nesting -= 1 }
        emit(start, start + 1, .tagPunctuation)
        i = start + 1
        if at(i) == U.gt { // a fragment: <>…</>
            emit(i, i + 1, .tagPunctuation)
            i += 1
            jsxChildren(spec)
            return true
        }
        let nameStart = i
        i = identifierEnd(from: i, extra: U.dot, extra2: U.minus)
        emit(nameStart, i, isComponent(nameStart, i) ? .type : .tag)
        while i < limit {
            let x = c[i]
            if U.isSpace(x) || U.isNewline(x) {
                i += 1
            } else if x == U.slash && at(i + 1) == U.gt {
                emit(i, i + 2, .tagPunctuation)
                i += 2
                return true
            } else if x == U.gt {
                emit(i, i + 1, .tagPunctuation)
                i += 1
                jsxChildren(spec)
                return true
            } else if x == U.lbrace {
                jsxExpression(spec)
            } else if U.isIdentStart(x) {
                let attributeStart = i
                i = identifierEnd(from: i, extra: U.minus, extra2: U.colon)
                emit(attributeStart, i, .property)
            } else if x == U.dquote || x == U.squote {
                var k = i + 1
                while k < limit, c[k] != x { k += 1 }
                k = min(k + 1, limit)
                emit(i, k, .string)
                i = k
            } else if x == U.lt {
                return true // broken markup: let the code around it carry on
            } else {
                i += 1
            }
        }
        return true
    }

    /// Text and nested elements up to the matching closing tag. Text is never code: an apostrophe in it opens nothing.
    private mutating func jsxChildren(_ spec: CodeSpec) {
        while i < limit {
            let x = c[i]
            if x == U.lt {
                if at(i + 1) == U.slash {
                    emit(i, i + 2, .tagPunctuation)
                    i += 2
                    let nameStart = i
                    i = identifierEnd(from: i, extra: U.dot, extra2: U.minus)
                    emit(nameStart, i, isComponent(nameStart, i) ? .type : .tag)
                    let close = skipSpaces(from: i)
                    if at(close) == U.gt {
                        emit(close, close + 1, .tagPunctuation)
                        i = close + 1
                    }
                    return
                }
                if U.isIdentStart(at(i + 1)) || at(i + 1) == U.gt, jsxElement(spec) { continue }
                i += 1
            } else if x == U.lbrace {
                jsxExpression(spec)
            } else {
                i += 1
            }
        }
    }

    private mutating func jsxExpression(_ spec: CodeSpec) {
        emit(i, i + 1, .interpolation)
        i += 1
        scanCode(spec, closer: U.rbrace)
        if at(i) == U.rbrace {
            emit(i, i + 1, .interpolation)
            i += 1
        }
    }

    /// `<Cart>` and `<motion.div>` are components; `<div>` is a tag.
    private func isComponent(_ start: Int, _ end: Int) -> Bool {
        guard start < end else { return false }
        if U.isUpper(c[start]) { return true }
        for k in start..<end where c[k] == U.dot { return true }
        return false
    }
}

// MARK: HTML and XML

extension Lexer {
    /// HTML or XML. `<script>` and `<style>` are scanned as JavaScript and CSS; with `cdata`, CDATA sections are
    /// scanned in that language (TwinCAT keeps its Structured Text in them).
    mutating func scanMarkup(html: Bool, cdata: SyntaxLanguage?) {
        while i < limit {
            let before = i
            let x = c[i]
            if x == U.lt {
                if matches(commentOpen, at: i) {
                    let end = find(commentClose, from: i + 4).map { $0 + 3 } ?? limit
                    emit(i, end, .comment)
                    i = end
                } else if matches(cdataOpen, at: i) {
                    cdataSection(cdata)
                } else if at(i + 1) == U.bang || at(i + 1) == U.question {
                    emit(i, i + 2, .tagPunctuation)
                    i += 2
                    let nameEnd = identifierEnd(from: i, extra: U.minus, extra2: U.colon)
                    emit(i, nameEnd, .tag)
                    i = nameEnd
                    markupAttributes()
                } else if at(i + 1) == U.slash {
                    emit(i, i + 2, .tagPunctuation)
                    i += 2
                    let nameEnd = identifierEnd(from: i, extra: U.minus, extra2: U.colon)
                    emit(i, nameEnd, .tag)
                    i = skipWhitespace(from: nameEnd)
                    if at(i) == U.gt {
                        emit(i, i + 1, .tagPunctuation)
                        i += 1
                    }
                } else if U.isIdentStart(at(i + 1)) {
                    emit(i, i + 1, .tagPunctuation)
                    i += 1
                    let nameStart = i
                    i = identifierEnd(from: i, extra: U.minus, extra2: U.colon)
                    let nameEnd = i
                    emit(nameStart, nameEnd, .tag)
                    let selfClosing = markupAttributes()
                    if html && !selfClosing {
                        if word(nameStart, nameEnd, is: scriptWord, ignoringCase: true) {
                            embedUntil(scriptClose, .javascript)
                        } else if word(nameStart, nameEnd, is: styleWord, ignoringCase: true) {
                            embedUntil(styleClose, .css)
                        }
                    }
                } else {
                    i += 1
                }
            } else if x == U.amp {
                var k = i + 1
                if at(k) == U.hash { k += 1 }
                while k < limit, k < i + 32, U.isIdentPart(c[k]) { k += 1 }
                if at(k) == U.semicolon, k > i + 1 {
                    emit(i, k + 1, .constant)
                    i = k + 1
                } else {
                    i += 1
                }
            } else {
                while i < limit, c[i] != U.lt, c[i] != U.amp { i += 1 }
            }
            if i <= before { i = before + 1 }
        }
    }

    /// Attributes up to and including `>`, `/>` or `?>`. Returns true for a self-closing tag.
    @discardableResult
    private mutating func markupAttributes() -> Bool {
        var afterEquals = false
        while i < limit {
            let x = c[i]
            if U.isSpace(x) || U.isNewline(x) {
                i += 1
                continue
            }
            if x == U.gt {
                emit(i, i + 1, .tagPunctuation)
                i += 1
                return false
            }
            if (x == U.slash || x == U.question) && at(i + 1) == U.gt {
                emit(i, i + 2, .tagPunctuation)
                i += 2
                return true
            }
            if x == U.lt { return false } // an unclosed tag: start again from here
            if x == U.eq {
                afterEquals = true
                i += 1
                continue
            }
            if x == U.dquote || x == U.squote {
                var k = i + 1
                while k < limit, c[k] != x { k += 1 }
                k = min(k + 1, limit)
                emit(i, k, .attributeValue)
                i = k
            } else if afterEquals {
                var k = i
                while k < limit, !U.isSpace(c[k]), !U.isNewline(c[k]), c[k] != U.gt { k += 1 }
                emit(i, k, .attributeValue)
                i = k
            } else {
                var k = i
                while k < limit, !U.isSpace(c[k]), !U.isNewline(c[k]), c[k] != U.eq, c[k] != U.gt, c[k] != U.slash || at(k + 1) != U.gt { k += 1 }
                emit(i, max(k, i + 1), .property)
                i = max(k, i + 1)
            }
            afterEquals = false
        }
        return false
    }

    private mutating func cdataSection(_ language: SyntaxLanguage?) {
        let start = i
        let contentStart = i + cdataOpen.count
        let close = find(cdataClose, from: contentStart) ?? limit
        let end = min(close + cdataClose.count, limit)
        guard let language else {
            emit(start, end, .attributeValue)
            i = end
            return
        }
        emit(start, contentStart, .tagPunctuation)
        scanEmbedded(language, from: contentStart, to: close)
        emit(close, end, .tagPunctuation)
        i = end
    }

    private mutating func embedUntil(_ closeTag: [UInt16], _ language: SyntaxLanguage) {
        var k = i
        while k < limit, !(c[k] == U.lt && matchesIgnoringCase(closeTag, at: k)) { k += 1 }
        scanEmbedded(language, from: i, to: k)
    }

    /// The index where `word` next occurs at or after `k`.
    func find(_ word: [UInt16], from k: Int) -> Int? {
        guard let first = word.first else { return nil }
        var j = k
        while j < limit {
            if c[j] == first && matches(word, at: j) { return j }
            j += 1
        }
        return nil
    }
}

// MARK: CSS and SCSS

extension Lexer {
    mutating func scanCSS(scss: Bool) {
        var depth = 0
        while i < limit {
            let before = i
            let x = c[i]
            if U.isSpace(x) || U.isNewline(x) || x == U.semicolon {
                i += 1
            } else if x == U.slash && at(i + 1) == U.star {
                blockComment(open: [U.slash, U.star], close: [U.star, U.slash], nests: false)
            } else if scss && x == U.slash && at(i + 1) == U.slash {
                lineComment()
            } else if x == U.lbrace {
                depth += 1
                i += 1
            } else if x == U.rbrace {
                depth = max(0, depth - 1)
                i += 1
            } else if x == U.at && (U.isIdentStart(at(i + 1)) || at(i + 1) == U.minus) {
                let end = identifierEnd(from: i + 1, extra: U.minus)
                emit(i, end, .keyword)
                i = end
                cssValue(scss: scss, stopAtBrace: true)
            } else if (depth > 0 || (scss && (x == U.dollar || x == U.minus))) && isDeclaration(from: i) {
                cssDeclaration(scss: scss)
            } else {
                cssSelector(scss: scss)
            }
            if i <= before { i = before + 1 }
        }
    }

    /// Inside a block, `color: red;` is a declaration and `&:hover {` a nested rule: whichever of `;`, `}` or `{` comes first decides.
    private func isDeclaration(from k: Int) -> Bool {
        var j = k
        var parens = 0
        while j < limit {
            let x = c[j]
            if x == U.dquote || x == U.squote {
                j += 1
                while j < limit, c[j] != x, !U.isNewline(c[j]) { j += c[j] == U.backslash ? 2 : 1 }
            } else if x == U.lparen {
                parens += 1
            } else if x == U.rparen {
                parens = max(0, parens - 1)
            } else if parens == 0 {
                if x == U.hash && at(j + 1) == U.lbrace { // #{…} interpolation
                    while j < limit, c[j] != U.rbrace { j += 1 }
                } else if x == U.lbrace {
                    return false
                } else if x == U.semicolon || x == U.rbrace {
                    return true
                }
            }
            j += 1
        }
        return true
    }

    private mutating func cssSelector(scss: Bool) {
        while i < limit {
            let x = c[i]
            if x == U.lbrace || x == U.rbrace || x == U.semicolon { return }
            let next = at(i + 1)
            if U.isSpace(x) || U.isNewline(x) {
                i += 1
            } else if x == U.slash && next == U.star {
                blockComment(open: [U.slash, U.star], close: [U.star, U.slash], nests: false)
            } else if x == U.hash && next == U.lbrace {
                while i < limit, c[i] != U.rbrace { i += 1 }
                i += 1
            } else if (x == U.dot || x == U.hash || x == U.percent) && (U.isIdentStart(next) || next == U.minus) {
                let end = identifierEnd(from: i + 1, extra: U.minus)
                emit(i, end, .selector)
                i = end
            } else if x == U.colon {
                var k = i + 1
                if at(k) == U.colon { k += 1 }
                let end = identifierEnd(from: k, extra: U.minus)
                emit(i, end, .selector)
                i = max(end, i + 1)
            } else if x == U.amp {
                emit(i, i + 1, .selector)
                i += 1
            } else if x == U.lbracket {
                i += 1
                let nameStart = skipSpaces(from: i)
                let nameEnd = identifierEnd(from: nameStart, extra: U.minus)
                emit(nameStart, nameEnd, .property)
                i = nameEnd
                while i < limit, c[i] != U.rbracket, !U.isNewline(c[i]) {
                    if c[i] == U.dquote || c[i] == U.squote { cssString() } else { i += 1 }
                }
            } else if x == U.dquote || x == U.squote {
                cssString()
            } else if U.isIdentStart(x) || (x == U.minus && U.isIdentStart(next)) {
                let end = identifierEnd(from: i, extra: U.minus)
                emit(i, end, .selector)
                i = end
            } else {
                i += 1
            }
        }
    }

    private mutating func cssDeclaration(scss: Bool) {
        let start = i
        if c[i] == U.dollar {
            let end = identifierEnd(from: i + 1, extra: U.minus)
            emit(start, end, .variable)
            i = end
        } else {
            var end = i
            while end < limit, U.isIdentPart(c[end]) || c[end] == U.minus || c[end] == U.star { end += 1 }
            emit(start, end, .property)
            i = max(end, i + 1)
        }
        i = skipSpaces(from: i)
        if at(i) == U.colon { i += 1 }
        cssValue(scss: scss, stopAtBrace: false)
    }

    /// A property value or an at-rule prelude, up to `;` or `}` (or `{`) outside brackets.
    private mutating func cssValue(scss: Bool, stopAtBrace: Bool) {
        var parens = 0
        while i < limit {
            let x = c[i]
            let next = at(i + 1)
            if parens == 0 && (x == U.semicolon || x == U.rbrace || x == U.lbrace) { return }
            if U.isSpace(x) || U.isNewline(x) || x == U.comma {
                i += 1
            } else if x == U.slash && next == U.star {
                blockComment(open: [U.slash, U.star], close: [U.star, U.slash], nests: false)
            } else if scss && x == U.slash && next == U.slash {
                lineComment()
            } else if x == U.dquote || x == U.squote {
                cssString()
            } else if x == U.hash && next == U.lbrace {
                while i < limit, c[i] != U.rbrace { i += 1 }
                i += 1
            } else if x == U.hash && U.isHexDigit(next) {
                let end = identifierEnd(from: i + 1)
                emit(i, end, .value)
                i = end
            } else if U.isDigit(x) || (x == U.dot && U.isDigit(next)) || ((x == U.minus || x == U.plus) && (U.isDigit(next) || (next == U.dot && U.isDigit(at(i + 2))))) {
                var end = i + 1
                while end < limit, U.isDigit(c[end]) || c[end] == U.dot { end += 1 }
                while end < limit, U.isLetter(c[end]) || c[end] == U.percent { end += 1 }
                emit(i, end, .number)
                i = end
            } else if x == U.bang && matchesIgnoringCase(important, at: skipSpaces(from: i + 1)) {
                let end = skipSpaces(from: i + 1) + important.count
                emit(i, end, .storage)
                i = end
            } else if x == U.dollar && U.isIdentStart(next) {
                let end = identifierEnd(from: i + 1, extra: U.minus)
                emit(i, end, .variable)
                i = end
            } else if x == U.minus && next == U.minus {
                let end = identifierEnd(from: i + 2, extra: U.minus)
                emit(i, end, .property)
                i = end
            } else if U.isIdentStart(x) || (x == U.minus && U.isIdentStart(next)) {
                let end = identifierEnd(from: i, extra: U.minus)
                if at(end) == U.lparen {
                    emit(i, end, .function)
                    let isURL = word(i, end, is: urlWord, ignoringCase: true)
                    i = end + 1
                    parens += 1
                    let content = skipSpaces(from: i)
                    if isURL && at(content) != U.dquote && at(content) != U.squote {
                        var close = content
                        while close < limit, c[close] != U.rparen, !U.isNewline(c[close]) { close += 1 }
                        emit(content, close, .string)
                        i = close
                    }
                } else {
                    emit(i, end, stopAtBrace && at(skipSpaces(from: end)) == U.colon ? .property : .value)
                    i = end
                }
            } else if x == U.lparen {
                parens += 1
                i += 1
            } else if x == U.rparen {
                parens = max(0, parens - 1)
                i += 1
            } else {
                i += 1
            }
        }
    }

    private mutating func cssString() {
        let quote = c[i]
        var k = i + 1
        while k < limit, c[k] != quote, !U.isNewline(c[k]) { k += c[k] == U.backslash ? 2 : 1 }
        k = min(k + 1, limit)
        emit(i, k, .string)
        i = k
    }
}

// MARK: Markdown

extension Lexer {
    /// Markdown source: headings, list and quote markers, emphasis, inline code and link text. Fenced code with a
    /// language is coloured in that language, and front matter as YAML.
    mutating func scanMarkdown() {
        if matches(U.units("---"), at: i) && U.isNewline(at(i + 3)) {
            var k = nextLine(i + 3)
            while k < limit {
                let end = lineEnd(from: k)
                if end - k == 3 && matches(U.units("---"), at: k) {
                    scanEmbedded(.yaml, from: nextLine(i + 3), to: k)
                    i = nextLine(end)
                    break
                }
                k = nextLine(end)
            }
        }
        while i < limit {
            let lineStart = i
            let end = lineEnd(from: i)
            let p = skipSpaces(from: i)
            let indent = p - lineStart
            let x = at(p)
            if indent <= 3 && (x == U.backtick || x == U.tilde) && at(p + 1) == x && at(p + 2) == x {
                fencedCode(fenceStart: p, lineEnd: end)
                continue
            }
            if indent <= 3 && x == U.hash {
                var k = p
                while at(k) == U.hash && k - p < 7 { k += 1 }
                if k - p <= 6 && (U.isSpace(at(k)) || k == end) {
                    emit(p, end, .heading)
                    i = nextLine(end)
                    continue
                }
            }
            var k = p
            while at(k) == U.gt { // quotes, possibly nested
                emit(k, k + 1, .listMarker)
                k = skipSpaces(from: k + 1)
            }
            if (at(k) == U.minus || at(k) == U.star || at(k) == U.plus) && U.isSpace(at(k + 1)) && !isRule(k, end) {
                emit(k, k + 1, .listMarker)
                k += 2
            } else if U.isDigit(at(k)) {
                var d = k
                while U.isDigit(at(d)) && d - k < 9 { d += 1 }
                if (at(d) == U.dot || at(d) == U.rparen) && U.isSpace(at(d + 1)) {
                    emit(k, d + 1, .listMarker)
                    k = d + 2
                }
            }
            markdownInline(from: k, to: end)
            i = nextLine(end)
        }
    }

    private func isRule(_ k: Int, _ end: Int) -> Bool {
        var count = 0
        for j in k..<end where !U.isSpace(c[j]) {
            guard c[j] == c[k] else { return false }
            count += 1
        }
        return count >= 3
    }

    private mutating func fencedCode(fenceStart p: Int, lineEnd end: Int) {
        let fence = c[p]
        var length = 0
        while at(p + length) == fence { length += 1 }
        var infoStart = p + length
        infoStart = skipSpaces(from: infoStart)
        let info = String(decoding: UnsafeBufferPointer(rebasing: c[infoStart..<max(infoStart, end)]), as: UTF16.self)
        let contentStart = nextLine(end)
        var k = contentStart
        var close = limit, after = limit
        while k < limit {
            let lineEnd = lineEnd(from: k)
            let q = skipSpaces(from: k)
            var run = 0
            while at(q + run) == fence { run += 1 }
            if q - k <= 3 && run >= length && skipSpaces(from: q + run) == lineEnd {
                close = k
                after = nextLine(lineEnd)
                break
            }
            k = nextLine(lineEnd)
        }
        if let language = SyntaxLanguage.fromFence(info), language != .markdown {
            scanEmbedded(language, from: contentStart, to: close)
        }
        i = after
    }

    private mutating func markdownInline(from start: Int, to end: Int) {
        var k = start
        while k < end {
            let x = c[k]
            if x == U.backslash {
                k += 2
            } else if x == U.backtick {
                var run = 0
                while at(k + run) == U.backtick { run += 1 }
                var j = k + run
                var close = -1
                while j < end {
                    if c[j] == U.backtick {
                        var other = 0
                        while j + other < end && c[j + other] == U.backtick { other += 1 }
                        if other == run {
                            close = j
                            break
                        }
                        j += other
                    } else {
                        j += 1
                    }
                }
                if close >= 0 {
                    emit(k, close + run, .string)
                    k = close + run
                } else {
                    k += run
                }
            } else if x == U.star || x == U.underscore {
                var run = 0
                while k + run < end && c[k + run] == x && run < 3 { run += 1 }
                let opens = k + run < end && !U.isSpace(c[k + run]) && (x == U.star || !U.isIdentPart(at(k - 1)) || k == start)
                if opens, let close = emphasisClose(x, run: run, from: k + run, to: end) {
                    emit(k, close + run, run >= 2 ? .strong : .emphasis)
                    k = close + run
                } else {
                    k += run
                }
            } else if x == U.lbracket || (x == U.bang && at(k + 1) == U.lbracket) {
                let open = x == U.bang ? k + 1 : k
                var j = open + 1
                while j < end, c[j] != U.rbracket { j += 1 }
                if j < end, at(j + 1) == U.lparen {
                    var close = j + 2
                    while close < end, c[close] != U.rparen { close += 1 }
                    emit(open + 1, j, .string)
                    k = min(close + 1, end)
                } else {
                    k += 1
                }
            } else {
                k += 1
            }
        }
    }

    private func emphasisClose(_ marker: UInt16, run: Int, from start: Int, to end: Int) -> Int? {
        var j = start + 1
        while j + run <= end {
            if c[j] == marker {
                var other = 0
                while j + other < end && c[j + other] == marker { other += 1 }
                if other == run && !U.isSpace(c[j - 1]) && (marker == U.star || !U.isIdentPart(at(j + run))) { return j }
                j += max(other, 1)
            } else if c[j] == U.backtick {
                return nil // keep inline code whole
            } else {
                j += 1
            }
        }
        return nil
    }

    /// The start of the line after the break at `end`.
    func nextLine(_ end: Int) -> Int {
        guard end < limit else { return limit }
        return c[end] == U.cr && at(end + 1) == U.nl ? end + 2 : end + 1
    }
}

// MARK: Diffs and comment-only files

extension Lexer {
    /// A unified diff: added lines like VS Code's `markup.inserted`, removed ones like `markup.deleted`.
    mutating func scanDiff() {
        while i < limit {
            let end = lineEnd(from: i)
            let x = at(i)
            let header = matches(U.units("+++"), at: i) || matches(U.units("---"), at: i) || matches(U.units("diff "), at: i)
                || matches(U.units("index "), at: i)
            if header {
                emit(i, end, .storage)
            } else if x == U.plus {
                emit(i, end, .number)
            } else if x == U.minus {
                emit(i, end, .string)
            } else if x == U.at && at(i + 1) == U.at {
                emit(i, end, .comment)
            }
            i = nextLine(end)
        }
    }

    mutating func scanHashComments() {
        while i < limit {
            let end = lineEnd(from: i)
            let p = skipSpaces(from: i)
            if at(p) == U.hash { emit(p, end, .comment) }
            i = nextLine(end)
        }
    }
}
