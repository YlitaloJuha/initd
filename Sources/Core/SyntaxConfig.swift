import Foundation

// MARK: YAML

extension Lexer {
    /// YAML: keys like VS Code's `entity.name.tag.yaml`, plain values like `string.unquoted`, block scalars as text.
    mutating func scanYAML() {
        var blockIndent = -1 // inside a `|` or `>` block: lines indented deeper than this are text
        while i < limit {
            let lineStart = i
            let end = lineEnd(from: i)
            let p = skipSpaces(from: i)
            let indent = p - lineStart
            if blockIndent >= 0 {
                if p == end {
                    i = nextLine(end)
                    continue
                }
                if indent > blockIndent {
                    emit(p, end, .attributeValue)
                    i = nextLine(end)
                    continue
                }
                blockIndent = -1
            }
            yamlLine(lineStart: lineStart, from: p, to: end, indent: indent, blockIndent: &blockIndent)
            i = nextLine(end)
        }
    }

    private mutating func yamlLine(lineStart: Int, from start: Int, to end: Int, indent: Int, blockIndent: inout Int) {
        var k = start
        guard k < end else { return }
        if c[k] == U.hash {
            emit(k, end, .comment)
            return
        }
        if k == lineStart && (matches(U.units("---"), at: k) || matches(U.units("..."), at: k)) && (k + 3 == end || U.isSpace(at(k + 3))) {
            yamlValue(from: k + 3, to: end, indent: indent, blockIndent: &blockIndent)
            return
        }
        if c[k] == U.percent {
            emit(k, end, .keyword)
            return
        }
        while k < end && c[k] == U.minus && (k + 1 == end || U.isSpace(c[k + 1])) { // sequence items
            k = skipSpaces(from: k + 1)
        }
        if k < end && c[k] == U.question && U.isSpace(at(k + 1)) { k = skipSpaces(from: k + 1) }
        if let colon = yamlKeyColon(from: k, to: end) {
            var keyEnd = colon
            while keyEnd > k && U.isSpace(c[keyEnd - 1]) { keyEnd -= 1 }
            emit(k, keyEnd, .tag)
            k = colon + 1
        }
        yamlValue(from: k, to: end, indent: indent, blockIndent: &blockIndent)
    }

    /// The colon that ends a mapping key starting at `k`, if this is a key.
    private func yamlKeyColon(from k: Int, to end: Int) -> Int? {
        guard k < end else { return nil }
        let first = c[k]
        if first == U.dquote || first == U.squote {
            var j = k + 1
            while j < end, c[j] != first { j += (first == U.dquote && c[j] == U.backslash) ? 2 : 1 }
            j = skipSpaces(from: j + 1)
            return j < end && c[j] == U.colon && (j + 1 == end || U.isSpace(c[j + 1])) ? j : nil
        }
        if [U.lbracket, U.lbrace, U.amp, U.star, U.bang, U.pipe, U.gt, U.percent, U.at, U.backtick, U.hash].contains(first) { return nil }
        var j = k
        while j < end {
            let x = c[j]
            if x == U.colon && (j + 1 == end || U.isSpace(c[j + 1])) { return j }
            if x == U.hash && j > k && U.isSpace(c[j - 1]) { return nil }
            j += 1
        }
        return nil
    }

    private mutating func yamlValue(from start: Int, to end: Int, indent: Int, blockIndent: inout Int) {
        var k = skipSpaces(from: start)
        while k < end {
            let x = c[k]
            if x == U.hash && (k == start || U.isSpace(c[k - 1])) {
                emit(k, end, .comment)
                return
            }
            if x == U.amp || x == U.star || x == U.bang {
                var j = k + 1
                while j < end, !U.isSpace(c[j]) { j += 1 }
                emit(k, j, x == U.bang ? .storage : .keyword)
                k = skipSpaces(from: j)
                continue
            }
            if (x == U.pipe || x == U.gt) && yamlBlockIndicator(from: k + 1, to: end) {
                var j = k + 1
                while j < end, c[j] == U.plus || c[j] == U.minus || U.isDigit(c[j]) { j += 1 }
                emit(k, j, .keyword)
                blockIndent = indent
                k = skipSpaces(from: j)
                continue
            }
            if x == U.dquote || x == U.squote {
                k = yamlQuoted(from: k, to: end)
                k = skipSpaces(from: k)
                continue
            }
            if x == U.lbracket || x == U.lbrace {
                yamlFlow(from: k, to: end)
                return
            }
            var j = k
            while j < end, !(c[j] == U.hash && U.isSpace(c[j - 1])) { j += 1 }
            var valueEnd = j
            while valueEnd > k && U.isSpace(c[valueEnd - 1]) { valueEnd -= 1 }
            emit(k, valueEnd, yamlScalarKind(k, valueEnd))
            k = j
        }
    }

    private func yamlBlockIndicator(from k: Int, to end: Int) -> Bool {
        var j = k
        while j < end, c[j] == U.plus || c[j] == U.minus || U.isDigit(c[j]) { j += 1 }
        j = skipSpaces(from: j)
        return j == end || c[j] == U.hash
    }

    private mutating func yamlQuoted(from k: Int, to end: Int) -> Int {
        let quote = c[k]
        var j = k + 1
        var segment = k
        while j < end {
            if c[j] == quote {
                if quote == U.squote && at(j + 1) == U.squote {
                    j += 2
                    continue
                }
                j += 1
                break
            }
            if quote == U.dquote && c[j] == U.backslash {
                emit(segment, j, .string)
                let escape = min(escapeEnd(from: j + 1), end)
                emit(j, escape, .escape)
                j = max(escape, j + 1)
                segment = j
                continue
            }
            j += 1
        }
        emit(segment, j, .string)
        return j
    }

    /// `[a, b]` and `{key: value}` on one line.
    private mutating func yamlFlow(from start: Int, to end: Int) {
        var k = start
        while k < end {
            let x = c[k]
            if U.isSpace(x) || x == U.comma || x == U.lbracket || x == U.rbracket || x == U.lbrace || x == U.rbrace {
                k += 1
            } else if x == U.hash && U.isSpace(at(k - 1)) {
                emit(k, end, .comment)
                return
            } else if x == U.dquote || x == U.squote {
                let close = yamlQuoted(from: k, to: end)
                k = close
            } else {
                var j = k
                while j < end, ![U.comma, U.lbracket, U.rbracket, U.lbrace, U.rbrace].contains(c[j]), !(c[j] == U.colon && (j + 1 == end || U.isSpace(c[j + 1]) || c[j + 1] == U.comma)) { j += 1 }
                var valueEnd = j
                while valueEnd > k && U.isSpace(c[valueEnd - 1]) { valueEnd -= 1 }
                emit(k, valueEnd, at(j) == U.colon ? .tag : yamlScalarKind(k, valueEnd))
                k = at(j) == U.colon ? j + 1 : max(j, k + 1)
            }
        }
    }

    /// Booleans and null, numbers, or text.
    private func yamlScalarKind(_ start: Int, _ end: Int) -> SyntaxKind {
        guard start < end else { return .attributeValue }
        let length = end - start
        if length == 1 && c[start] == U.tilde { return .constant }
        for word in Self.yamlConstants where word.count == length && matchesIgnoringCase(word, at: start) { return .constant }
        var j = start
        if c[j] == U.minus || c[j] == U.plus { j += 1 }
        if j < end && c[j] == U.dot && (matchesIgnoringCase(U.units("inf"), at: j + 1) || matchesIgnoringCase(U.units("nan"), at: j + 1)) && j + 4 == end {
            return .number
        }
        guard j < end, U.isDigit(c[j]) || (c[j] == U.dot && j + 1 < end && U.isDigit(c[j + 1])) else { return .attributeValue }
        if c[j] == 48 && j + 1 < end && (c[j + 1] == 120 || c[j + 1] == 111) { // 0x, 0o
            for k in (j + 2)..<end where !U.isHexDigit(c[k]) { return .attributeValue }
            return .number
        }
        var sawExponent = false
        while j < end {
            let x = c[j]
            if U.isDigit(x) || x == U.dot || x == U.underscore {
                j += 1
            } else if (x == 101 || x == 69) && !sawExponent {
                sawExponent = true
                j += 1
                if j < end && (c[j] == U.plus || c[j] == U.minus) { j += 1 }
            } else {
                return .attributeValue
            }
        }
        return .number
    }

    private static let yamlConstants = ["true", "false", "null"].map(U.units)
}

// MARK: TOML, INI and .env

extension Lexer {
    mutating func scanINI(toml: Bool) {
        while i < limit {
            let end = lineEnd(from: i)
            let p = skipSpaces(from: i)
            let x = at(p)
            i = p
            if p >= end {
                // blank line
            } else if x == U.hash || (!toml && x == U.semicolon) {
                emit(p, end, .comment)
                i = end
            } else if x == U.lbracket {
                var close = p + 1
                while close < end, c[close] != U.rbracket { close += 1 }
                while close < end, c[close] == U.rbracket { close += 1 }
                emit(p, close, .tag)
                i = close
                iniValues(toml: toml)
            } else if let separator = iniSeparator(from: p, to: end, toml: toml) {
                var keyEnd = separator
                while keyEnd > p && U.isSpace(c[keyEnd - 1]) { keyEnd -= 1 }
                var keyStart = p
                if matches(U.units("export "), at: p) { // .env files
                    emit(p, p + 6, .storage)
                    keyStart = skipSpaces(from: p + 6)
                }
                emit(keyStart, keyEnd, .key)
                i = separator + 1
                iniValues(toml: toml)
            } else {
                iniValues(toml: toml)
            }
            i = nextLine(lineEnd(from: i))
        }
    }

    private func iniSeparator(from k: Int, to end: Int, toml: Bool) -> Int? {
        var j = k
        while j < end {
            let x = c[j]
            if x == U.eq || (!toml && x == U.colon) { return j }
            if x == U.dquote || x == U.squote || x == U.lbracket || x == U.lbrace || (toml && x == U.hash) { return toml && (x == U.dquote || x == U.squote) ? quotedKeySeparator(from: j, to: end) : nil }
            j += 1
        }
        return nil
    }

    /// TOML allows quoted keys: `"a.b" = 1`.
    private func quotedKeySeparator(from k: Int, to end: Int) -> Int? {
        let quote = c[k]
        var j = k + 1
        while j < end, c[j] != quote { j += 1 }
        j = skipSpaces(from: j + 1)
        return j < end && c[j] == U.eq ? j : nil
    }

    /// Values to the end of the line; TOML's triple-quoted strings may carry on over several lines.
    private mutating func iniValues(toml: Bool) {
        while i < limit {
            let x = c[i]
            if U.isNewline(x) { return }
            if U.isSpace(x) || x == U.comma || x == U.lbracket || x == U.rbracket || x == U.lbrace || x == U.rbrace || x == U.eq {
                i += 1
            } else if x == U.hash || (!toml && x == U.semicolon && U.isSpace(at(i - 1))) {
                lineComment()
            } else if x == U.dquote || x == U.squote {
                let triple = toml && at(i + 1) == x && at(i + 2) == x
                let start = i
                var j = i + (triple ? 3 : 1)
                while j < limit {
                    if !triple && U.isNewline(c[j]) { break }
                    if c[j] == U.backslash && x == U.dquote {
                        j += 2
                        continue
                    }
                    if c[j] == x && (!triple || (at(j + 1) == x && at(j + 2) == x)) {
                        j += triple ? 3 : 1
                        break
                    }
                    j += 1
                }
                emit(start, min(j, limit), .string)
                i = min(j, limit)
            } else {
                var j = i
                while j < limit, !U.isSpace(c[j]), !U.isNewline(c[j]), c[j] != U.comma, c[j] != U.rbracket, c[j] != U.rbrace, !(toml && c[j] == U.hash) { j += 1 }
                let kind = iniScalarKind(i, j, toml: toml)
                if let kind { emit(i, j, kind) }
                i = max(j, i + 1)
            }
        }
    }

    private func iniScalarKind(_ start: Int, _ end: Int, toml: Bool) -> SyntaxKind? {
        if word(start, end, is: U.units("true"), ignoringCase: !toml) || word(start, end, is: U.units("false"), ignoringCase: !toml) { return .constant }
        var j = start
        if c[j] == U.minus || c[j] == U.plus { j += 1 }
        guard j < end, U.isDigit(c[j]) else { return toml && j < end && U.isLetter(c[j]) ? nil : nil }
        for k in j..<end where !(U.isHexDigit(c[k]) || [U.dot, U.underscore, U.minus, U.plus, U.colon, 120, 111, 84, 90].contains(c[k])) { return nil }
        return .number
    }
}

// MARK: Shell

/// Shell words that are not commands.
private let shellWords: WordTable = {
    var table = WordTable()
    table.add(.keyword, "if then else elif fi for while until do done case esac in select time coproc")
    table.add(.storage, "function export local declare readonly typeset unset alias")
    return table
}()

private struct ShellState {
    /// The next word names a command.
    var command = true
    /// After `for` or `select`: the loop variable, then `in`.
    var loopName = false, loopIn = false
    var caseDepth = 0
    /// After `export`, `local` …: `NAME=value` names a variable.
    var declaring = false
    var functionName = false
}

extension Lexer {
    /// sh, bash and zsh, the way VS Code's shell grammar colours them: commands like functions, options like
    /// constants, bare arguments like strings, `$variables` like variables.
    mutating func scanShell(closer: UInt16 = 0, lineOnly: Bool = false) {
        var state = ShellState()
        var heredocs: [(delimiter: [UInt16], stripTabs: Bool)] = []
        var depth = 0
        let regionStart = i
        while i < limit {
            let before = i
            let x = c[i]
            if U.isNewline(x) {
                if lineOnly { return }
                i = nextLine(i)
                if !heredocs.isEmpty {
                    heredocBodies(heredocs)
                    heredocs.removeAll()
                }
                state.command = true
                state.declaring = false
                continue
            }
            if U.isSpace(x) {
                i += 1
                continue
            }
            if closer != 0 && x == closer {
                if closer == U.backtick || depth == 0 { return }
                depth -= 1
            }
            switch x {
            case U.hash where i == regionStart || U.isSpace(at(i - 1)) || U.isNewline(at(i - 1)) || [U.semicolon, U.pipe, U.amp, U.lparen].contains(at(i - 1)):
                lineComment()
            case U.backslash:
                i = U.isNewline(at(i + 1)) ? nextLine(i + 1) : min(i + 2, limit)
            case U.dquote:
                shellDoubleQuoted()
                state.command = false
            case U.squote:
                shellSingleQuoted(escapes: false)
                state.command = false
            case U.dollar:
                shellDollar()
                state.command = false
            case U.backtick:
                i += 1
                shellNested(closer: U.backtick)
                state.command = false
            case U.semicolon, U.pipe, U.amp, U.bang:
                i += 1
                state.command = true
                state.declaring = false
            case U.lparen:
                if closer == U.rparen { depth += 1 }
                i += 1
                state.command = true
            case U.rparen:
                i += 1
                state.command = true
            case U.lt where at(i + 1) == U.lt && at(i + 2) != U.lt:
                if let heredoc = heredocStart() { heredocs.append(heredoc) }
            case U.lt, U.gt:
                i += 1
                while i < limit, [U.lt, U.gt, U.amp, U.pipe].contains(c[i]) { i += 1 }
                state.command = false
            case U.lbrace where U.isSpace(at(i + 1)) || U.isNewline(at(i + 1)) || at(i + 1) == 0:
                i += 1
                state.command = true
            case U.rbrace:
                i += 1
            default:
                shellWord(&state)
            }
            if i <= before { i = before + 1 }
        }
    }

    private mutating func shellWord(_ s: inout ShellState) {
        let start = i
        while i < limit {
            let y = c[i]
            if U.isSpace(y) || U.isNewline(y) || [U.semicolon, U.pipe, U.amp, U.lparen, U.rparen, U.lt, U.gt, U.dquote, U.squote, U.backtick, U.dollar, U.backslash].contains(y) { break }
            i += 1
        }
        let end = i
        guard end > start else { return }
        let next = at(end)
        let glued = next == U.dquote || next == U.squote || next == U.dollar // `--name="$x"` is one argument

        if s.command {
            if let word = shellWords.lookup(c, start, end) {
                emit(start, end, word.kind)
                let text = word.units
                if text == U.units("for") || text == U.units("select") {
                    s.loopName = true
                    s.command = false
                } else if text == U.units("case") {
                    s.caseDepth += 1
                    s.command = false
                } else if text == U.units("esac") {
                    s.caseDepth = max(0, s.caseDepth - 1)
                } else if text == U.units("function") {
                    s.functionName = true
                    s.command = false
                } else if word.kind == .storage {
                    s.declaring = true
                    s.command = false
                }
                return
            }
            if let equals = shellAssignment(start, end) {
                emit(start, equals, .variable)
                if !glued { emit(equals + 1, end, .string) }
                return
            }
            if (end - start <= 2) && (c[start] == U.lbracket || c[start] == U.rbracket) { // [ and [[
                s.command = false
                return
            }
            if s.caseDepth > 0 && (next == U.rparen || next == U.pipe) { return } // a case pattern
            let k = skipSpaces(from: end)
            if at(k) == U.lparen && at(skipSpaces(from: k + 1)) == U.rparen { // name() { … }
                emit(start, end, .function)
                return
            }
            emit(start, end, .function)
            s.command = false
            return
        }
        if s.functionName {
            s.functionName = false
            emit(start, end, .function)
            return
        }
        if s.loopName {
            s.loopName = false
            s.loopIn = true
            return
        }
        let isIn = end - start == 2 && c[start] == 105 && c[start + 1] == 110
        if isIn && (s.loopIn || s.caseDepth > 0) {
            s.loopIn = false
            emit(start, end, .keyword)
            s.command = s.caseDepth > 0
            return
        }
        if s.declaring, let equals = shellAssignment(start, end) {
            emit(start, equals, .variable)
            return
        }
        if c[start] == U.rbracket && end - start <= 2 { return }
        if c[start] == U.minus && end - start > 1 && (U.isLetter(c[start + 1]) || c[start + 1] == U.minus) {
            emit(start, end, .constant)
            return
        }
        var digits = true
        for k in start..<end where !U.isDigit(c[k]) { digits = false }
        emit(start, end, digits ? .number : .string)
    }

    /// `NAME=value`, `NAME+=value`, `NAME[2]=value`: the index of `=`.
    private func shellAssignment(_ start: Int, _ end: Int) -> Int? {
        guard U.isIdentStart(c[start]) else { return nil }
        var j = identifierEnd(from: start)
        if j < end && c[j] == U.lbracket {
            while j < end, c[j] != U.rbracket { j += 1 }
            j += 1
        }
        if j < end && c[j] == U.plus { j += 1 }
        return j < limit && c[j] == U.eq ? j : nil
    }

    private mutating func shellDoubleQuoted() {
        let start = i
        i += 1
        var segment = start
        while i < limit {
            let x = c[i]
            if x == U.dquote {
                i += 1
                break
            }
            if x == U.backslash {
                let next = at(i + 1)
                if [U.dollar, U.backtick, U.dquote, U.backslash].contains(next) || U.isNewline(next) {
                    emit(segment, i, .string)
                    emit(i, i + 2, .escape)
                    segment = i + 2
                }
                i += 2
                continue
            }
            if x == U.dollar && (U.isIdentStart(at(i + 1)) || U.isDigit(at(i + 1)) || [U.lbrace, U.lparen, U.at, U.star, U.hash, U.question, U.bang, U.dollar, U.minus].contains(at(i + 1))) {
                emit(segment, i, .string)
                shellDollar()
                segment = i
                continue
            }
            if x == U.backtick {
                emit(segment, i, .string)
                i += 1
                shellNested(closer: U.backtick)
                segment = i
                continue
            }
            i += 1
        }
        emit(segment, min(i, limit), .string)
    }

    private mutating func shellSingleQuoted(escapes: Bool) {
        let start = i
        i += 1
        var segment = start
        while i < limit {
            if c[i] == U.squote {
                i += 1
                break
            }
            if escapes && c[i] == U.backslash {
                emit(segment, i, .string)
                let end = escapeEnd(from: i + 1)
                emit(i, end, .escape)
                i = end
                segment = i
                continue
            }
            i += 1
        }
        emit(segment, min(i, limit), .string)
    }

    private mutating func shellDollar() {
        let start = i
        let next = at(i + 1)
        if next == U.lparen {
            if at(i + 2) == U.lparen { // $(( arithmetic ))
                var j = i + 3
                var depth = 0
                while j < limit {
                    if c[j] == U.lparen { depth += 1 } else if c[j] == U.rparen {
                        if depth == 0 && at(j + 1) == U.rparen { break }
                        depth -= 1
                    } else if U.isDigit(c[j]) && !U.isIdentPart(at(j - 1)) {
                        var k = j
                        while k < limit, U.isIdentPart(c[k]) { k += 1 }
                        emit(j, k, .number)
                        j = k
                        continue
                    } else if c[j] == U.dollar {
                        i = j
                        shellDollar()
                        j = i
                        continue
                    }
                    j += 1
                }
                i = min(j + 2, limit)
                return
            }
            i += 2
            shellNested(closer: U.rparen)
        } else if next == U.lbrace {
            var j = i + 2
            var depth = 0
            while j < limit {
                if c[j] == U.lbrace { depth += 1 } else if c[j] == U.rbrace {
                    if depth == 0 { break }
                    depth -= 1
                }
                j += 1
            }
            emit(start, min(j + 1, limit), .variable)
            i = min(j + 1, limit)
        } else if U.isIdentStart(next) {
            let end = identifierEnd(from: i + 1)
            emit(start, end, .variable)
            i = end
        } else if U.isDigit(next) || [U.at, U.star, U.hash, U.question, U.bang, U.dollar, U.minus].contains(next) {
            emit(start, start + 2, .variable)
            i = start + 2
        } else if next == U.squote {
            i += 1
            shellSingleQuoted(escapes: true)
        } else if next == U.dquote {
            i += 1
            shellDoubleQuoted()
        } else {
            i += 1
        }
    }

    /// `$( … )` or `` ` … ` ``: a command line inside a command line.
    private mutating func shellNested(closer: UInt16) {
        if nesting < 8 {
            nesting += 1
            scanShell(closer: closer)
            nesting -= 1
        } else {
            while i < limit, c[i] != closer { i += 1 }
        }
        if at(i) == closer { i += 1 }
    }

    private mutating func heredocStart() -> (delimiter: [UInt16], stripTabs: Bool)? {
        let start = i
        var k = i + 2
        var strip = false
        if at(k) == U.minus {
            strip = true
            k += 1
        }
        k = skipSpaces(from: k)
        var quote: UInt16 = 0
        if at(k) == U.squote || at(k) == U.dquote {
            quote = at(k)
            k += 1
        }
        let wordStart = k
        while k < limit, quote != 0 ? c[k] != quote && !U.isNewline(c[k]) : (U.isIdentPart(c[k]) || c[k] == U.minus || c[k] == U.dot) { k += 1 }
        let delimiter = Array(c[wordStart..<k])
        if quote != 0 && at(k) == quote { k += 1 }
        guard !delimiter.isEmpty else {
            i += 2
            return nil
        }
        emit(start, k, .string)
        i = k
        return (delimiter, strip)
    }

    /// Here-document bodies start on the line after their command; each runs to the line holding its delimiter.
    private mutating func heredocBodies(_ heredocs: [(delimiter: [UInt16], stripTabs: Bool)]) {
        for heredoc in heredocs {
            let bodyStart = i
            while i < limit {
                let end = lineEnd(from: i)
                var p = i
                if heredoc.stripTabs { while p < end, c[p] == U.tab { p += 1 } }
                if end - p == heredoc.delimiter.count && matches(heredoc.delimiter, at: p) {
                    emit(bodyStart, end, .string)
                    i = nextLine(end)
                    break
                }
                i = nextLine(end)
                if i >= limit { emit(bodyStart, limit, .string) }
            }
        }
    }
}

// MARK: Makefile

private let makeDirectives: WordTable = {
    var table = WordTable()
    table.add(.keyword, "ifeq ifneq ifdef ifndef else endif include -include sinclude define endef export unexport override private vpath undefine")
    return table
}()

private let makeFunctions: WordTable = {
    var table = WordTable()
    table.add(.function, """
        shell wildcard patsubst subst strip findstring filter filter-out sort word words wordlist firstword lastword dir notdir suffix \
        basename addsuffix addprefix join realpath abspath if or and foreach file call value eval origin flavor error warning info let intcmp
        """)
    return table
}()

extension Lexer {
    mutating func scanMakefile() {
        var inDefine = false
        while i < limit {
            let end = lineEnd(from: i)
            if at(i) == U.tab && !inDefine {
                makeRecipe(to: end)
                i = nextLine(end)
                continue
            }
            let p = skipSpaces(from: i)
            if at(p) == U.hash {
                emit(p, end, .comment)
            } else if p < end {
                let wordEnd = identifierEnd(from: p, extra: U.minus)
                if let directive = makeDirectives.lookup(c, p, wordEnd), wordEnd == end || U.isSpace(at(wordEnd)) {
                    emit(p, wordEnd, directive.kind)
                    if word(p, wordEnd, is: U.units("define")) { inDefine = true }
                    if word(p, wordEnd, is: U.units("endef")) { inDefine = false }
                    makeText(from: wordEnd, to: end)
                } else if inDefine {
                    makeText(from: p, to: end)
                } else {
                    makeStatement(from: p, to: end)
                }
            }
            i = nextLine(end)
        }
    }

    /// `NAME := value` or `targets: prerequisites`.
    private mutating func makeStatement(from p: Int, to end: Int) {
        var j = p
        var parens = 0
        while j < end {
            let x = c[j]
            if x == U.dollar && (at(j + 1) == U.lparen || at(j + 1) == U.lbrace) {
                parens += 1
                j += 2
                continue
            }
            if (x == U.rparen || x == U.rbrace) && parens > 0 { parens -= 1 }
            if parens == 0 {
                if x == U.hash { break }
                if x == U.eq || ((x == U.question || x == U.plus || x == U.bang) && at(j + 1) == U.eq) || (x == U.colon && (at(j + 1) == U.eq || (at(j + 1) == U.colon && at(j + 2) == U.eq))) {
                    var nameEnd = j
                    while nameEnd > p && U.isSpace(c[nameEnd - 1]) { nameEnd -= 1 }
                    emit(p, nameEnd, .variable)
                    var valueStart = j + 1
                    while valueStart < end && (c[valueStart] == U.eq || c[valueStart] == U.colon) { valueStart += 1 }
                    makeText(from: valueStart, to: end)
                    return
                }
                if x == U.colon {
                    var targetEnd = j
                    while targetEnd > p && U.isSpace(c[targetEnd - 1]) { targetEnd -= 1 }
                    makeTargets(from: p, to: targetEnd)
                    makeText(from: j + 1, to: end)
                    return
                }
            }
            j += 1
        }
        makeText(from: p, to: end)
    }

    private mutating func makeTargets(from start: Int, to end: Int) {
        var k = start
        var segment = start
        while k < end {
            if c[k] == U.dollar {
                emit(segment, k, .function)
                i = k
                makeVariable()
                k = i
                segment = k
            } else {
                k += 1
            }
        }
        emit(segment, end, .function)
    }

    /// Plain make text with `$(variables)` and comments.
    private mutating func makeText(from start: Int, to end: Int) {
        var k = start
        while k < end {
            let x = c[k]
            if x == U.hash && at(k - 1) != U.backslash {
                emit(k, end, .comment)
                return
            }
            if x == U.dollar {
                i = k
                makeVariable()
                k = max(i, k + 1)
                continue
            }
            k += 1
        }
    }

    /// `$(NAME)`, `${NAME}`, `$(shell …)`, `$@`. The cursor is on the `$`.
    private mutating func makeVariable() {
        let start = i
        let next = at(i + 1)
        if next == U.dollar {
            i += 2
            return
        }
        guard next == U.lparen || next == U.lbrace else {
            emit(start, min(start + 2, limit), .constant) // $@ $< $^ $* …
            i = min(start + 2, limit)
            return
        }
        let close = next == U.lparen ? U.rparen : U.rbrace
        let nameStart = i + 2
        let nameEnd = identifierEnd(from: nameStart, extra: U.minus)
        if makeFunctions.contains(c, nameStart, nameEnd) && U.isSpace(at(nameEnd)) {
            emit(start, nameEnd, .function)
            var depth = 0
            var k = nameEnd
            while k < limit, !U.isNewline(c[k]) {
                if c[k] == next { depth += 1 } else if c[k] == close {
                    if depth == 0 { break }
                    depth -= 1
                } else if c[k] == U.dollar {
                    i = k
                    makeVariable()
                    k = max(i, k + 1)
                    continue
                }
                k += 1
            }
            if at(k) == close { emit(k, k + 1, .function) }
            i = min(k + 1, limit)
            return
        }
        var k = nameStart
        var depth = 0
        while k < limit, !U.isNewline(c[k]) {
            if c[k] == next { depth += 1 } else if c[k] == close {
                if depth == 0 { break }
                depth -= 1
            }
            k += 1
        }
        emit(start, min(k + 1, limit), .variable)
        i = min(k + 1, limit)
    }

    /// A recipe line: shell for make to run. Only variables, strings and comments are coloured.
    private mutating func makeRecipe(to end: Int) {
        var k = i + 1
        while k < end {
            let x = c[k]
            if x == U.dollar {
                i = k
                makeVariable()
                k = max(i, k + 1)
            } else if x == U.hash && (U.isSpace(at(k - 1)) || k == i + 1) {
                emit(k, end, .comment)
                return
            } else if x == U.dquote || x == U.squote {
                var j = k + 1
                while j < end, c[j] != x {
                    if c[j] == U.dollar {
                        emit(k, j, .string)
                        i = j
                        makeVariable()
                        j = max(i, j + 1)
                        k = j
                        continue
                    }
                    j += x == U.dquote && c[j] == U.backslash ? 2 : 1
                }
                emit(k, min(j + 1, end), .string)
                k = j + 1
            } else {
                k += 1
            }
        }
    }
}

// MARK: Dockerfile

private let dockerInstructions: WordTable = {
    var table = WordTable(ignoresCase: true)
    table.add(.storage, "from run cmd label expose env add copy entrypoint volume user workdir arg onbuild stopsignal healthcheck shell maintainer")
    return table
}()

extension Lexer {
    mutating func scanDockerfile() {
        while i < limit {
            let end = lineEnd(from: i)
            let p = skipSpaces(from: i)
            if at(p) == U.hash {
                emit(p, end, .comment)
                i = nextLine(end)
                continue
            }
            let wordEnd = identifierEnd(from: p)
            guard wordEnd > p, dockerInstructions.contains(c, p, wordEnd) else {
                i = nextLine(end)
                continue
            }
            emit(p, wordEnd, .storage)
            i = wordEnd
            let runs = ["run", "cmd", "entrypoint", "shell"].contains { word(p, wordEnd, is: U.units($0), ignoringCase: true) }
            let first = skipSpaces(from: i)
            if runs && at(first) != U.lbracket {
                scanShell(lineOnly: true)
            } else {
                dockerArguments()
            }
            i = nextLine(lineEnd(from: i))
        }
    }

    /// The rest of an instruction, over `\` continuations: strings, variables, `KEY=value` and `AS name`.
    private mutating func dockerArguments() {
        while i < limit {
            let x = c[i]
            if U.isNewline(x) { return }
            if x == U.backslash && U.isNewline(at(skipSpaces(from: i + 1))) {
                i = nextLine(skipSpaces(from: i + 1))
            } else if x == U.dquote || x == U.squote {
                var j = i + 1
                while j < limit, c[j] != x, !U.isNewline(c[j]) { j += c[j] == U.backslash ? 2 : 1 }
                emit(i, min(j + 1, limit), .string)
                i = min(j + 1, limit)
            } else if x == U.dollar {
                shellDollar()
            } else if U.isIdentStart(x) {
                let end = identifierEnd(from: i, extra: U.minus, extra2: U.dot)
                if at(end) == U.eq {
                    emit(i, end, .variable)
                } else if word(i, end, is: U.units("as"), ignoringCase: true) {
                    emit(i, end, .storage)
                }
                i = end
            } else {
                i += 1
            }
        }
    }
}
