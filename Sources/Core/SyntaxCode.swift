import Foundation

/// How one programming language spells its comments, strings and words. One scanner reads every language
/// described this way; the languages whose shape is different (markup, YAML, shell …) have their own scanners.
struct CodeSpec {
    enum SingleQuote { case none, string, rustChar }
    enum Backtick { case none, template, raw }
    enum Interpolation { case none, swift, dollarBrace, kotlin, hashBrace, braces }
    enum Prefixes { case none, python, rust, csharp, cpp }
    enum Escape { case backslash, dollar, doubled }
    enum At { case none, decorator, lineStartDecorator, storage, type, variable }
    enum Hash { case none, swift, preprocessor }

    var words = WordTable()
    var lineComments: [[UInt16]] = []
    var blockComments: [(open: [UInt16], close: [UInt16], nests: Bool)] = []
    var singleQuote = SingleQuote.string
    var backtick = Backtick.none
    var tripleQuotes = false
    /// Strings may run over several lines (Rust, Ruby, PHP); elsewhere an unclosed quote stops at the line end.
    var multilineStrings = false
    var interpolation = Interpolation.none
    var prefixes = Prefixes.none
    var escape = Escape.backslash
    var at = At.none
    var hash = Hash.none
    var capitalisedTypes = false
    /// `Cart(…)` is a type being constructed rather than a function being called.
    var capitalisedCallIsType = false
    var regexLiterals = false
    var jsx = false
    var dollarInIdentifiers = false
    /// `const total = (a, b) =>` names a function.
    var arrowFunctionNames = false
    /// `useState<number>(0)` is a call.
    var genericCalls = false
    /// `println!(…)` is a call.
    var macros = false
    var jsonKeys = false
    /// `ptr->field`, `$this->name`: what follows `->` is a member.
    var arrowMembers = false
    var dollarVariables = false
    /// Python: `int` is a type, but in `type=int` the `type` is an argument name.
    var typeWordsYieldToAssignment = false
    var structuredText = false

    init(ignoresCase: Bool = false) {
        words = WordTable(ignoresCase: ignoresCase)
    }

    static func of(_ language: SyntaxLanguage) -> CodeSpec? {
        switch language {
        case .swift: return swift
        case .python: return python
        case .javascript: return javascript
        case .typescript: return typescript
        case .tsx: return tsx
        case .json: return json
        case .structuredText: return structuredTextSpec
        case .go: return go
        case .rust: return rust
        case .c: return c
        case .cpp: return cpp
        case .objc: return objc
        case .java: return java
        case .kotlin: return kotlin
        case .csharp: return csharp
        case .ruby: return ruby
        case .php: return php
        case .sql: return sql
        case .lua: return lua
        default: return nil
        }
    }

    private static let slashes = [U.units("//")]
    private static let slashStar = [(open: U.units("/*"), close: U.units("*/"), nests: false)]

    static let swift: CodeSpec = {
        var s = CodeSpec()
        s.words.add(.keyword, "if else guard switch case default for in while repeat break continue fallthrough return throw try catch do defer import where await as is")
        s.words.add(.storage, """
            func let var class struct enum protocol extension typealias associatedtype init deinit subscript actor operator precedencegroup macro \
            public private fileprivate internal open static final override mutating nonmutating lazy weak unowned dynamic required convenience \
            optional indirect async throws rethrows inout some any nonisolated isolated consuming borrowing package prefix postfix infix \
            get set willSet didSet
            """)
        s.words.add(.constant, "true false nil self Self super")
        s.words.flag("open lazy weak unowned optional required dynamic indirect convenience mutating nonmutating some any nonisolated isolated consuming borrowing package prefix postfix infix get set willSet didSet actor macro", .contextual)
        s.words.flag("func", .declaresFunction)
        s.words.flag("class struct enum protocol extension typealias associatedtype actor", .declaresType)
        s.words.flag("let var", .declaresVariable)
        s.lineComments = slashes
        s.blockComments = [(U.units("/*"), U.units("*/"), true)]
        s.singleQuote = .none
        s.tripleQuotes = true
        s.interpolation = .swift
        s.at = .storage
        s.hash = .swift
        s.capitalisedTypes = true
        s.capitalisedCallIsType = true
        s.dollarInIdentifiers = true // $0, $items
        return s
    }()

    static let python: CodeSpec = {
        var s = CodeSpec()
        s.words.add(.keyword, "if elif else for while break continue return try except finally raise with import from as pass yield await assert del global nonlocal")
        s.words.add(.keyword, "match case", [.lineStart])
        s.words.add(.storage, "def class lambda async and or not in is")
        s.words.add(.constant, "True False None NotImplemented Ellipsis __debug__ self cls")
        s.words.add(.type, "bool bytearray bytes classmethod complex dict float frozenset int list object property set slice staticmethod str tuple type super")
        s.words.flag("def", .declaresFunction)
        s.words.flag("class", .declaresType)
        s.lineComments = [U.units("#")]
        s.tripleQuotes = true
        s.prefixes = .python
        s.at = .lineStartDecorator
        s.capitalisedTypes = true
        s.capitalisedCallIsType = true
        s.typeWordsYieldToAssignment = true
        return s
    }()

    private static func ecmascript(typed: Bool, jsx: Bool) -> CodeSpec {
        var s = CodeSpec()
        s.words.add(.keyword, "if else for while do return break continue switch case default try catch finally throw await yield import export from as with debugger")
        s.words.add(.storage, "function class const let var async new typeof instanceof in of void delete extends static get set")
        if typed {
            s.words.add(.storage, "interface type enum namespace module declare public private protected readonly abstract implements keyof infer is satisfies asserts override accessor unique global")
            s.words.add(.type, "number string boolean any unknown never void object symbol bigint")
            s.words.flag("type interface enum namespace module declare public private protected readonly abstract implements keyof infer is satisfies asserts override accessor unique global", .contextual)
            s.words.flag("interface type enum namespace implements", .declaresType)
            s.genericCalls = true
        }
        s.words.add(.constant, "true false null undefined this super NaN Infinity")
        s.words.add(.type, "console")
        s.words.flag("from as of get set static", .contextual)
        s.words.flag("function", .declaresFunction)
        s.words.flag("class extends new", .declaresType)
        s.words.flag("const let var", .declaresVariable)
        s.lineComments = slashes
        s.blockComments = slashStar
        s.backtick = .template
        s.at = .decorator
        s.capitalisedTypes = true
        s.capitalisedCallIsType = true
        s.regexLiterals = true
        s.jsx = jsx
        s.dollarInIdentifiers = true
        s.arrowFunctionNames = true
        return s
    }

    static let javascript = ecmascript(typed: false, jsx: true)
    static let typescript = ecmascript(typed: true, jsx: false)
    static let tsx = ecmascript(typed: true, jsx: true)

    static let json: CodeSpec = {
        var s = CodeSpec()
        s.words.add(.constant, "true false null")
        s.lineComments = slashes
        s.blockComments = slashStar
        s.singleQuote = .none
        s.jsonKeys = true
        return s
    }()

    static let structuredTextSpec: CodeSpec = {
        var s = CodeSpec(ignoresCase: true)
        s.words.add(.keyword, "if then elsif else end_if case of end_case for to by do end_for while end_while repeat until end_repeat exit continue return jmp")
        s.words.add(.storage, """
            program end_program function end_function function_block end_function_block method end_method property end_property \
            action end_action interface end_interface type end_type struct end_struct union end_union \
            var var_input var_output var_in_out var_global var_temp var_stat var_inst var_external var_config end_var \
            constant retain persistent public private protected internal abstract final extends implements at array pointer reference \
            and or xor not mod and_then or_else
            """)
        s.words.add(.constant, "true false this super")
        s.words.add(.type, """
            bool bit byte word dword lword sint usint int uint dint udint lint ulint real lreal time ltime date ldate time_of_day tod ltod \
            date_and_time dt ldt string wstring char wchar any any_num any_int any_real any_bit pvoid xint uxint xword \
            ton tof tp tonr r_trig f_trig ctu ctd ctud sr rs
            """)
        s.words.flag("function method property action", .declaresFunction)
        s.words.flag("program function_block interface type extends implements", .declaresType)
        s.words.flag("var var_input var_output var_in_out var_global var_temp var_stat var_inst var_external var_config struct union", .opensDeclarations)
        s.words.flag("end_var end_struct end_union", .closesDeclarations)
        s.words.flag("program function function_block method property action interface type", .declarationLine)
        s.words.flag("of to", .typeFollowsInDeclarations)
        s.lineComments = slashes
        s.blockComments = [(U.units("(*"), U.units("*)"), true), (U.units("/*"), U.units("*/"), false)]
        s.escape = .dollar
        s.structuredText = true
        return s
    }()

    static let go: CodeSpec = {
        var s = CodeSpec()
        s.words.add(.keyword, "if else for range switch case default break continue return goto fallthrough select defer go")
        s.words.add(.storage, "func var const type struct interface map chan package import")
        s.words.add(.constant, "true false nil iota")
        s.words.add(.type, "bool byte complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr any comparable")
        s.words.flag("func", .declaresFunction)
        s.words.flag("type", .declaresType)
        s.words.flag("var const", .declaresVariable)
        s.lineComments = slashes
        s.blockComments = slashStar
        s.backtick = .raw
        return s
    }()

    static let rust: CodeSpec = {
        var s = CodeSpec()
        s.words.add(.keyword, "if else match for while loop break continue return in as use where await yield")
        s.words.add(.storage, "fn let mut const static struct enum trait impl type pub crate mod extern unsafe async move ref dyn union")
        s.words.add(.constant, "true false self Self super")
        s.words.add(.type, "i8 i16 i32 i64 i128 isize u8 u16 u32 u64 u128 usize f32 f64 bool char str")
        s.words.flag("fn", .declaresFunction)
        s.words.flag("struct enum trait impl type union", .declaresType)
        s.words.flag("let const static", .declaresVariable)
        s.lineComments = slashes
        s.blockComments = [(U.units("/*"), U.units("*/"), true)]
        s.singleQuote = .rustChar
        s.multilineStrings = true
        s.prefixes = .rust
        s.capitalisedTypes = true
        s.capitalisedCallIsType = true
        s.macros = true
        return s
    }()

    private static func cFamily(cpp: Bool, objc: Bool) -> CodeSpec {
        var s = CodeSpec()
        s.words.add(.keyword, "if else for while do switch case default break continue return goto")
        s.words.add(.storage, "auto char const double enum extern float int long register short signed sizeof static struct typedef union unsigned void volatile inline restrict bool _Bool")
        s.words.add(.type, "size_t ssize_t ptrdiff_t intptr_t uintptr_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t FILE")
        s.words.add(.constant, "true false NULL")
        s.words.flag("struct enum union", .declaresType)
        if cpp {
            s.words.add(.keyword, "try catch throw co_await co_return co_yield")
            s.words.add(.storage, """
                class namespace template typename public private protected virtual override final friend explicit mutable constexpr consteval \
                constinit noexcept operator using new delete decltype static_cast dynamic_cast reinterpret_cast const_cast alignas alignof \
                thread_local concept requires
                """)
            s.words.add(.constant, "nullptr this")
            s.words.flag("class namespace", .declaresType)
            s.capitalisedTypes = true
        }
        if objc {
            s.words.add(.constant, "nil Nil YES NO self super")
            s.words.add(.type, "id instancetype BOOL")
            s.at = .storage
            s.capitalisedTypes = true
        }
        s.lineComments = slashes
        s.blockComments = slashStar
        s.prefixes = .cpp
        s.hash = .preprocessor
        s.arrowMembers = true
        return s
    }

    static let c = cFamily(cpp: false, objc: false)
    static let cpp = cFamily(cpp: true, objc: false)
    static let objc = cFamily(cpp: false, objc: true)

    static let java: CodeSpec = {
        var s = CodeSpec()
        s.words.add(.keyword, "if else for while do switch case default break continue return try catch finally throw yield assert")
        s.words.add(.storage, """
            class interface enum record extends implements public private protected static final abstract native synchronized transient \
            volatile strictfp new var throws sealed permits import package instanceof
            """)
        s.words.add(.type, "void boolean byte char short int long float double")
        s.words.add(.constant, "true false null this super")
        s.words.flag("class interface enum record extends implements new", .declaresType)
        s.words.flag("sealed permits record var", .contextual)
        s.lineComments = slashes
        s.blockComments = slashStar
        s.tripleQuotes = true
        s.at = .type
        s.capitalisedTypes = true
        s.capitalisedCallIsType = true
        return s
    }()

    static let kotlin: CodeSpec = {
        var s = CodeSpec()
        s.words.add(.keyword, "if else when for while do return break continue try catch finally throw import package as is in")
        s.words.add(.storage, """
            fun val var class interface object enum data sealed open abstract override private public protected internal companion inline \
            suspend lateinit const typealias annotation by init constructor get set out reified vararg tailrec operator infix external \
            crossinline noinline expect actual value
            """)
        s.words.add(.constant, "true false null this super")
        s.words.flag("data sealed open companion inline suspend lateinit annotation by init constructor get set out reified vararg tailrec operator infix external crossinline noinline expect actual value", .contextual)
        s.words.flag("fun", .declaresFunction)
        s.words.flag("class interface object typealias", .declaresType)
        s.words.flag("val var", .declaresVariable)
        s.lineComments = slashes
        s.blockComments = [(U.units("/*"), U.units("*/"), true)]
        s.tripleQuotes = true
        s.interpolation = .kotlin
        s.at = .type
        s.capitalisedTypes = true
        s.capitalisedCallIsType = true
        return s
    }()

    static let csharp: CodeSpec = {
        var s = CodeSpec()
        s.words.add(.keyword, "if else for foreach while do switch case default break continue return goto try catch finally throw yield await using when lock")
        s.words.add(.storage, """
            class struct interface enum record namespace public private protected internal static readonly const sealed abstract virtual override \
            new partial async var void bool byte sbyte char decimal double float int uint long ulong short ushort string object dynamic ref out \
            in params get set init event delegate operator implicit explicit extern unsafe fixed checked unchecked sizeof typeof nameof is as where
            """)
        s.words.add(.constant, "true false null this base")
        s.words.flag("partial async var get set init dynamic where when record", .contextual)
        s.words.flag("class struct interface enum record namespace new", .declaresType)
        s.lineComments = slashes
        s.blockComments = slashStar
        s.prefixes = .csharp
        s.hash = .preprocessor
        s.capitalisedTypes = true
        s.capitalisedCallIsType = true
        return s
    }()

    static let ruby: CodeSpec = {
        var s = CodeSpec()
        s.words.add(.keyword, "if elsif else unless case when while until for in do end begin rescue ensure raise return break next redo retry yield then require require_relative include extend and or not")
        s.words.add(.storage, "def class module attr_accessor attr_reader attr_writer private public protected alias undef lambda proc")
        s.words.add(.constant, "true false nil self super __FILE__ __LINE__")
        s.words.flag("def", .declaresFunction)
        s.words.flag("class module", .declaresType)
        s.lineComments = [U.units("#")]
        s.multilineStrings = true
        s.interpolation = .hashBrace
        s.at = .variable
        s.capitalisedTypes = true
        s.capitalisedCallIsType = true
        return s
    }()

    static let php: CodeSpec = {
        var s = CodeSpec(ignoresCase: true)
        s.words.add(.keyword, "if else elseif endif for foreach endforeach while endwhile do switch case default break continue return try catch finally throw yield include include_once require require_once use namespace match as")
        s.words.add(.storage, "function class interface trait enum extends implements public private protected static final abstract const var new clone instanceof global echo print fn readonly")
        s.words.add(.constant, "true false null self parent")
        s.words.flag("function fn", .declaresFunction)
        s.words.flag("class interface trait enum extends implements new", .declaresType)
        s.lineComments = [U.units("//"), U.units("#")]
        s.blockComments = slashStar
        s.multilineStrings = true
        s.capitalisedTypes = true
        s.capitalisedCallIsType = true
        s.dollarVariables = true
        s.arrowMembers = true
        return s
    }()

    static let sql: CodeSpec = {
        var s = CodeSpec(ignoresCase: true)
        s.words.add(.storage, """
            select from where and or not insert into values update set delete create table drop alter add column primary key foreign references \
            index view join inner left right outer full cross on as group by order having limit offset union all distinct case when then else end \
            is like in between exists default constraint unique check returning with recursive begin commit rollback transaction grant revoke \
            truncate if replace trigger procedure function return returns declare asc desc using over partition
            """)
        s.words.add(.storage, "int integer bigint smallint tinyint decimal numeric float real double varchar char text date time timestamp timestamptz boolean bool blob json jsonb uuid serial bigserial")
        s.words.add(.constant, "true false null")
        s.lineComments = [U.units("--")]
        s.blockComments = slashStar
        s.escape = .doubled
        s.multilineStrings = true
        return s
    }()

    static let lua: CodeSpec = {
        var s = CodeSpec()
        s.words.add(.keyword, "if then else elseif end for in while do repeat until break return goto")
        s.words.add(.storage, "function local and or not")
        s.words.add(.constant, "true false nil self")
        s.words.flag("function", .declaresFunction)
        s.blockComments = [(U.units("--[["), U.units("]]"), false)]
        s.lineComments = [U.units("--")]
        return s
    }()
}

/// What the code scanner remembers between tokens.
struct CodeState {
    enum Pending { case none, function, type }
    /// Whether an expression may start here, so `/` begins a regular expression and `<` a JSX element.
    var expressionAllowed = true
    /// The previous token was `.`: the next name is a member, never a keyword.
    var afterDot = false
    var pending = Pending.none
    var lineStart = true
    /// The previous word was `let`, `var` or `const`.
    var afterVariableKeyword = false
    /// Structured Text: inside `VAR … END_VAR` or `STRUCT … END_STRUCT`.
    var inDeclarations = false
    /// Structured Text: on a `FUNCTION …` or `METHOD …` line.
    var onDeclarationLine = false
}

extension Lexer {
    /// Scans code to the end of the region, or until an unmatched `closer` (left in place for the caller),
    /// or the end of the line when `lineOnly` (code inside a one-line string).
    mutating func scanCode(_ spec: CodeSpec, closer: UInt16 = 0, lineOnly: Bool = false) {
        var state = CodeState()
        var depth = 0
        let opener: UInt16 = closer == U.rbrace ? U.lbrace : closer == U.rparen ? U.lparen : 0
        while i < limit {
            let before = i
            let x = c[i]
            if U.isNewline(x) {
                if lineOnly { return }
                i += 1
                state.lineStart = true
                state.onDeclarationLine = false
                continue
            }
            if U.isSpace(x) {
                i += 1
                continue
            }
            if closer != 0 {
                if x == closer {
                    if depth == 0 { return }
                    depth -= 1
                } else if x == opener {
                    depth += 1
                }
            }
            codeStep(spec, &state, x)
            if i <= before { i = before + 1 }
        }
    }

    private mutating func codeStep(_ spec: CodeSpec, _ s: inout CodeState, _ x: UInt16) {
        let lineStart = s.lineStart
        s.lineStart = false
        let start = i

        for open in spec.lineComments where matches(open, at: i) {
            // A Lua block comment starts like a line comment; let the block rule have it.
            if !spec.blockComments.contains(where: { matches($0.open, at: i) }) {
                lineComment()
                return
            }
        }
        for block in spec.blockComments where matches(block.open, at: i) {
            blockComment(open: block.open, close: block.close, nests: block.nests)
            return
        }

        // C#: @"verbatim", $"interpolated {x}", $@"both".
        if spec.prefixes == .csharp && (x == U.at || x == U.dollar) {
            var k = i
            var verbatim = false, interpolates = false
            while k < i + 3, at(k) == U.at || at(k) == U.dollar {
                if at(k) == U.at { verbatim = true } else { interpolates = true }
                k += 1
            }
            if at(k) == U.dquote {
                i = k
                stringLiteral(spec, quote: U.dquote, from: start, interpolates: interpolates, verbatim: verbatim)
                s.expressionAllowed = false
                return
            }
        }

        if x == U.dquote || (x == U.squote && spec.singleQuote != .none) || (x == U.backtick && spec.backtick != .none) {
            if x == U.squote, spec.singleQuote == .rustChar, U.isIdentStart(at(i + 1)), at(i + 2) != U.squote {
                let end = identifierEnd(from: i + 1) // a lifetime or loop label: 'a, 'outer
                emit(i, end, .storage)
                i = end
                return
            }
            if spec.jsonKeys {
                jsonString()
            } else {
                stringLiteral(spec, quote: x, from: i)
            }
            s.expressionAllowed = false
            s.afterDot = false
            s.pending = .none
            return
        }

        if spec.jsonKeys && x == U.minus && U.isDigit(at(i + 1)) {
            emit(i, i + 1, .number) // JSON's negative numbers are one token; the digits merge into it
            i += 1
            number(spec)
            return
        }
        if U.isDigit(x) || (x == U.dot && U.isDigit(at(i + 1)) && s.expressionAllowed && at(i - 1) != U.dot) {
            number(spec)
            s.expressionAllowed = false
            s.afterDot = false
            return
        }

        if U.isIdentStart(x) || (x == U.dollar && spec.dollarInIdentifiers) {
            identifier(spec, &s, lineStart: lineStart)
            return
        }

        switch x {
        case U.at:
            if decorator(spec, lineStart: lineStart) { return }
        case U.hash:
            if hashDirective(spec, &s, lineStart: lineStart) { return }
        case U.slash:
            if spec.regexLiterals && s.expressionAllowed && regex() {
                s.expressionAllowed = false
                return
            }
        case U.lt:
            if spec.jsx && s.expressionAllowed && (U.isIdentStart(at(i + 1)) || at(i + 1) == U.gt) && jsxElement(spec) {
                s.expressionAllowed = false
                return
            }
        case U.dollar:
            if spec.dollarVariables && U.isIdentStart(at(i + 1)) {
                let end = identifierEnd(from: i + 1)
                emit(i, end, .variable)
                i = end
                s.expressionAllowed = false
                s.afterDot = false
                return
            }
        case U.percent:
            // Structured Text direct addresses: %IX0.0, %QW10, %MD4.
            if spec.structuredText, U.isLetter(at(i + 1)) {
                var end = i + 1
                while end < limit, U.isIdentPart(c[end]) || c[end] == U.dot || c[end] == U.star { end += 1 }
                emit(i, end, .variable)
                i = end
                s.expressionAllowed = false
                return
            }
        case U.lbrace:
            // Structured Text pragmas: {attribute 'qualified_only'}
            if spec.structuredText && U.isLetter(at(i + 1)) {
                pragma()
                return
            }
        case U.colon:
            if spec.structuredText && (s.inDeclarations || s.onDeclarationLine) && at(i + 1) != U.eq {
                i += 1
                s.pending = .type
                s.expressionAllowed = true
                return
            }
        default:
            break
        }

        // Plain punctuation.
        i += 1
        s.afterDot = (x == U.dot && at(start - 1) != U.dot && at(i) != U.dot)
            || (spec.arrowMembers && x == U.gt && at(start - 1) == U.minus)
        s.expressionAllowed = !(x == U.rparen || x == U.rbracket)
        if x != U.star { s.pending = .none }
        s.afterVariableKeyword = false
    }

    // MARK: Words

    private mutating func identifier(_ spec: CodeSpec, _ s: inout CodeState, lineStart: Bool) {
        let start = i
        i = identifierEnd(from: i + 1, extra: spec.dollarInIdentifiers ? U.dollar : 0)
        let end = i
        let next = at(i)

        if (next == U.dquote || next == U.squote) && spec.prefixes != .none && spec.prefixes != .csharp, let prefix = stringPrefix(spec.prefixes, start, end) {
            stringLiteral(spec, quote: next, from: start, raw: prefix.raw, interpolates: prefix.interpolates)
            s.expressionAllowed = false
            s.pending = .none
            return
        }
        // Rust raw strings with hashes: r#"…"#, br##"…"##.
        if next == U.hash && spec.prefixes == .rust && U.lower(c[end - 1]) == 114 && end - start <= 2 {
            var k = i
            while at(k) == U.hash { k += 1 }
            if at(k) == U.dquote {
                let hashes = k - i
                i = k
                stringLiteral(spec, quote: U.dquote, from: start, raw: true, hashes: hashes)
                s.expressionAllowed = false
                return
            }
        }
        // Structured Text typed literals: T#5S, TIME#1h2m, INT#16#FF, DT#2024-01-01-12:00.
        if spec.structuredText && next == U.hash && (spec.words.lookup(c, start, end)?.kind == .type || (end - start == 1 && [100, 116].contains(U.lower(c[start])))) {
            var k = i + 1
            while k < limit, U.isIdentPart(c[k]) || c[k] == U.dot || c[k] == U.colon || c[k] == U.minus || c[k] == U.hash { k += 1 }
            emit(start, k, .number)
            i = k
            s.expressionAllowed = false
            return
        }

        let afterDot = s.afterDot
        s.afterDot = false
        s.expressionAllowed = false
        let k = skipSpaces(from: i)
        let following = at(k)

        if afterDot {
            s.pending = .none
            if following == U.lparen {
                emit(start, end, spec.capitalisedCallIsType && isTypeName(start, end) ? .type : .function)
            } else if spec.capitalisedTypes && isTypeName(start, end) {
                emit(start, end, .type)
            }
            return
        }

        if let word = spec.words.lookup(c, start, end), accepts(word, spec: spec, start: start, following: following, after: k, lineStart: lineStart) {
            emit(start, end, word.kind)
            let flags = word.flags
            if flags.contains(.declaresFunction) {
                s.pending = .function
            } else if flags.contains(.declaresType) || (flags.contains(.typeFollowsInDeclarations) && (s.inDeclarations || s.onDeclarationLine)) {
                s.pending = .type
            } else if word.kind != .storage || flags.contains(.declaresVariable) {
                s.pending = .none
            }
            s.afterVariableKeyword = flags.contains(.declaresVariable)
            s.expressionAllowed = word.kind == .keyword || word.kind == .storage
            if flags.contains(.opensDeclarations) { s.inDeclarations = true }
            if flags.contains(.closesDeclarations) { s.inDeclarations = false }
            if flags.contains(.declarationLine) { s.onDeclarationLine = true }
            return
        }

        let pending = s.pending
        s.pending = .none
        let afterVariable = s.afterVariableKeyword
        s.afterVariableKeyword = false

        if pending == .function {
            emit(start, end, .function)
        } else if pending == .type {
            emit(start, end, .type)
        } else if following == U.lparen {
            emit(start, end, spec.capitalisedCallIsType && isTypeName(start, end) ? .type : .function)
        } else if spec.macros && following == U.bang && [U.lparen, U.lbracket, U.lbrace].contains(at(k + 1)) {
            emit(start, k + 1, .function)
            i = k + 1
        } else if spec.genericCalls && following == U.lt && isGenericCall(from: k) {
            emit(start, end, .function)
        } else if spec.capitalisedTypes && isTypeName(start, end) {
            emit(start, end, .type)
        } else if spec.structuredText && isStructuredTextTypeName(start, end) {
            emit(start, end, .type)
        } else if afterVariable && spec.arrowFunctionNames && isFunctionAssignment(from: k) {
            emit(start, end, .function)
        }
    }

    /// Whether a word from the table is acting as that word here, rather than as a name.
    private func accepts(_ word: WordTable.Entry, spec: CodeSpec, start: Int, following: UInt16, after k: Int, lineStart: Bool) -> Bool {
        if word.kind == .type && spec.typeWordsYieldToAssignment && following == U.eq && at(k + 1) != U.eq {
            // `f(type=int)`: an argument name. But `count: int = 3` is an annotation.
            var p = start - 1
            while p >= 0 && U.isSpace(c[p]) { p -= 1 }
            if p >= 0 && (c[p] == U.lparen || c[p] == U.comma || U.isNewline(c[p])) { return false }
        }
        if word.flags.contains(.lineStart) {
            guard lineStart, following != 0, !U.isNewline(following) else { return false }
            // `case (1, 2):` is a pattern, but `match(x)` is a call.
            if following == U.lparen { return word.units.count == 4 }
            return ![U.eq, U.dot, U.comma, U.colon, U.rparen, U.semicolon].contains(following)
        }
        if word.flags.contains(.contextual) {
            return U.isIdentStart(following) || following == U.dquote || following == U.squote || following == U.backtick
                || following == U.lbrace || following == U.star || following == U.at
        }
        return true
    }

    /// `Foo<Bar, Baz[]>(`: a call with explicit type arguments.
    private func isGenericCall(from k: Int) -> Bool {
        var depth = 0
        var j = k
        while j < limit, j < k + 160 {
            let x = c[j]
            if x == U.lt {
                depth += 1
            } else if x == U.gt {
                depth -= 1
                if depth == 0 { return at(skipSpaces(from: j + 1)) == U.lparen }
            } else if !(U.isIdentPart(x) || U.isSpace(x) || x == U.comma || x == U.dot || x == U.lbracket || x == U.rbracket || x == U.pipe || x == U.amp || x == U.question || x == U.dollar) {
                return false
            }
            j += 1
        }
        return false
    }

    /// After `const name`: `= (…) =>`, `= async (…) =>`, `= x =>` or `= function`.
    private func isFunctionAssignment(from k: Int) -> Bool {
        guard at(k) == U.eq, at(k + 1) != U.eq, at(k + 1) != U.gt else { return false }
        var j = skipSpaces(from: k + 1)
        if matches(U.units("async"), at: j), !U.isIdentPart(at(j + 5)) { j = skipSpaces(from: j + 5) }
        if matches(U.units("function"), at: j), !U.isIdentPart(at(j + 8)) { return true }
        if at(j) == U.lparen {
            var depth = 0
            while j < limit, j < k + 400 {
                if c[j] == U.lparen { depth += 1 } else if c[j] == U.rparen {
                    depth -= 1
                    if depth == 0 { break }
                }
                j += 1
            }
            j = skipSpaces(from: j + 1)
            if at(j) == U.colon { // a return type: look for the arrow on the same line
                while j < limit, j < k + 600, !U.isNewline(c[j]), c[j] != U.lbrace, c[j] != U.semicolon {
                    if c[j] == U.eq && at(j + 1) == U.gt { return true }
                    j += 1
                }
                return false
            }
            return at(j) == U.eq && at(j + 1) == U.gt
        }
        if U.isIdentStart(at(j)) {
            j = skipSpaces(from: identifierEnd(from: j))
            return at(j) == U.eq && at(j + 1) == U.gt
        }
        return false
    }

    /// Beckhoff naming: FB_, ST_, E_, I_, T_, U_, DUT_, MC_, GVL_ name types and namespaces.
    private func isStructuredTextTypeName(_ start: Int, _ end: Int) -> Bool {
        var j = start
        while j < end, j < start + 4, U.isUpper(c[j]) { j += 1 }
        guard j > start, j < end, c[j] == U.underscore, j + 1 < end else { return false }
        switch j - start {
        case 1: return [69, 70, 73, 84, 85].contains(c[start]) && c[start] != 70 // E I T U (F_ is a function)
        case 2: return (c[start] == 70 && c[start + 1] == 66) || (c[start] == 83 && c[start + 1] == 84) || (c[start] == 77 && c[start + 1] == 67) // FB ST MC
        case 3: return matches(U.units("DUT"), at: start) || matches(U.units("GVL"), at: start)
        default: return false
        }
    }

    // MARK: Strings

    private struct StringPrefix {
        var raw = false
        var interpolates = false
    }

    private func stringPrefix(_ prefixes: CodeSpec.Prefixes, _ start: Int, _ end: Int) -> StringPrefix? {
        let length = end - start
        guard length <= 3 else { return nil }
        var prefix = StringPrefix()
        for k in start..<end {
            switch (prefixes, U.lower(c[k])) {
            case (.python, 114): prefix.raw = true // r
            case (.python, 102): prefix.interpolates = true // f
            case (.python, 98), (.python, 117), (.python, 116): break // b u t
            case (.rust, 114): prefix.raw = true
            case (.rust, 98): break
            case (.cpp, 117), (.cpp, 56): break // u, u8
            case (.cpp, 108) where c[k] == 76: break // L
            case (.cpp, 117) where c[k] == 85: break // U
            default: return nil
            }
        }
        return prefix
    }

    /// One string literal starting at `start` (its prefix, if any, is `start..<i`); the cursor is on the opening quote.
    mutating func stringLiteral(_ spec: CodeSpec, quote: UInt16, from start: Int, raw: Bool = false, interpolates: Bool = false, hashes: Int = 0, verbatim: Bool = false) {
        var openLength = 1
        var multiline = spec.multilineStrings || verbatim
        // Escapes are coloured; in a Python raw string a backslash still keeps the next quote from closing it.
        var escapes = !raw && !verbatim
        let backslashSkips = raw && spec.prefixes == .python
        var interpolation = CodeSpec.Interpolation.none
        if quote == U.backtick {
            multiline = true
            if spec.backtick == .template { interpolation = .dollarBrace } else { escapes = false }
        } else {
            if spec.tripleQuotes && at(i + 1) == quote && at(i + 2) == quote {
                openLength = 3
                multiline = true
            }
            switch spec.prefixes {
            case .python, .csharp: interpolation = interpolates ? .braces : .none
            default: interpolation = quote == U.dquote ? spec.interpolation : .none
            }
        }

        i += openLength
        var segment = start
        while i < limit {
            let x = c[i]
            if U.isNewline(x) && !multiline { break }
            if x == quote {
                if openLength == 3 {
                    if at(i + 1) == quote && at(i + 2) == quote && at(i + 3) != quote {
                        i += 3
                        if closesWithHashes(hashes) { break }
                        continue
                    }
                    i += 1
                    continue
                }
                if (verbatim || spec.escape == .doubled) && at(i + 1) == quote {
                    i += 2
                    continue
                }
                i += 1
                if closesWithHashes(hashes) { break }
                continue
            }
            if x == U.backslash && backslashSkips {
                i += U.isNewline(at(i + 1)) && !multiline ? 1 : 2
                continue
            }
            if x == U.backslash && (escapes || (hashes > 0 && spec.hash == .swift)) {
                // In a Swift raw string only `\#` escapes.
                var k = i + 1
                if hashes > 0 {
                    var count = 0
                    while count < hashes && at(k) == U.hash { k += 1; count += 1 }
                    if count < hashes { i += 1; continue }
                }
                if interpolation == .swift && at(k) == U.lparen {
                    emit(segment, i, .string)
                    interpolate(spec, openLength: k + 1 - i, closer: U.rparen, lineOnly: !multiline)
                    segment = i
                    continue
                }
                if spec.escape == .backslash || hashes > 0 {
                    emit(segment, i, .string)
                    let end = escapeEnd(from: k)
                    emit(i, end, .escape)
                    i = end
                    segment = i
                    continue
                }
            }
            if x == U.dollar && spec.escape == .dollar && escapes {
                emit(segment, i, .string)
                let end = U.isHexDigit(at(i + 1)) && U.isHexDigit(at(i + 2)) ? i + 3 : min(i + 2, limit)
                emit(i, end, .escape)
                i = end
                segment = i
                continue
            }
            switch interpolation {
            case .dollarBrace where x == U.dollar && at(i + 1) == U.lbrace,
                 .kotlin where x == U.dollar && at(i + 1) == U.lbrace,
                 .hashBrace where x == U.hash && at(i + 1) == U.lbrace:
                emit(segment, i, .string)
                interpolate(spec, openLength: 2, closer: U.rbrace, lineOnly: !multiline)
                segment = i
                continue
            case .kotlin where x == U.dollar && U.isIdentStart(at(i + 1)):
                emit(segment, i, .string)
                let end = identifierEnd(from: i + 1)
                emit(i, end, .interpolation)
                i = end
                segment = i
                continue
            case .braces where x == U.lbrace:
                if at(i + 1) == U.lbrace {
                    i += 2
                    continue
                }
                emit(segment, i, .string)
                interpolate(spec, openLength: 1, closer: U.rbrace, lineOnly: !multiline)
                segment = i
                continue
            default:
                break
            }
            i += 1
        }
        emit(segment, i, .string)
    }

    /// Swift raw strings close with as many `#` as they opened with.
    private mutating func closesWithHashes(_ hashes: Int) -> Bool {
        guard hashes > 0 else { return true }
        var count = 0
        while count < hashes && at(i + count) == U.hash { count += 1 }
        if count == hashes {
            i += count
            return true
        }
        return false
    }

    /// `${ … }`, `\( … )` or `{ … }` inside a string: the delimiters are marked, the inside is scanned as code.
    private mutating func interpolate(_ spec: CodeSpec, openLength: Int, closer: UInt16, lineOnly: Bool) {
        emit(i, i + openLength, .interpolation)
        i += openLength
        if nesting < 8 {
            nesting += 1
            scanCode(spec, closer: closer, lineOnly: lineOnly)
            nesting -= 1
        } else {
            while i < limit, c[i] != closer, !U.isNewline(c[i]) { i += 1 }
        }
        if at(i) == closer {
            emit(i, i + 1, .interpolation)
            i += 1
        }
    }

    /// A JSON string: a key when a colon follows it.
    private mutating func jsonString() {
        let start = i
        var j = i + 1
        while j < limit, c[j] != U.dquote, !U.isNewline(c[j]) {
            j += c[j] == U.backslash ? 2 : 1
        }
        let end = min(j + 1, limit)
        let kind: SyntaxKind = at(skipWhitespace(from: end)) == U.colon ? .key : .string
        var segment = start
        var k = start + 1
        while k < end - 1 {
            if c[k] == U.backslash {
                emit(segment, k, kind)
                let escapeEnd = min(escapeEnd(from: k + 1), end - 1)
                emit(k, escapeEnd, .escape)
                k = max(escapeEnd, k + 1)
                segment = k
            } else {
                k += 1
            }
        }
        emit(segment, end, kind)
        i = end
    }

    // MARK: Numbers, regular expressions, decorators, directives

    private mutating func number(_ spec: CodeSpec) {
        let start = i
        let second = U.lower(at(i + 1))
        if c[i] == 48 && second == 120 && U.isHexDigit(at(i + 2)) { // 0x
            i += 2
            while i < limit, U.isHexDigit(c[i]) || c[i] == U.underscore { i += 1 }
        } else if c[i] == 48 && (second == 98 || second == 111) && U.isDigit(at(i + 2)) { // 0b, 0o
            i += 2
            while i < limit, U.isDigit(c[i]) || c[i] == U.underscore { i += 1 }
        } else {
            while i < limit, U.isDigit(c[i]) || c[i] == U.underscore { i += 1 }
            if at(i) == U.dot && U.isDigit(at(i + 1)) {
                i += 1
                while i < limit, U.isDigit(c[i]) || c[i] == U.underscore { i += 1 }
            }
            if U.lower(at(i)) == 101 && (U.isDigit(at(i + 1)) || ((at(i + 1) == U.plus || at(i + 1) == U.minus) && U.isDigit(at(i + 2)))) {
                i += 2
                while i < limit, U.isDigit(c[i]) { i += 1 }
            }
            if spec.structuredText && at(i) == U.hash { // 16#FF, 2#1010_1010
                i += 1
                while i < limit, U.isHexDigit(c[i]) || c[i] == U.underscore || c[i] == U.dot { i += 1 }
            }
        }
        // Suffixes: 10n, 1.5f, 100u8, 2UL.
        while i < limit, U.isIdentPart(c[i]) { i += 1 }
        emit(start, i, .number)
    }

    /// `/…/flags` where an expression may start. Gives up (and leaves the slash as punctuation) at a line break.
    private mutating func regex() -> Bool {
        var j = i + 1
        var inClass = false
        while j < limit {
            let x = c[j]
            if U.isNewline(x) { return false }
            if x == U.backslash {
                j += 2
                continue
            }
            if x == U.lbracket { inClass = true } else if x == U.rbracket { inClass = false } else if x == U.slash && !inClass { break }
            j += 1
        }
        guard j < limit else { return false }
        j += 1
        while j < limit, U.isLetter(c[j]) { j += 1 }
        emit(i, j, .regex)
        i = j
        return true
    }

    private mutating func decorator(_ spec: CodeSpec, lineStart: Bool) -> Bool {
        let kind: SyntaxKind
        switch spec.at {
        case .none: return false
        case .lineStartDecorator:
            guard lineStart else { return false }
            kind = .decorator
        case .decorator: kind = .decorator
        case .storage: kind = .storage
        case .type: kind = .type
        case .variable: kind = .variable
        }
        var k = i + 1
        if spec.at == .variable && at(k) == U.at { k += 1 } // Ruby @@class_variable
        guard U.isIdentStart(at(k)) else { return false }
        let end = identifierEnd(from: k, extra: kind == .decorator ? U.dot : 0)
        emit(i, end, kind)
        i = end
        return true
    }

    private mutating func hashDirective(_ spec: CodeSpec, _ s: inout CodeState, lineStart: Bool) -> Bool {
        switch spec.hash {
        case .none:
            return false
        case .swift:
            var k = i
            while at(k) == U.hash { k += 1 }
            if at(k) == U.dquote { // raw string: #"…"#
                let start = i
                let hashes = k - i
                i = k
                stringLiteral(spec, quote: U.dquote, from: start, raw: true, hashes: hashes)
                s.expressionAllowed = false
                return true
            }
            guard k == i + 1, U.isIdentStart(at(k)) else { return false }
            let end = identifierEnd(from: k)
            emit(i, end, .keyword)
            i = end
            return true
        case .preprocessor:
            guard lineStart else { return false }
            let k = skipSpaces(from: i + 1)
            guard U.isIdentStart(at(k)) else { return false }
            let end = identifierEnd(from: k)
            emit(i, end, .keyword)
            i = end
            let include = word(k, end, is: U.units("include")) || word(k, end, is: U.units("import"))
            let j = skipSpaces(from: i)
            if include && at(j) == U.lt {
                var close = j + 1
                while close < limit, c[close] != U.gt, !U.isNewline(c[close]) { close += 1 }
                if at(close) == U.gt {
                    emit(j, close + 1, .string)
                    i = close + 1
                }
            }
            s.expressionAllowed = true
            return true
        }
    }

    /// A Structured Text pragma, `{attribute 'name' := 'value'}`, on one line.
    private mutating func pragma() {
        let start = i
        var j = i + 1
        while j < limit, c[j] != U.rbrace, !U.isNewline(c[j]) {
            if c[j] == U.squote || c[j] == U.dquote {
                let quote = c[j]
                emit(start, j, .decorator)
                var k = j + 1
                while k < limit, c[k] != quote, !U.isNewline(c[k]) { k += 1 }
                k = min(k + 1, limit)
                emit(j, k, .string)
                j = k
                continue
            }
            j += 1
        }
        if at(j) == U.rbrace { j += 1 }
        emit(start, j, .decorator)
        i = j
    }
}
