import XCTest

/// The syntax tokeniser behind the file viewer's colours. Each test pins a case that was wrong in the old
/// regex highlighter or a tricky spot of one language.
final class TokenizerTests: XCTestCase {
    // MARK: Helpers

    private func tokens(_ source: String, _ language: SyntaxLanguage) -> [(text: String, kind: SyntaxKind)] {
        let text = source as NSString
        return Tokenizer.tokens(in: source, language: language).map { (text.substring(with: $0.range), $0.kind) }
    }

    /// The kind of the token that is exactly `piece` (its first occurrence), or nil when `piece` is not one token.
    private func kind(of piece: String, in source: String, _ language: SyntaxLanguage, occurrence: Int = 0, file: StaticString = #filePath, line: UInt = #line) -> SyntaxKind? {
        let all = tokens(source, language)
        let matches = all.filter { $0.text == piece }
        return matches.count > occurrence ? matches[occurrence].kind : nil
    }

    /// The kind of the token that covers all of `piece`'s first occurrence (adjacent runs of one kind merge).
    private func kind(covering piece: String, in source: String, _ language: SyntaxLanguage) -> SyntaxKind? {
        let range = (source as NSString).range(of: piece)
        return Tokenizer.tokens(in: source, language: language).first { NSIntersectionRange($0.range, range) == range }?.kind
    }

    /// Asserts that `piece` is not inside any token: it is left in the plain text colour.
    private func assertPlain(_ piece: String, in source: String, _ language: SyntaxLanguage, file: StaticString = #filePath, line: UInt = #line) {
        let range = (source as NSString).range(of: piece)
        XCTAssertNotEqual(range.location, NSNotFound, "sample lacks \(piece)", file: file, line: line)
        for token in Tokenizer.tokens(in: source, language: language) where NSIntersectionRange(token.range, range).length > 0 {
            XCTFail("\(piece.debugDescription) is coloured as \(token.kind)", file: file, line: line)
        }
    }

    private func assertInvariants(_ source: String, _ language: SyntaxLanguage, file: StaticString = #filePath, line: UInt = #line) {
        let length = (source as NSString).length
        var end = 0
        for token in Tokenizer.tokens(in: source, language: language) {
            XCTAssertGreaterThan(token.length, 0, file: file, line: line)
            XCTAssertGreaterThanOrEqual(token.location, end, "tokens overlap or are out of order in \(language)", file: file, line: line)
            end = token.end
        }
        XCTAssertLessThanOrEqual(end, length, file: file, line: line)
    }

    // MARK: The cases the old highlighter got wrong

    func testURLInsideAStringIsNotAComment() {
        let source = #"fetch("http://localhost:8000/orders") // load orders"#
        XCTAssertEqual(kind(of: #""http://localhost:8000/orders""#, in: source, .typescript), .string)
        XCTAssertEqual(kind(of: "// load orders", in: source, .typescript), .comment)
        XCTAssertEqual(kind(of: "fetch", in: source, .typescript), .function)
    }

    func testHashInsideAPythonStringIsNotAComment() {
        let source = #"label = "a #b"  # c"#
        XCTAssertEqual(kind(of: #""a #b""#, in: source, .python), .string)
        XCTAssertEqual(kind(of: "# c", in: source, .python), .comment)
    }

    func testPythonTripleQuotedStringOverThreeLines() {
        let source = "x = \"\"\"one\n'two' # not a comment\nthree\"\"\"\ny = 1"
        XCTAssertEqual(kind(of: "\"\"\"one\n'two' # not a comment\nthree\"\"\"", in: source, .python), .string)
        XCTAssertEqual(kind(of: "1", in: source, .python), .number)
    }

    func testExportFunctionSeparatesControlStorageFunctionAndType() {
        let source = "export function lineTotal(price: number): number {\n  return Math.round(price * 100) / 100;\n}"
        XCTAssertEqual(kind(of: "export", in: source, .typescript), .keyword)
        XCTAssertEqual(kind(of: "function", in: source, .typescript), .storage)
        XCTAssertEqual(kind(of: "lineTotal", in: source, .typescript), .function)
        XCTAssertEqual(kind(of: "number", in: source, .typescript), .type)
        XCTAssertEqual(kind(of: "return", in: source, .typescript), .keyword)
        XCTAssertEqual(kind(of: "Math", in: source, .typescript), .type)
        XCTAssertEqual(kind(of: "round", in: source, .typescript), .function)
        assertPlain("price", in: source, .typescript)
    }

    func testJSONKeysAndValues() {
        let source = #"{ "name": "demo", "private": true, "n": -2.5e3, "url": "http://x//y \"q\"" }"#
        XCTAssertEqual(kind(of: #""name""#, in: source, .json), .key)
        XCTAssertEqual(kind(of: #""demo""#, in: source, .json), .string)
        XCTAssertEqual(kind(of: "true", in: source, .json), .constant)
        XCTAssertEqual(kind(of: "-2.5e3", in: source, .json), .number)
        XCTAssertEqual(kind(of: #"\""#, in: source, .json), .escape)
        XCTAssertEqual(kind(of: #""url""#, in: source, .json), .key)
    }

    func testYAMLKeysAndValues() {
        let source = "port: 8000\nregion: eu # where\nurl: http://example.com/a#b\nfeatures:\n  - rounding: per-item\n  enabled: true\n"
        XCTAssertEqual(kind(of: "port", in: source, .yaml), .tag)
        XCTAssertEqual(kind(of: "8000", in: source, .yaml), .number)
        XCTAssertEqual(kind(of: "eu", in: source, .yaml), .attributeValue)
        XCTAssertEqual(kind(of: "# where", in: source, .yaml), .comment)
        XCTAssertEqual(kind(of: "http://example.com/a#b", in: source, .yaml), .attributeValue)
        XCTAssertEqual(kind(of: "rounding", in: source, .yaml), .tag)
        XCTAssertEqual(kind(of: "true", in: source, .yaml), .constant)
    }

    func testSwiftAttribute() {
        let source = "@MainActor\nfinal class Cart: ObservableObject {\n    @Published private(set) var items: [Item] = []\n}"
        XCTAssertEqual(kind(of: "@MainActor", in: source, .swift), .storage)
        XCTAssertEqual(kind(of: "@Published", in: source, .swift), .storage)
        XCTAssertEqual(kind(of: "Cart", in: source, .swift), .type)
        XCTAssertEqual(kind(of: "Item", in: source, .swift), .type)
    }

    func testPythonKeywordArgumentIsNotAKeyword() {
        let source = #"parser.add_argument("--orders", type=int, default=20)"#
        assertPlain("type", in: source, .python)
        assertPlain("default", in: source, .python)
        XCTAssertEqual(kind(of: "int", in: source, .python), .type)
        XCTAssertEqual(kind(of: "add_argument", in: source, .python), .function)
        // An annotation with a default keeps its type.
        XCTAssertEqual(kind(of: "int", in: "def f(count: int = 3): pass", .python), .type)
    }

    // MARK: TypeScript and JavaScript

    func testRegularExpressionAgainstDivision() {
        let source = "const re = /\"[a-z]+\"\\//gi;\nconst ratio = total / count / 2;"
        XCTAssertEqual(kind(of: "/\"[a-z]+\"\\//gi", in: source, .typescript), .regex)
        assertPlain("total / count / ", in: source, .typescript)
    }

    func testTemplateLiteralInterpolatesCode() {
        let source = "const msg = `total ${lineTotal(1, `x${n}`)} // not a comment`;"
        XCTAssertEqual(kind(of: "`total ", in: source, .typescript), .string)
        XCTAssertEqual(kind(of: "${", in: source, .typescript), .interpolation)
        XCTAssertEqual(kind(of: "lineTotal", in: source, .typescript), .function)
        XCTAssertEqual(kind(of: "1", in: source, .typescript), .number)
        XCTAssertEqual(kind(of: " // not a comment`", in: source, .typescript), .string)
        XCTAssertNil(tokens(source, .typescript).first { $0.kind == .comment })
    }

    func testContextualKeywordsStayNamesWhenUsedAsNames() {
        let source = "type Order = { type: string };\nconst from = map.get(key);\nimport { a as b } from \"x\";"
        XCTAssertEqual(kind(of: "type", in: source, .typescript), .storage)
        XCTAssertEqual(kind(of: "Order", in: source, .typescript), .type)
        XCTAssertEqual(tokens(source, .typescript).filter { $0.text == "type" }.count, 1) // `{ type: string }` is a key
        XCTAssertEqual(kind(of: "get", in: source, .typescript), .function)
        XCTAssertEqual(kind(of: "as", in: source, .typescript), .keyword)
        XCTAssertEqual(kind(of: "from", in: source, .typescript, occurrence: 0), .keyword)
    }

    func testArrowFunctionNameAndClassParts() {
        let source = "const add = (a: number, b: number): number => a + b;\nclass Cart extends Base implements Shop {}\nconst cart = new Cart();"
        XCTAssertEqual(kind(of: "add", in: source, .typescript), .function)
        XCTAssertEqual(kind(of: "Base", in: source, .typescript), .type)
        XCTAssertEqual(kind(of: "Shop", in: source, .typescript), .type)
        XCTAssertEqual(kind(of: "new", in: source, .typescript), .storage)
        assertPlain("cart", in: source, .typescript)
    }

    func testDecorator() {
        XCTAssertEqual(kind(of: "@Component", in: "@Component({ selector: \"x\" })\nclass A {}", .typescript), .decorator)
    }

    func testJSXTextIsNotCode() {
        let source = "return (\n  <h2 className=\"t\" onClick={() => go(1)}>Don't stop: {total}</h2>\n);\nconst ok = a < b;"
        XCTAssertEqual(kind(of: "h2", in: source, .tsx), .tag)
        XCTAssertEqual(kind(of: "className", in: source, .tsx), .property)
        XCTAssertEqual(kind(of: "\"t\"", in: source, .tsx), .string)
        XCTAssertEqual(kind(of: "go", in: source, .tsx), .function)
        assertPlain("Don't stop: ", in: source, .tsx)
        assertPlain("a < b", in: source, .tsx)
        XCTAssertEqual(kind(of: "</", in: source, .tsx), .tagPunctuation)
    }

    func testJSXComponentsAndTypeParameters() {
        let source = "const pick = <T,>(xs: T[]) => xs[0];\nconst el = <Items.List items={items} />;"
        XCTAssertNil(tokens(source, .tsx).first { $0.kind == .tag })
        XCTAssertEqual(kind(of: "Items.List", in: source, .tsx), .type)
        // Plain TypeScript has no JSX: `<T>` is a type argument.
        XCTAssertNil(tokens("const x = <T>y;", .typescript).first { $0.kind == .tagPunctuation })
    }

    // MARK: Python

    func testPythonFStringsDecoratorsAndSoftKeywords() {
        let source = """
            @app.route("/x")
            def main(self):
                match command:
                    case "go":
                        pass
                match = re.match(r"\\d+\\"", text)
                print(f"seeded {args.orders:>4} {{literal}} for {name}")
            """
        XCTAssertEqual(kind(of: "@app.route", in: source, .python), .decorator)
        XCTAssertEqual(kind(of: "main", in: source, .python), .function)
        XCTAssertEqual(kind(of: "self", in: source, .python), .constant)
        XCTAssertEqual(kind(of: "match", in: source, .python, occurrence: 0), .keyword)
        XCTAssertEqual(kind(of: "case", in: source, .python), .keyword)
        XCTAssertEqual(kind(of: "match", in: source, .python, occurrence: 1), .function) // re.match(
        XCTAssertEqual(tokens(source, .python).filter { $0.text == "match" }.count, 2) // `match =` is a name
        XCTAssertEqual(kind(of: #"r"\d+\"""#, in: source, .python), .string)
        XCTAssertEqual(kind(of: "{", in: source, .python), .interpolation)
        XCTAssertEqual(kind(of: " {{literal}} for ", in: source, .python), .string)
    }

    func testPythonOperatorsAndConstants() {
        let source = "if x is not None and y in items:\n    return True"
        for word in ["is", "not", "and", "in"] { XCTAssertEqual(kind(of: word, in: source, .python), .storage, word) }
        XCTAssertEqual(kind(of: "None", in: source, .python), .constant)
        XCTAssertEqual(kind(of: "if", in: source, .python), .keyword)
    }

    // MARK: Swift

    func testSwiftStringsComments() {
        let source = ##"""
            let url = "http://localhost:8000/orders" // load
            let raw = #"a "quoted" \(not) \#(count)"#
            let line = "Total: \(total(of: items))"
            /* outer /* nested */ still */ let after = 1
            #if DEBUG
            #endif
            """##
        XCTAssertEqual(kind(of: #""http://localhost:8000/orders""#, in: source, .swift), .string)
        XCTAssertEqual(kind(of: "// load", in: source, .swift), .comment)
        XCTAssertEqual(kind(of: #"#"a "quoted" \(not) "#, in: source, .swift), .string)
        XCTAssertEqual(kind(of: ##"\#("##, in: source, .swift), .interpolation)
        XCTAssertEqual(kind(of: #"\("#, in: source, .swift), .interpolation)
        XCTAssertEqual(kind(of: "total", in: source, .swift), .function)
        XCTAssertEqual(kind(of: "/* outer /* nested */ still */", in: source, .swift), .comment)
        XCTAssertEqual(kind(of: "1", in: source, .swift), .number)
        XCTAssertEqual(kind(of: "#if", in: source, .swift), .keyword)
    }

    func testSwiftContextualKeywords() {
        let source = "var count: Int {\n    get { items.count }\n}\nlet window = open(url)\nlet some = 1"
        XCTAssertEqual(kind(of: "get", in: source, .swift), .storage)
        XCTAssertEqual(kind(of: "open", in: source, .swift), .function)
        assertPlain("some", in: source, .swift)
    }

    // MARK: Shell

    func testShell() {
        let source = """
            #!/bin/sh
            export PORT=8000
            echo "Serving on http://localhost:$PORT for ${REGION}" # note
            url=http://x#notcomment
            npm run build --file="$f" -v
            cat <<EOF > out.txt
            Region: $REGION
            EOF
            deploy() { local target=$1; }
            """
        XCTAssertEqual(kind(of: "#!/bin/sh", in: source, .shell), .comment)
        XCTAssertEqual(kind(of: "export", in: source, .shell), .storage)
        XCTAssertEqual(kind(of: "PORT", in: source, .shell), .variable)
        XCTAssertEqual(kind(of: "echo", in: source, .shell), .function)
        XCTAssertEqual(kind(of: "$PORT", in: source, .shell), .variable)
        XCTAssertEqual(kind(of: "${REGION}", in: source, .shell), .variable)
        XCTAssertEqual(kind(of: "# note", in: source, .shell), .comment)
        XCTAssertEqual(kind(of: "http://x#notcomment", in: source, .shell), .string)
        XCTAssertEqual(kind(of: "npm", in: source, .shell), .function)
        XCTAssertEqual(kind(of: "run", in: source, .shell), .string)
        XCTAssertEqual(kind(of: "--file=", in: source, .shell), .constant)
        XCTAssertEqual(kind(of: "-v", in: source, .shell), .constant)
        XCTAssertEqual(kind(of: "Region: $REGION\nEOF", in: source, .shell), .string)
        XCTAssertEqual(kind(of: "deploy", in: source, .shell), .function)
        XCTAssertEqual(kind(of: "target", in: source, .shell), .variable)
    }

    func testShellLoopsAndCases() {
        let source = "for f in src/*.ts; do\n  echo $f\ndone\ncase \"$x\" in\n  eu|us) echo ok ;;\nesac"
        XCTAssertEqual(kind(of: "for", in: source, .shell), .keyword)
        XCTAssertEqual(kind(of: "in", in: source, .shell, occurrence: 0), .keyword)
        XCTAssertEqual(kind(of: "in", in: source, .shell, occurrence: 1), .keyword)
        assertPlain("eu|us)", in: source, .shell)
        XCTAssertEqual(kind(of: "esac", in: source, .shell), .keyword)
    }

    // MARK: Markup and styles

    func testCSS() {
        let source = ":root { --ink: #1f1f1f; }\n.cart > li:hover { color: var(--ink); background: url(http://x//y.png); margin: 0 auto !important; }\n@media (max-width: 600px) { .a { display: none } }"
        XCTAssertEqual(kind(of: ":root", in: source, .css), .selector)
        XCTAssertEqual(kind(of: "--ink", in: source, .css), .property)
        XCTAssertEqual(kind(of: "#1f1f1f", in: source, .css), .value)
        XCTAssertEqual(kind(of: ".cart", in: source, .css), .selector)
        XCTAssertEqual(kind(of: "color", in: source, .css), .property)
        XCTAssertEqual(kind(of: "var", in: source, .css), .function)
        XCTAssertEqual(kind(of: "http://x//y.png", in: source, .css), .string)
        XCTAssertNil(tokens(source, .css).first { $0.kind == .comment })
        XCTAssertEqual(kind(of: "auto", in: source, .css), .value)
        XCTAssertEqual(kind(of: "!important", in: source, .css), .storage)
        XCTAssertEqual(kind(of: "@media", in: source, .css), .keyword)
        XCTAssertEqual(kind(of: "600px", in: source, .css), .number)
    }

    func testHTMLEmbedsScriptAndStyle() {
        let source = "<!-- page -->\n<body class=main data-id='7'>\n<p>Don't &amp; go</p>\n<script>const u = \"http://x\"; // c\n</script>\n<style>.a { color: red }</style>\n</body>"
        XCTAssertEqual(kind(of: "<!-- page -->", in: source, .html), .comment)
        XCTAssertEqual(kind(of: "body", in: source, .html), .tag)
        XCTAssertEqual(kind(of: "class", in: source, .html), .property)
        XCTAssertEqual(kind(of: "main", in: source, .html), .attributeValue)
        XCTAssertEqual(kind(of: "'7'", in: source, .html), .attributeValue)
        XCTAssertEqual(kind(of: "&amp;", in: source, .html), .constant)
        assertPlain("Don't ", in: source, .html)
        XCTAssertEqual(kind(of: "const", in: source, .html), .storage)
        XCTAssertEqual(kind(of: "// c", in: source, .html), .comment)
        XCTAssertEqual(kind(of: ".a", in: source, .html), .selector)
        XCTAssertEqual(kind(of: "color", in: source, .html), .property)
    }

    func testMarkdownSource() {
        let source = "---\ntitle: Guide\n---\n\n# Working\n\nRead `src/cart.ts`, **never** *prod* or snake_case_name; see [docs](a.md).\n\n- item\n> quote\n\n```ts\nconst url = \"http://x\"; // c\n```\n"
        XCTAssertEqual(kind(of: "title", in: source, .markdown), .tag)
        XCTAssertEqual(kind(of: "# Working", in: source, .markdown), .heading)
        XCTAssertEqual(kind(of: "`src/cart.ts`", in: source, .markdown), .string)
        XCTAssertEqual(kind(of: "**never**", in: source, .markdown), .strong)
        XCTAssertEqual(kind(of: "*prod*", in: source, .markdown), .emphasis)
        assertPlain("snake_case_name", in: source, .markdown)
        XCTAssertEqual(kind(of: "docs", in: source, .markdown), .string)
        XCTAssertEqual(kind(of: "-", in: source, .markdown), .listMarker)
        XCTAssertEqual(kind(of: "const", in: source, .markdown), .storage)
        XCTAssertEqual(kind(of: "// c", in: source, .markdown), .comment)
    }

    func testMakefile() {
        let source = "PORT ?= 8000\nSOURCES := $(wildcard src/*.ts)\n.PHONY: dev\n\ndev: $(SOURCES)\n\t@echo \"Serving on $(PORT)\" # note\n\tsh serve.sh $@ $$HOME\nifeq ($(OS),Darwin)\nendif\n"
        XCTAssertEqual(kind(of: "PORT", in: source, .makefile), .variable)
        XCTAssertEqual(kind(of: "$(wildcard", in: source, .makefile), .function)
        XCTAssertEqual(kind(of: ".PHONY", in: source, .makefile), .function)
        XCTAssertEqual(kind(of: "dev", in: source, .makefile), .function) // the rule; `dev` after `.PHONY:` is plain
        XCTAssertEqual(kind(of: "$(SOURCES)", in: source, .makefile), .variable)
        XCTAssertEqual(kind(of: "$(PORT)", in: source, .makefile), .variable)
        XCTAssertEqual(kind(of: "# note", in: source, .makefile), .comment)
        XCTAssertEqual(kind(of: "$@", in: source, .makefile), .constant)
        XCTAssertEqual(kind(of: "ifeq", in: source, .makefile), .keyword)
    }

    // MARK: Structured Text (TwinCAT)

    func testStructuredText() {
        let source = """
            FUNCTION_BLOCK FB_Conveyor EXTENDS FB_Base
            VAR_INPUT
                bEnable : BOOL; // start
                tDelay  : TIME := T#2S500MS; (* spin (* nested *) up *)
                nMask   : WORD := 16#FF_00;
                fbMotor : FB_Motor;
                aSpeeds : ARRAY[1..10] OF LREAL;
                sName   : STRING(80) := 'Belt $'A$' // not a comment';
            END_VAR
            fbTimer(IN := bEnable AND NOT bFault, PT := tDelay);
            case eState of
                1: nCount := nCount + 1;
            end_case
            """
        let st = SyntaxLanguage.structuredText
        XCTAssertEqual(kind(of: "FUNCTION_BLOCK", in: source, st), .storage)
        XCTAssertEqual(kind(of: "FB_Conveyor", in: source, st), .type)
        XCTAssertEqual(kind(of: "BOOL", in: source, st), .type)
        XCTAssertEqual(kind(of: "// start", in: source, st), .comment)
        XCTAssertEqual(kind(of: "T#2S500MS", in: source, st), .number)
        XCTAssertEqual(kind(of: "(* spin (* nested *) up *)", in: source, st), .comment)
        XCTAssertEqual(kind(of: "16#FF_00", in: source, st), .number)
        XCTAssertEqual(kind(of: "FB_Motor", in: source, st), .type)
        XCTAssertEqual(kind(of: "LREAL", in: source, st), .type)
        XCTAssertEqual(kind(of: "10", in: source, st), .number)
        XCTAssertEqual(kind(of: "$'", in: source, st), .escape)
        XCTAssertEqual(kind(of: " // not a comment'", in: source, st), .string)
        XCTAssertEqual(kind(of: "fbTimer", in: source, st), .function)
        XCTAssertEqual(kind(of: "AND", in: source, st), .storage)
        XCTAssertEqual(kind(of: "case", in: source, st), .keyword) // keywords ignore case
        XCTAssertEqual(kind(of: "end_case", in: source, st), .keyword)
        assertPlain("nCount", in: source, st) // a CASE label's colon does not make a type
    }

    func testTwinCATFileColoursTheStructuredTextInsideItsXML() {
        let source = "<?xml version=\"1.0\"?>\n<POU Name=\"FB_A\">\n<Declaration><![CDATA[FUNCTION_BLOCK FB_A\nVAR\n  n : INT; // count\nEND_VAR\n]]></Declaration>\n</POU>"
        XCTAssertEqual(kind(of: "POU", in: source, .twincat), .tag)
        XCTAssertEqual(kind(of: "\"FB_A\"", in: source, .twincat), .attributeValue)
        XCTAssertEqual(kind(covering: "<![CDATA[", in: source, .twincat), .tagPunctuation)
        XCTAssertEqual(kind(of: "FUNCTION_BLOCK", in: source, .twincat), .storage)
        XCTAssertEqual(kind(of: "INT", in: source, .twincat), .type)
        XCTAssertEqual(kind(of: "// count", in: source, .twincat), .comment)
        XCTAssertEqual(kind(covering: "]]>", in: source, .twincat), .tagPunctuation)
    }

    // MARK: Detection

    func testLanguageDetection() {
        let cases: [(String, SyntaxLanguage?)] = [
            ("cart.ts", .typescript), ("Cart.tsx", .tsx), ("app.jsx", .javascript), ("seed_db.py", .python), ("View.swift", .swift),
            ("package.json", .json), ("ci.yml", .yaml), ("serve.sh", .shell), ("Makefile", .makefile), ("rules.mk", .makefile),
            ("README.md", .markdown), ("tokens.css", .css), ("index.html", .html), ("Info.plist", .xml), ("FB_Conveyor.TcPOU", .twincat),
            ("GVL_Main.TcGVL", .twincat), ("main.st", .structuredText), ("Dockerfile", .dockerfile), (".env.local", .ini),
            ("pyproject.toml", .toml), (".gitignore", .hashComments), ("orders.csv", nil), ("notes.txt", nil), ("LICENSE", nil),
        ]
        for (name, language) in cases { XCTAssertEqual(SyntaxLanguage.detect(fileName: name), language, name) }
        XCTAssertEqual(SyntaxLanguage.detect(fileName: "deploy", firstLine: "#!/usr/bin/env bash"), .shell)
        XCTAssertEqual(SyntaxLanguage.detect(fileName: "tool", firstLine: "#!/usr/bin/env python3"), .python)
        XCTAssertEqual(SyntaxLanguage.fromFence("ts"), .typescript)
        XCTAssertEqual(SyntaxLanguage.fromFence("python title=\"x\""), .python)
        XCTAssertEqual(SyntaxLanguage.fromFence("bash"), .shell)
        XCTAssertEqual(SyntaxLanguage.fromFence("iecst"), .structuredText)
        XCTAssertNil(SyntaxLanguage.fromFence(""))
        XCTAssertNil(SyntaxLanguage.fromFence("text"))
    }

    // MARK: Robustness and speed

    func testEveryLanguageKeepsTokensOrderedAndInBounds() {
        let samples = [
            "let x = \"unterminated\nfunc f() { /* open comment",
            "`template ${ unclosed\n<div attr={ <span>'",
            "\"\"\"never closed\n# x",
            "<<EOF\nbody without end",
            "key: [a, {b: c}, \"d\"] # e\n  - |\n    text\n",
            "a { b: c; } @media x { .y { z } } /* end",
            "<!-- x --><a href='q'><script>if (a < b) {}</script>",
            "IF x THEN (* (* *) END_IF 'str$",
            "😀 identifiers ünïcode = \"ok\" // done\r\nnext line\r\n",
        ]
        for language in SyntaxLanguage.allCases {
            for sample in samples { assertInvariants(sample, language) }
        }
    }

    func testRandomInputAlwaysFinishes() {
        var generator = SplitMix(seed: 42)
        let alphabet = Array("abcXYZ019 _\t\n\r\"'`/\\*#$@{}()[]<>=:;,.!|&-+%?~^")
        for language in SyntaxLanguage.allCases {
            for _ in 0..<40 {
                let length = Int(generator.next() % 400)
                let text = String((0..<length).map { _ in alphabet[Int(generator.next() % UInt64(alphabet.count))] })
                assertInvariants(text, language)
            }
        }
    }

    /// The tokeniser runs off the main thread, but it still has to keep up with large files. Generous bounds:
    /// this is the Debug build; the timings are printed for the record.
    func testLargeFilesTokeniseQuickly() {
        let block = """
            import { lineTotal } from "../cart"; // shared helpers
            /** Totals for one order. See http://localhost:8000/docs */
            export async function orderTotal(order: Order, rate = 0.24): Promise<number> {
              const lines = order.items.map((item) => lineTotal(item.price, item.quantity));
              const net = lines.reduce((sum, value) => sum + value, 0);
              if (net > 1_000 && /bulk/i.test(order.note)) { console.log(`bulk order ${order.id}`); }
              return Math.round(net * (1 + rate) * 100) / 100;
            }

            """
        for lines in [3_000, 20_000] {
            let text = String(repeating: block, count: lines / 10)
            let start = Date()
            let tokens = Tokenizer.tokens(in: text, language: .typescript)
            let seconds = Date().timeIntervalSince(start)
            print("Tokenised \(lines) lines (\(text.utf16.count / 1024) KB) of TypeScript into \(tokens.count) tokens in \(Int(seconds * 1000)) ms")
            XCTAssertGreaterThan(tokens.count, lines * 3)
            XCTAssertLessThan(seconds, lines == 3_000 ? 2 : 10)
        }
    }

    func testLineIndex() {
        let index = LineIndex("one\ntwo\r\nthree\rfour\n")
        XCTAssertEqual(index.starts, [0, 4, 9, 15, 20])
        XCTAssertEqual(index.lineCount(length: 20), 4)
        XCTAssertEqual(index.line(containing: 0), 0)
        XCTAssertEqual(index.line(containing: 3), 0)
        XCTAssertEqual(index.line(containing: 4), 1)
        XCTAssertEqual(index.line(containing: 14), 2)
        XCTAssertEqual(index.line(containing: 19), 3)
        XCTAssertEqual(LineIndex("no break").lineCount(length: 8), 1)
        XCTAssertEqual(LineIndex("").lineCount(length: 0), 1)
    }
}

/// A small deterministic random generator, so the random-input test is the same on every run.
private struct SplitMix {
    var state: UInt64
    init(seed: UInt64) { state = seed }
    mutating func next() -> UInt64 {
        state &+= 0x9E3779B97F4A7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58476D1CE4E5B9
        z = (z ^ (z >> 27)) &* 0x94D049BB133111EB
        return z ^ (z >> 31)
    }
}
