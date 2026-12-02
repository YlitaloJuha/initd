import Foundation

/// A declaration in a code file: where go to definition lands and what ⌥⌘O lists.
struct CodeSymbol: Equatable, Sendable {
    enum Kind: String, Sendable, CaseIterable {
        case type, function, method, property, variable, constant, field, enumCase, module, other

        /// Which kind wins when one name is declared several times: types, then functions, then the rest.
        var rank: Int {
            switch self {
            case .type: return 0
            case .function, .method: return 1
            case .module: return 2
            case .property, .field, .enumCase: return 3
            case .constant, .variable: return 4
            case .other: return 5
            }
        }

        /// Said beside a symbol in a list.
        var word: String {
            switch self {
            case .type: return "type"
            case .function: return "function"
            case .method: return "method"
            case .property: return "property"
            case .variable: return "variable"
            case .constant: return "constant"
            case .field: return "field"
            case .enumCase: return "case"
            case .module: return "module"
            case .other: return "symbol"
            }
        }
    }

    let name: String
    let kind: Kind
    /// 1-based.
    let line: Int
    /// UTF-16 offset of the name from the start of its line, so the caret can land on it.
    let column: Int
    /// The type (or Go receiver, Rust impl) it is declared in: "Cart" for Cart.total.
    var container: String?
}

/// The languages whose declarations are read for navigation. Five are read by a scanner of their own (below); the
/// rest by the outline's per-line rules (`Outline`).
enum CodeLanguage: String, Sendable, CaseIterable {
    case swift, script, python, go, rust, ruby, jvm, c, shell, make

    /// Nil for files that are not code (markdown, data, configuration): they are not indexed.
    static func of(fileName: String) -> CodeLanguage? {
        let name = (fileName as NSString).lastPathComponent
        if name == "Makefile" || name == "makefile" || name == "GNUmakefile" { return .make }
        switch (name as NSString).pathExtension.lowercased() {
        case "swift": return .swift
        case "ts", "tsx", "js", "jsx", "mjs", "cjs", "mts", "cts": return .script
        case "py", "pyi", "pyw": return .python
        case "go": return .go
        case "rs": return .rust
        case "rb", "rake": return .ruby
        case "java", "kt", "kts", "scala", "cs", "groovy": return .jvm
        case "c", "h", "cc", "cpp", "cxx", "hpp", "hh", "m", "mm": return .c
        case "sh", "bash", "zsh": return .shell
        case "mk": return .make
        default: return nil
        }
    }
}

/// Reads the declarations of a code file without a parser, as Sublime Text's index and ctags do: one pass over the
/// bytes, line by line, that knows each language's declaration keywords, skips comments and multi-line strings, and
/// follows nesting by indentation (so a `let` inside a function is a local and a `let` inside a type is a property).
/// It never resolves which declaration a use means: go to definition offers every declaration with the name.
enum CodeSymbols {
    /// Raise it whenever what the scanner (or the outline's rules it borrows) reads changes: the symbol index saved
    /// between launches holds what an older scanner found, and a different number throws it away
    /// (`SymbolIndexArchive.scannerKey`, which also notices most changes on its own from a sample of each language).
    static let version = 1
    /// Larger files are not read: generated code, bundles and data, not something to navigate by name.
    static let sizeLimit = 1_000_000
    /// Longer lines are minified code or data.
    static let lineLimit = 2_000

    static func symbols(in text: String, fileName: String, locals: Bool = false) -> [CodeSymbol] {
        guard let language = CodeLanguage.of(fileName: fileName) else { return [] }
        var text = text
        return text.withUTF8 { symbols(in: $0, language: language, locals: locals) }
    }

    static func symbols(in data: Data, language: CodeLanguage, locals: Bool = false) -> [CodeSymbol] {
        data.withUnsafeBytes { raw in
            symbols(in: UnsafeBufferPointer(start: raw.bindMemory(to: UInt8.self).baseAddress, count: raw.count), language: language, locals: locals)
        }
    }

    /// `locals`: also the variables declared inside functions (for the file being read, where a local is the
    /// definition most likely meant).
    static func symbols(in bytes: UnsafeBufferPointer<UInt8>, language: CodeLanguage, locals: Bool = false) -> [CodeSymbol] {
        guard bytes.count > 0 else { return [] }
        switch language {
        case .swift, .script, .python, .go, .rust:
            var scanner = Scanner(bytes: bytes, language: language, locals: locals)
            scanner.run()
            return scanner.found
        case .ruby, .jvm, .c, .shell, .make:
            // The outline's rules: one regular expression a line, fine for the languages navigated less.
            let text = String(decoding: bytes, as: UTF8.self)
            let ext: String
            switch language {
            case .ruby: ext = "rb"
            case .jvm: ext = "java"
            case .c: ext = "c"
            case .shell: ext = "sh"
            default: ext = "mk"
            }
            guard let rules = Outline.rules(for: ext, fileName: language == .make ? "Makefile" : "x." + ext) else { return [] }
            let lines = text.components(separatedBy: "\n")
            return Outline.symbols(in: text, rules: rules).map { item in
                let line = item.line - 1 < lines.count ? lines[item.line - 1] : ""
                let column = (line as NSString).range(of: item.title).location
                let kind: CodeSymbol.Kind = item.kind == .type ? .type : item.kind == .function ? .function : .other
                return CodeSymbol(name: item.title, kind: kind, line: item.line, column: column == NSNotFound ? 0 : column)
            }
        }
    }
}

// MARK: - Words

/// Up to sixteen bytes packed in two integers: a keyword is compared without making a string.
struct PackedWord: Hashable {
    let a: UInt64
    let b: UInt64

    init(_ text: String) {
        var text = text
        self = text.withUTF8 { PackedWord($0, 0..<$0.count) }
    }

    init(_ bytes: UnsafeBufferPointer<UInt8>, _ range: Range<Int>) {
        guard range.count <= 16 else {
            a = .max
            b = .max
            return
        }
        var a: UInt64 = 0, b: UInt64 = 0
        for (offset, index) in range.enumerated() {
            let byte = UInt64(bytes[index])
            if offset < 8 { a |= byte << (8 * UInt64(offset)) } else { b |= byte << (8 * UInt64(offset - 8)) }
        }
        self.a = a
        self.b = b
    }

    static func set(_ words: String) -> Set<PackedWord> {
        Set(words.split(separator: " ").map { PackedWord(String($0)) })
    }
}

private enum Words {
    static let swiftModifiers = PackedWord.set("public private fileprivate internal open package final static override mutating nonmutating nonisolated indirect convenience required lazy weak unowned dynamic optional prefix postfix infix distributed consuming borrowing isolated")
    static let swiftTypes = PackedWord.set("class struct enum protocol actor")
    static let swiftAfterClass = PackedWord.set("func var let subscript override final static init")
    static let scriptModifiers = PackedWord.set("export default declare abstract async public private protected static readonly override accessor")
    static let scriptMemberSkip = PackedWord.set("constructor if for while switch catch return function new await yield typeof delete void else do try super this")
    static let rustModifiers = PackedWord.set("pub async unsafe default extern")
    static let goGroupKinds = PackedWord.set("var const type")

    static let swiftFunc = PackedWord("func"), swiftVar = PackedWord("var"), swiftLet = PackedWord("let"), swiftCase = PackedWord("case")
    static let swiftExtension = PackedWord("extension"), swiftTypealias = PackedWord("typealias"), swiftAssociated = PackedWord("associatedtype")
    static let swiftInit = PackedWord("init"), swiftDeinit = PackedWord("deinit"), swiftSubscript = PackedWord("subscript"), swiftMacro = PackedWord("macro")
    static let swiftClass = PackedWord("class"), swiftEnum = PackedWord("enum"), swiftProtocol = PackedWord("protocol")
    static let extends = PackedWord("extends"), implements = PackedWord("implements"), export = PackedWord("export")
    static let rustFnStarts = PackedWord.set("fn unsafe async extern")
    static let function = PackedWord("function"), classWord = PackedWord("class"), interface = PackedWord("interface"), type = PackedWord("type")
    static let enumWord = PackedWord("enum"), namespace = PackedWord("namespace"), module = PackedWord("module"), const = PackedWord("const")
    static let letWord = PackedWord("let"), varWord = PackedWord("var"), get = PackedWord("get"), set = PackedWord("set"), async = PackedWord("async")
    static let def = PackedWord("def"), struct_ = PackedWord("struct"), funcWord = PackedWord("func"), fn = PackedWord("fn")
    static let trait = PackedWord("trait"), impl = PackedWord("impl"), mod = PackedWord("mod"), union = PackedWord("union"), staticWord = PackedWord("static")
    static let macroRules = PackedWord("macro_rules"), forWord = PackedWord("for"), mutWord = PackedWord("mut"), pubWord = PackedWord("pub")
    static let whereWord = PackedWord("where")
}

// MARK: - The scanner

private struct Scanner {
    let bytes: UnsafeBufferPointer<UInt8>
    let language: CodeLanguage
    let locals: Bool
    var found: [CodeSymbol] = []

    /// What a nesting level is, so a line inside it is read as a member, a field or a local.
    enum Scope: Equatable {
        case type, enumType, interface, function, module, structFields, impl
        /// Go's `type (`, `var (` and `const (` groups.
        case goTypes, goVars, goConsts
    }
    struct Level {
        let indent: Int
        let scope: Scope
        let name: String?
        /// The indentation of the first line inside it: in Python, only lines at exactly this depth are members
        /// (a deeper one continues a call or a literal).
        var bodyIndent: Int?
    }
    var levels: [Level] = []

    // Multi-line state at the start of the next line.
    var inBlockComment = false
    /// Inside a string that spans lines: the byte that closes it (`"` for Swift's and Python's `"""`, `'` for
    /// Python's `'''`, a backtick for a JavaScript template).
    var openString: UInt8?

    // The line being read.
    var start = 0
    var end = 0
    var lineNumber = 0

    init(bytes: UnsafeBufferPointer<UInt8>, language: CodeLanguage, locals: Bool) {
        self.bytes = bytes
        self.language = language
        self.locals = locals
    }

    mutating func run() {
        var lineStart = 0
        let count = bytes.count
        while lineStart < count {
            var lineEnd = lineStart
            while lineEnd < count, bytes[lineEnd] != 10 { lineEnd += 1 }
            lineNumber += 1
            var contentEnd = lineEnd
            if contentEnd > lineStart, bytes[contentEnd - 1] == 13 { contentEnd -= 1 }
            start = lineStart
            end = contentEnd
            let startsInside = inBlockComment || openString != nil
            if contentEnd - lineStart <= CodeSymbols.lineLimit {
                if !startsInside { readLine() }
                trackMultiline()
            }
            lineStart = lineEnd + 1
        }
    }

    // MARK: Bytes

    @inline(__always) func at(_ i: Int) -> UInt8 { i < end ? bytes[i] : 0 }

    @inline(__always) static func isIdentStart(_ b: UInt8) -> Bool {
        (b &- 97 < 26) || (b &- 65 < 26) || b == 95 || b == 36 || b >= 128
    }

    @inline(__always) static func isIdent(_ b: UInt8) -> Bool {
        isIdentStart(b) || (b &- 48 < 10)
    }

    func skipSpaces(_ i: inout Int) {
        while i < end, bytes[i] == 32 || bytes[i] == 9 { i += 1 }
    }

    /// An identifier at `i` (moving past it), or nil.
    func ident(_ i: inout Int) -> Range<Int>? {
        guard i < end, Self.isIdentStart(bytes[i]) else { return nil }
        let from = i
        i += 1
        while i < end, Self.isIdent(bytes[i]) { i += 1 }
        return from..<i
    }

    func word(_ range: Range<Int>) -> PackedWord { PackedWord(bytes, range) }

    func string(_ range: Range<Int>) -> String { String(decoding: UnsafeBufferPointer(rebasing: bytes[range]), as: UTF8.self) }

    /// Skips a bracketed group that starts at `i` (`(…)`, `<…>`, `[…]`) on this line.
    func skipGroup(_ i: inout Int) {
        guard i < end else { return }
        let open = bytes[i]
        let close: UInt8 = open == 40 ? 41 : open == 60 ? 62 : open == 91 ? 93 : 125
        var depth = 0
        while i < end {
            let b = bytes[i]
            if b == open { depth += 1 } else if b == close { depth -= 1; if depth == 0 { i += 1; return } }
            i += 1
        }
    }

    /// The indentation of the line (a tab counts four), and where its text starts.
    func indentation() -> (width: Int, text: Int) {
        var width = 0, i = start
        while i < end {
            if bytes[i] == 32 { width += 1 } else if bytes[i] == 9 { width += 4 } else { break }
            i += 1
        }
        return (width, i)
    }

    /// Lines that say nothing about nesting: blank, comments, preprocessor and attribute lines.
    func isQuiet(_ text: Int) -> Bool {
        guard text < end else { return true }
        let b = bytes[text]
        switch language {
        case .python:
            return b == 35 // #
        case .swift:
            return (b == 47 && at(text + 1) == 47) || (b == 47 && at(text + 1) == 42) || b == 35 || (b == 42 && inDocComment(text))
        case .rust:
            return (b == 47 && (at(text + 1) == 47 || at(text + 1) == 42)) || (b == 35 && (at(text + 1) == 91 || at(text + 1) == 33))
        default:
            return (b == 47 && (at(text + 1) == 47 || at(text + 1) == 42)) || (b == 42 && inDocComment(text))
        }
    }

    /// A line starting with `*` inside a doc comment we did not see open (it opened on an earlier line).
    func inDocComment(_ text: Int) -> Bool { at(text + 1) == 32 || at(text + 1) == 47 || text + 1 == end }

    // MARK: Nesting

    mutating func enter(_ indent: Int, _ scope: Scope, _ name: String?) {
        levels.append(Level(indent: indent, scope: scope, name: name))
    }

    var top: Level? { levels.last }

    /// The nearest enclosing type's (or module's) name, for a member's container.
    var containerName: String? {
        for level in levels.reversed() {
            switch level.scope {
            case .type, .enumType, .interface, .structFields, .impl, .module: return level.name
            case .function: return nil
            default: continue
            }
        }
        return nil
    }

    /// Directly inside a type (not a module, not a function): a function here is a method.
    var inType: Bool {
        for level in levels.reversed() {
            switch level.scope {
            case .type, .enumType, .interface, .structFields, .impl: return true
            case .function, .module: return false
            default: continue
            }
        }
        return false
    }

    var insideFunction: Bool { levels.contains { $0.scope == .function } }

    mutating func add(_ name: Range<Int>, _ kind: CodeSymbol.Kind, container: String? = nil) {
        var name = name
        // Swift's `` `default` ``: the backticks are not part of the name.
        if name.count > 2, bytes[name.lowerBound] == 96, bytes[name.upperBound - 1] == 96 { name = (name.lowerBound + 1)..<(name.upperBound - 1) }
        let text = string(name)
        guard !text.isEmpty else { return }
        // The column in UTF-16, as text views count: the same as the byte offset unless the line has wider characters.
        var column = name.lowerBound - start
        if (start..<name.lowerBound).contains(where: { bytes[$0] >= 128 }) {
            column = String(decoding: UnsafeBufferPointer(rebasing: bytes[start..<name.lowerBound]), as: UTF8.self).utf16.count
        }
        found.append(CodeSymbol(name: text, kind: kind, line: lineNumber, column: column, container: container ?? containerName))
    }

    // MARK: A line

    mutating func readLine() {
        let (indent, text) = indentation()
        guard !isQuiet(text) else { return }
        // A line at or left of a level's own indentation has left that level (its closing brace, or the next member).
        while let last = levels.last, indent <= last.indent {
            // A closing `)` or `}` at the same indentation ends the group but declares nothing.
            levels.removeLast()
        }
        if let last = levels.last, last.bodyIndent == nil { levels[levels.count - 1].bodyIndent = indent }
        var i = text
        switch language {
        case .swift: swiftLine(indent, &i)
        case .script: scriptLine(indent, &i)
        case .python: pythonLine(indent, &i)
        case .go: goLine(indent, &i)
        case .rust: rustLine(indent, &i)
        default: break
        }
    }

    // MARK: Swift

    mutating func swiftLine(_ indent: Int, _ i: inout Int) {
        // Attributes and modifiers: `@MainActor`, `@objc(name)`, `private(set)`, `nonisolated(unsafe)`.
        var keyword: Range<Int>?
        while i < end {
            if bytes[i] == 64 { // @
                i += 1
                _ = ident(&i)
                if at(i) == 40 { skipGroup(&i) }
                skipSpaces(&i)
                continue
            }
            guard let w = ident(&i) else { return }
            let packed = word(w)
            if Words.swiftModifiers.contains(packed) {
                if at(i) == 40 { skipGroup(&i) }
                skipSpaces(&i)
                continue
            }
            if packed == Words.swiftClass {
                // `class func`, `class var`: a modifier, not a class.
                var j = i
                skipSpaces(&j)
                if let next = peekIdent(j), Words.swiftAfterClass.contains(word(next)) {
                    i = j
                    continue
                }
            }
            keyword = w
            break
        }
        guard let keyword else { return }
        let kw = word(keyword)
        skipSpaces(&i)
        if kw == Words.swiftFunc || kw == Words.swiftMacro {
            if let name = swiftName(&i) { add(name, inType ? .method : .function) }
            enter(indent, .function, nil)
        } else if Words.swiftTypes.contains(kw) {
            guard let name = ident(&i) else { return }
            add(name, .type)
            let scope: Scope = kw == Words.swiftEnum ? .enumType : kw == Words.swiftProtocol ? .interface : .type
            enter(indent, scope, string(name))
        } else if kw == Words.swiftExtension {
            // Not a definition of the type, but its members are the type's.
            let from = i
            while i < end, Self.isIdent(bytes[i]) || bytes[i] == 46 { i += 1 }
            enter(indent, .type, from < i ? string(from..<i) : nil)
        } else if kw == Words.swiftTypealias || kw == Words.swiftAssociated {
            if let name = ident(&i) { add(name, .type) }
        } else if kw == Words.swiftInit || kw == Words.swiftDeinit || kw == Words.swiftSubscript {
            enter(indent, .function, nil)
        } else if kw == Words.swiftVar || kw == Words.swiftLet {
            guard let name = swiftName(&i) else { return }
            if !insideFunction {
                add(name, containerName == nil ? (kw == Words.swiftLet ? .constant : .variable) : .property)
            } else if locals {
                add(name, .variable)
            }
            // A computed property's body: what is declared in it is local.
            if lineOpensBlock() { enter(indent, .function, nil) }
        } else if kw == Words.swiftCase, top?.scope == .enumType {
            // `case a, b(Int), c = "x"`
            while i < end {
                skipSpaces(&i)
                guard let name = swiftName(&i) else { return }
                add(name, .enumCase)
                // Past associated values or a raw value, to the next comma at depth zero.
                var depth = 0
                while i < end {
                    let b = bytes[i]
                    if b == 40 || b == 91 { depth += 1 } else if b == 41 || b == 93 { depth -= 1 } else if b == 44, depth == 0 { break }
                    else if b == 47, at(i + 1) == 47 { return }
                    i += 1
                }
                guard at(i) == 44 else { return }
                i += 1
            }
        } else if lineOpensBlock() {
            // `if`, `for`, a closure: nested code, still inside whatever function it is in.
            if insideFunction { enter(indent, .function, nil) }
        }
    }

    /// A Swift name, `` `quoted` `` names included.
    func swiftName(_ i: inout Int) -> Range<Int>? {
        if at(i) == 96 {
            let from = i
            i += 1
            while i < end, bytes[i] != 96 { i += 1 }
            guard i < end else { return nil }
            i += 1
            return from..<i
        }
        return ident(&i)
    }

    /// The line ends with an opening brace (comments aside).
    func lineOpensBlock() -> Bool {
        var j = end
        // Drop a trailing `// comment` the simple way: the last `{` on the line counts if only space or a comment follows.
        if let slash = lineCommentStart() { j = slash }
        while j > start, bytes[j - 1] == 32 || bytes[j - 1] == 9 { j -= 1 }
        return j > start && bytes[j - 1] == 123
    }

    func lineCommentStart() -> Int? {
        var i = start
        var quote: UInt8?
        while i + 1 < end {
            let b = bytes[i]
            if let q = quote {
                if b == 92 { i += 2; continue }
                if b == q { quote = nil }
            } else if b == 34 || (b == 39 && language != .rust && language != .swift) || b == 96 {
                quote = b
            } else if b == 47, bytes[i + 1] == 47 {
                return i
            } else if b == 35, language == .python {
                return i
            }
            i += 1
        }
        return nil
    }

    // MARK: TypeScript and JavaScript

    mutating func scriptLine(_ indent: Int, _ i: inout Int) {
        var exported = false
        var keyword: Range<Int>?
        var sawModifier = false
        while i < end {
            if bytes[i] == 64 { // a decorator: @Component(…)
                i += 1
                _ = ident(&i)
                while at(i) == 46 { i += 1; _ = ident(&i) }
                if at(i) == 40 { skipGroup(&i) }
                skipSpaces(&i)
                continue
            }
            if bytes[i] == 35, top.map({ $0.scope == .type }) == true { // #private member
                let from = i
                i += 1
                guard let name = ident(&i) else { return }
                memberLine(indent, (from)..<name.upperBound, &i)
                return
            }
            if bytes[i] == 42, top?.scope == .type { // *generator() in a class
                i += 1
                continue
            }
            guard let w = ident(&i) else { return }
            let packed = word(w)
            if Words.scriptModifiers.contains(packed) {
                // `static` alone (a static block) or a member named like a modifier (`async = …`) is not a modifier.
                var j = i
                skipSpaces(&j)
                if j >= end || bytes[j] == 40 || bytes[j] == 61 || bytes[j] == 58 || bytes[j] == 59 || bytes[j] == 63 || bytes[j] == 123 {
                    keyword = w
                    break
                }
                if packed == Words.export { exported = true }
                sawModifier = true
                i = j
                continue
            }
            keyword = w
            break
        }
        guard let keyword else { return }
        let kw = word(keyword)
        let afterKeyword = i
        skipSpaces(&i)
        let inClass = top?.scope == .type || top?.scope == .interface
        if kw == Words.function {
            if at(i) == 42 { i += 1; skipSpaces(&i) }
            if let name = ident(&i) { add(name, .function) }
            enter(indent, .function, nil)
        } else if kw == Words.classWord, at(afterKeyword) == 32 || at(afterKeyword) == 9 {
            // `export default class extends Base`: no name of its own.
            guard let name = ident(&i), word(name) != Words.extends, word(name) != Words.implements else { enter(indent, .type, nil); return }
            add(name, .type)
            enter(indent, .type, string(name))
        } else if kw == Words.interface, let name = ident(&i) {
            add(name, .type)
            enter(indent, .interface, string(name))
        } else if kw == Words.type, !inClass, let name = ident(&i) {
            var j = i
            skipSpaces(&j)
            guard at(j) == 61 || at(j) == 60 else { return } // `type Name =` or `type Name<T> =`
            add(name, .type)
        } else if kw == Words.enumWord, let name = ident(&i) {
            add(name, .type)
            enter(indent, .enumType, string(name))
        } else if kw == Words.const, let next = peekIdent(i), word(next) == Words.enumWord {
            var j = next.upperBound
            skipSpaces(&j)
            if let name = ident(&j) {
                add(name, .type)
                enter(indent, .enumType, string(name))
            }
        } else if (kw == Words.namespace || kw == Words.module), let name = ident(&i) {
            add(name, .module)
            enter(indent, .module, string(name))
        } else if (kw == Words.const || kw == Words.letWord || kw == Words.varWord), !inClass {
            guard let name = ident(&i) else { return } // destructuring is left out
            let arrow = valueIsFunction(from: i)
            let topLevel = !insideFunction
            if topLevel || exported {
                add(name, arrow ? .function : kw == Words.const ? .constant : .variable)
            } else if locals {
                add(name, arrow ? .function : .variable)
            }
            if arrow || lineOpensBlock() { enter(indent, .function, nil) }
        } else if top?.scope == .enumType, !sawModifier {
            // `Red = "red",` or `Red,`
            var j = keyword.upperBound
            skipSpaces(&j)
            if j >= end || at(j) == 44 || at(j) == 61 { add(keyword, .enumCase) }
        } else if inClass {
            if (kw == Words.get || kw == Words.set), let name = ident(&i) {
                add(name, .property)
                enter(indent, .function, nil)
                return
            }
            memberLine(indent, keyword, &i)
        } else if lineOpensBlock() {
            // `if`, a call with a callback, an object literal: nothing declared at this level.
            enter(indent, .function, nil)
        }
    }

    /// A class or interface member: `name(…) {`, `name<T>(…)`, `name = …`, `name: T;`, `name?: T`.
    mutating func memberLine(_ indent: Int, _ name: Range<Int>, _ i: inout Int) {
        var j = name.upperBound
        if at(j) == 63 || at(j) == 33 { j += 1 } // ? or !
        skipSpaces(&j)
        let b = at(j)
        if Words.scriptMemberSkip.contains(word(name)) {
            // A constructor, a static block: what is inside is local.
        } else if b == 40 || b == 60 { // ( or <
            add(name, .method)
            enter(indent, .function, nil)
            return
        } else if b == 58 || b == 61 || b == 59 || j >= end { // : = ;
            let arrow = b == 61 && valueIsFunction(from: j)
            add(name, arrow ? .method : .property)
            if arrow { enter(indent, .function, nil); return }
        }
        if lineOpensBlock() { enter(indent, .function, nil) }
    }

    func peekIdent(_ i: Int) -> Range<Int>? {
        var j = i
        return ident(&j)
    }

    /// `= (a, b) =>`, `= async x =>`, `= function`: the value is a function.
    func valueIsFunction(from i: Int) -> Bool {
        var j = i
        // Past a type annotation, to the `=`.
        while j < end, bytes[j] != 61 { if bytes[j] == 59 || bytes[j] == 123 { return false }; j += 1 }
        guard j < end, at(j + 1) != 61, at(j + 1) != 62 else { return false }
        j += 1
        skipSpaces(&j)
        var k = j
        if let w = ident(&k) {
            let packed = word(w)
            if packed == Words.function { return true }
            if packed == Words.async { skipSpaces(&k); j = k; if let w2 = peekIdent(k), word(w2) == Words.function { return true } }
            else {
                // `x => …`
                skipSpaces(&k)
                return at(k) == 61 && at(k + 1) == 62
            }
        }
        if at(j) == 60 { skipGroup(&j) } // generic arrow: <T>(x: T) =>
        guard at(j) == 40 else {
            var k = j
            if ident(&k) != nil { skipSpaces(&k); return at(k) == 61 && at(k + 1) == 62 }
            return false
        }
        skipGroup(&j)
        // `(…): Type =>`
        while j < end, !(bytes[j] == 61 && at(j + 1) == 62) {
            if bytes[j] == 123 || bytes[j] == 59 || (bytes[j] == 61 && at(j + 1) != 62) { return false }
            j += 1
        }
        return j < end
    }

    // MARK: Python

    mutating func pythonLine(_ indent: Int, _ i: inout Int) {
        if at(i) == 64 { return } // a decorator: the def below it decides
        guard var w = ident(&i) else { return }
        if word(w) == Words.async {
            skipSpaces(&i)
            guard let next = ident(&i) else { return }
            w = next
        }
        let kw = word(w)
        if kw == Words.def {
            skipSpaces(&i)
            guard let name = ident(&i) else { return }
            add(name, inType ? .method : .function)
            enter(indent, .function, nil)
        } else if kw == Words.classWord {
            skipSpaces(&i)
            guard let name = ident(&i) else { return }
            add(name, .type)
            enter(indent, .type, string(name))
        } else {
            // `NAME = …`, `name: int = …`, `name: str` at module or class level. Not `else:` or `try:`.
            var j = i
            skipSpaces(&j)
            let b = at(j)
            var annotation = j + 1
            skipSpaces(&annotation)
            let annotated = b == 58 && at(j + 1) != 61 && annotation < end && at(annotation) != 35
            guard (b == 61 && at(j + 1) != 61) || annotated else { return }
            if insideFunction {
                if locals { add(w, .variable) }
                return
            }
            if let level = top, level.scope == .type {
                if indent == level.bodyIndent { add(w, .property) }
            } else if levels.isEmpty, indent == 0 {
                let name = string(w)
                let shouting = name.contains { $0.isLetter } && !name.contains { $0.isLowercase }
                add(w, shouting ? .constant : .variable)
            }
        }
    }

    // MARK: Go

    mutating func goLine(_ indent: Int, _ i: inout Int) {
        // Inside a group: `type (`, `var (`, `const (`.
        if let level = top, level.scope == .goTypes || level.scope == .goVars || level.scope == .goConsts {
            guard bytes[i] != 41 else { return } // `)`
            if level.scope == .goTypes {
                guard let name = ident(&i) else { return }
                add(name, .type)
                goTypeBody(indent, name, &i)
            } else {
                goNames(&i, level.scope == .goConsts ? .constant : .variable)
            }
            return
        }
        if let level = top, level.scope == .structFields {
            // `Name Type`, `A, B int`; embedded types (one word) are not fields.
            var j = i
            var names: [Range<Int>] = []
            while let name = ident(&j) {
                names.append(name)
                skipSpaces(&j)
                guard at(j) == 44 else { break }
                j += 1
                skipSpaces(&j)
            }
            guard !names.isEmpty, j < end, bytes[j] != 96, bytes[j] != 46, !(bytes[j] == 47 && at(j + 1) == 47) else { return }
            for name in names { add(name, .field) }
            return
        }
        if let level = top, level.scope == .interface {
            guard let name = ident(&i), at(i) == 40 else { return }
            add(name, .method)
            return
        }
        guard let w = ident(&i) else { return }
        let kw = word(w)
        skipSpaces(&i)
        if kw == Words.funcWord {
            var receiver: String?
            if at(i) == 40 { // (r *Recv) or (Recv)
                var j = i + 1
                skipSpaces(&j)
                let first = ident(&j)
                skipSpaces(&j)
                while at(j) == 42 || at(j) == 38 { j += 1 }
                if let type = ident(&j) ?? first { receiver = string(type) }
                skipGroup(&i)
                skipSpaces(&i)
            }
            if let name = ident(&i) { add(name, receiver == nil ? .function : .method, container: receiver) }
            enter(indent, .function, nil)
        } else if Words.goGroupKinds.contains(kw) {
            if at(i) == 40 {
                enter(indent, kw == Words.type ? .goTypes : kw == Words.const ? .goConsts : .goVars, nil)
                return
            }
            guard !insideFunction || locals else { return }
            if kw == Words.type {
                guard let name = ident(&i) else { return }
                add(name, .type)
                goTypeBody(indent, name, &i)
            } else {
                goNames(&i, insideFunction ? .variable : kw == Words.const ? .constant : .variable)
            }
        } else if lineOpensBlock(), insideFunction {
            enter(indent, .function, nil)
        }
    }

    /// After a type's name: a struct's fields or an interface's methods follow on the lines below.
    mutating func goTypeBody(_ indent: Int, _ name: Range<Int>, _ i: inout Int) {
        skipSpaces(&i)
        if at(i) == 91 { skipGroup(&i); skipSpaces(&i) } // type parameters
        var j = i
        guard let body = ident(&j), lineOpensBlock() else { return }
        if word(body) == Words.struct_ { enter(indent, .structFields, string(name)) }
        else if word(body) == Words.interface { enter(indent, .interface, string(name)) }
    }

    /// `A, B = 1, 2` or `A Kind = iota` or a bare `B` in a const group.
    mutating func goNames(_ i: inout Int, _ kind: CodeSymbol.Kind) {
        while let name = ident(&i) {
            add(name, kind)
            skipSpaces(&i)
            guard at(i) == 44 else { return }
            i += 1
            skipSpaces(&i)
        }
    }

    // MARK: Rust

    mutating func rustLine(_ indent: Int, _ i: inout Int) {
        if let level = top, level.scope == .structFields {
            var j = i
            if let first = ident(&j), word(first) == Words.pubWord {
                if at(j) == 40 { skipGroup(&j) }
                skipSpaces(&j)
            } else {
                j = i
            }
            guard let name = ident(&j), at(j) == 58, at(j + 1) != 58 else { return }
            add(name, .field)
            return
        }
        if let level = top, level.scope == .enumType {
            guard let name = ident(&i) else { return }
            let b = at(i)
            if b == 44 || b == 40 || b == 32 || b == 123 || b == 0 || b == 61 {
                add(name, .enumCase)
            }
            return
        }
        var keyword: Range<Int>?
        while i < end {
            guard let w = ident(&i) else { return }
            let packed = word(w)
            if Words.rustModifiers.contains(packed) {
                if at(i) == 40 { skipGroup(&i) } // pub(crate)
                skipSpaces(&i)
                if at(i) == 34 { // extern "C"
                    i += 1
                    while i < end, bytes[i] != 34 { i += 1 }
                    i += 1
                    skipSpaces(&i)
                }
                continue
            }
            var j = i
            skipSpaces(&j)
            if packed == Words.const, let next = peekIdent(j), Words.rustFnStarts.contains(word(next)) {
                i = j
                continue
            }
            keyword = w
            break
        }
        guard let keyword else { return }
        let kw = word(keyword)
        if kw == Words.macroRules, at(i) == 33 { // macro_rules! name
            i += 1
            skipSpaces(&i)
            if let name = ident(&i) { add(name, .function) }
            return
        }
        skipSpaces(&i)
        if kw == Words.fn {
            if let name = ident(&i) { add(name, inType ? .method : .function) }
            enter(indent, .function, nil)
        } else if kw == Words.struct_ || kw == Words.union {
            guard let name = ident(&i) else { return }
            add(name, .type)
            if lineOpensBlock() { enter(indent, .structFields, string(name)) }
        } else if kw == Words.enumWord {
            guard let name = ident(&i) else { return }
            add(name, .type)
            enter(indent, .enumType, string(name))
        } else if kw == Words.trait {
            guard let name = ident(&i) else { return }
            add(name, .type)
            enter(indent, .interface, string(name))
        } else if kw == Words.impl {
            // `impl<T> Name<T>`, `impl Trait for Name`: the members belong to Name.
            if at(i) == 60 { skipGroup(&i); skipSpaces(&i) }
            var type = rustPath(&i)
            skipSpaces(&i)
            if let w = peekIdent(i), word(w) == Words.forWord {
                i = w.upperBound
                skipSpaces(&i)
                type = rustPath(&i)
            }
            enter(indent, .impl, type)
        } else if kw == Words.mod {
            guard let name = ident(&i) else { return }
            add(name, .module)
            enter(indent, .module, string(name))
        } else if kw == Words.type {
            if let name = ident(&i) { add(name, .type) }
        } else if kw == Words.const || kw == Words.staticWord {
            if let w = peekIdent(i), word(w) == Words.mutWord { i = w.upperBound; skipSpaces(&i) }
            guard let name = ident(&i), at(i) == 58 || at(i) == 32 else { return }
            if !insideFunction { add(name, .constant) }
        } else if lineOpensBlock(), insideFunction {
            enter(indent, .function, nil)
        }
    }

    /// `crate::cart::Cart<T>` → "Cart".
    func rustPath(_ i: inout Int) -> String? {
        var last: Range<Int>?
        while let part = ident(&i) {
            last = part
            if at(i) == 58, at(i + 1) == 58 { i += 2 } else { break }
        }
        if at(i) == 60 { skipGroup(&i) }
        return last.map(string)
    }

    // MARK: Comments and strings that span lines

    /// Follows block comments and multi-line strings to the end of the line, so the next line knows where it starts.
    mutating func trackMultiline() {
        var i = start
        let python = language == .python
        let slashComments = !python
        while i < end {
            let b = bytes[i]
            if inBlockComment {
                if b == 42, at(i + 1) == 47 { inBlockComment = false; i += 2; continue }
                i += 1
                continue
            }
            if let close = openString {
                if b == 92 { i += 2; continue }
                if close == 96 {
                    if b == 96 { openString = nil }
                } else if b == close, at(i + 1) == close, at(i + 2) == close {
                    openString = nil
                    i += 3
                    continue
                }
                i += 1
                continue
            }
            if slashComments, b == 47 {
                if at(i + 1) == 47 { return }
                if at(i + 1) == 42 { inBlockComment = true; i += 2; continue }
            }
            if python, b == 35 { return }
            if b == 34 || (b == 39 && (python || language == .script)) {
                if (python || language == .swift), at(i + 1) == b, at(i + 2) == b {
                    openString = b
                    i += 3
                    continue
                }
                // A string on one line: skip to its close.
                i += 1
                while i < end, bytes[i] != b { if bytes[i] == 92 { i += 1 }; i += 1 }
                i += 1
                continue
            }
            if b == 96, language == .script {
                openString = 96
                i += 1
                continue
            }
            if b == 96, language == .go { // raw strings span lines
                i += 1
                while i < end, bytes[i] != 96 { i += 1 }
                if i >= end { openString = 96 }
                i += 1
                continue
            }
            i += 1
        }
    }
}
