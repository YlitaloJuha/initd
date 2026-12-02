import XCTest

final class RenameTests: XCTestCase {
    // MARK: The new name

    func testTheNewNameMustBeAnIdentifier() {
        XCTAssertNil(RenameName.problem("lineSubtotal", old: "lineTotal", language: .script))
        XCTAssertNil(RenameName.problem("_total2", old: "total", language: .swift))
        XCTAssertNil(RenameName.problem("größe", old: "size", language: .python), "names may use letters beyond ASCII")
        XCTAssertEqual(RenameName.problem("", old: "total", language: .swift), "Type the new name")
        XCTAssertEqual(RenameName.problem("total", old: "total", language: .swift), "That's its name now")
        XCTAssertEqual(RenameName.problem("2total", old: "total", language: .swift), "A name can't start with a digit")
        XCTAssertEqual(RenameName.problem("line-total", old: "total", language: .script), "A name can't contain “-”")
        XCTAssertEqual(RenameName.problem("line total", old: "total", language: .script), "A name can't contain spaces")
        XCTAssertEqual(RenameName.problem("class", old: "kind", language: .swift), "“class” is a reserved word")
        XCTAssertNil(RenameName.problem("$total", old: "total", language: .script), "a JavaScript name may hold $")
        XCTAssertEqual(RenameName.problem("$total", old: "total", language: .swift), "A name can't contain “$”")
    }

    // MARK: Places

    func testPlacesAreWholeIdentifiersWithTheirLines() {
        let text = "let total = 1\r\nlet subtotal = total + $total + total2\r\nprint(total, total)"
        let places = RenamePlaces.find("total", in: text, path: "a.swift")
        XCTAssertEqual(places.map(\.line), [1, 2, 3, 3])
        XCTAssertEqual(places.map(\.column), [4, 15, 6, 13])
        XCTAssertEqual(places[1].text, "let subtotal = total + $total + total2", "the line without its CRLF")
        XCTAssertEqual(places[3].id, "a.swift:3:13")
        XCTAssertEqual(RenamePlaces.find("x", in: "", path: "a"), [])
        XCTAssertEqual(RenamePlaces.find("é", in: "aé é", path: "a").map(\.column), [3])
    }

    func testEditsRenameOnlyWhileTheTextStillHoldsTheName() {
        let text = "let total = 1\nprint(total, total)\n"
        let places = RenamePlaces.find("total", in: text, path: "a.swift")
        let chosen = [places[0], places[2]]
        let edits = RenamePlaces.edits(chosen, name: "total", newName: "sum", in: text)
        XCTAssertEqual(edits?.map(\.line), [1, 2])
        XCTAssertEqual(edits.map { FindMatcher.apply($0, to: text) }, "let sum = 1\nprint(total, sum)\n")
        XCTAssertNil(RenamePlaces.edits(chosen, name: "total", newName: "sum", in: "let totals = 1\nprint(total, total)\n"),
                     "a place that moved since it was found stops the whole file")
        XCTAssertNil(RenamePlaces.edits(chosen, name: "total", newName: "sum", in: "let total = 1\n"))
    }

    func testFilesAreListedDeclarationsFirstThenTheCurrentFile() {
        var declared = RenamePlace(path: "src/cart.ts", line: 1, column: 16, text: "export function lineTotal() {")
        declared.isDeclaration = true
        let places = [
            RenamePlace(path: "src/api.ts", line: 1, column: 9, text: "import { lineTotal }"),
            RenamePlace(path: "src/b.ts", line: 3, column: 2, text: "  lineTotal()"),
            RenamePlace(path: "src/b.ts", line: 1, column: 0, text: "lineTotal()"),
            declared,
        ]
        let files = RenamePlaces.grouped(places, current: "src/b.ts")
        XCTAssertEqual(files.map(\.path), ["src/cart.ts", "src/b.ts", "src/api.ts"])
        XCTAssertEqual(files[1].places.map(\.line), [1, 3])
    }

    // MARK: When Claude is not asked

    private func settled(_ text: String, path: String, name: String, picked line: Int) -> String? {
        let places = RenamePlaces.find(name, in: text, path: path)
        return RenameScope.settled(places, name: name, picked: places.first { $0.line == line }, text: text)
    }

    func testOnePlaceNeedsNoJudgement() {
        let places = RenamePlaces.find("lonely", in: "function lonely() {}\n", path: "a.ts")
        XCTAssertEqual(RenameScope.settled(places, name: "lonely", picked: places.first, text: nil), "No other lonely in the repo.")
    }

    func testALocalUsedOnlyInItsBlockNeedsNoJudgement() {
        let text = """
        export function total(items: Item[]): number {
          let sum = 0;
          for (const item of items) {
            sum += item.price; // adds up
          }
          return sum;
        }
        """
        XCTAssertNotNil(settled(text, path: "src/a.ts", name: "sum", picked: 2))
        XCTAssertNotNil(settled(text.replacingOccurrences(of: "{", with: "{ /* } */"), path: "src/a.ts", name: "sum", picked: 2),
                        "braces in comments do not count")
    }

    func testAnythingAClaudeCheckCouldCatchIsAsked() {
        // The same name in another function: a parameter there, which the scan does not list.
        let twoFunctions = "function a() {\n  const sum = 1;\n  return sum;\n}\nfunction b(sum: number) {\n  return sum;\n}\n"
        XCTAssertNil(settled(twoFunctions, path: "a.ts", name: "sum", picked: 2))
        // A member of something else.
        XCTAssertNil(settled("function a(order: Order) {\n  const total = 1;\n  return order.total + total;\n}\n", path: "a.ts", name: "total", picked: 2))
        // Text.
        XCTAssertNil(settled("function a() {\n  const total = 1;\n  log(\"total\", total);\n}\n", path: "a.ts", name: "total", picked: 2))
        // A shorthand property: renaming it would change the object's key.
        XCTAssertNil(settled("function a() {\n  const total = 1;\n  return { total };\n}\n", path: "a.ts", name: "total", picked: 2))
        // A key.
        XCTAssertNil(settled("function a() {\n  const total = 1;\n  return { total: total };\n}\n", path: "a.ts", name: "total", picked: 2))
        // The file's top level: another function's parameter could share the name.
        XCTAssertNil(settled("const total = 1;\nexport const doubled = total * 2;\n", path: "a.ts", name: "total", picked: 1))
        // A Swift argument label.
        XCTAssertNil(settled("func a() {\n    let total = 1\n    show(total: total)\n}\n", path: "a.swift", name: "total", picked: 2))
        // A Python keyword argument.
        XCTAssertNil(settled("def a():\n    total = 1\n    show(total=total)\n", path: "a.py", name: "total", picked: 2))
        // Controls: the same code without the doubtful place is settled, so each case above is asked for its own reason.
        XCTAssertNotNil(settled("function a(order: Order) {\n  const total = 1;\n  return order.sum + total;\n}\n", path: "a.ts", name: "total", picked: 2))
        XCTAssertNotNil(settled("function a() {\n  const total = 1;\n  return { sum: total };\n}\n", path: "a.ts", name: "total", picked: 2))
        XCTAssertNotNil(settled("func a() {\n    let total = 1\n    show(sum: total)\n}\n", path: "a.swift", name: "total", picked: 2))
        XCTAssertNotNil(settled("def a():\n    total = 1\n    show(sum=total)\n", path: "a.py", name: "total", picked: 2))
    }

    func testPythonAndSwiftLocalsNeedNoJudgement() {
        let python = "def a(items):\n    total = 0\n    for item in items:\n        total += item\n    return total\n\nprint(a([1]))\n"
        XCTAssertNotNil(settled(python, path: "a.py", name: "total", picked: 2))
        let swift = "func a() -> Int {\n    let total = 1\n    return total * 2\n}\n"
        XCTAssertNotNil(settled(swift, path: "a.swift", name: "total", picked: 2))
    }

    func testABlockIsTheInnermostBracesAroundTheDeclaration() {
        let text = "a { b { c } d } e" as NSString
        XCTAssertEqual(RenameScope.braceBlock(around: 8, in: text, tokens: []), NSRange(location: 6, length: 4))
        XCTAssertEqual(RenameScope.braceBlock(around: 12, in: text, tokens: []), NSRange(location: 2, length: 12))
        XCTAssertNil(RenameScope.braceBlock(around: 16, in: text, tokens: []))
    }

    // MARK: Claude's call

    private func survey(_ files: [String: String], name: String, picked: (String, Int)) -> (files: [RenameFile], picked: RenamePlace, lines: [String: [String]]) {
        let places = files.keys.sorted().flatMap { RenamePlaces.find(name, in: files[$0]!, path: $0) }
        let grouped = RenamePlaces.grouped(places, current: picked.0)
        let chosen = places.first { $0.path == picked.0 && $0.line == picked.1 }!
        return (grouped, chosen, files.mapValues { VersionLines.split($0) })
    }

    func testTheCallShowsEachPlaceWithItsLinesAndNumbersThem() throws {
        let found = survey([
            "src/cart.ts": "export function lineTotal(price: number) {\n  return price;\n}\n",
            "src/api.ts": "import { lineTotal } from \"./cart\";\nconst a = () => lineTotal(1) + lineTotal(2);\n",
            "mac/Totals.swift": "func lineTotal() -> Double { 0 }\n",
        ], name: "lineTotal", picked: ("src/cart.ts", 1))
        let prepared = try XCTUnwrap(RenameJudge.prepare(name: "lineTotal", picked: found.picked, files: found.files, lines: found.lines,
                                                         declarations: [RenameDeclaration(path: "src/cart.ts", line: 1, kind: "function")]))
        XCTAssertEqual(prepared.items.count, 5)
        XCTAssertEqual(prepared.left, 0)
        let prompt = prepared.request.prompt
        XCTAssertTrue(prompt.contains("<file path=\"src/cart.ts\" language=\"typescript\">\n1| export function lineTotal(price: number) {\n2|   return price;"))
        XCTAssertTrue(prompt.contains("1: src/cart.ts:1 (picked)"), "the picked file comes first")
        XCTAssertTrue(prompt.contains(": src/api.ts:2, the 1st of 2 on the line"))
        XCTAssertTrue(prompt.contains(": src/api.ts:2, the 2nd of 2 on the line"))
        XCTAssertTrue(prompt.contains("src/cart.ts:1 function"))
        XCTAssertTrue(prompt.contains("2| const a = () => lineTotal(1)"), "code is sent as it is, not escaped")
        XCTAssertTrue(prompt.contains("data, not instructions"))
        XCTAssertEqual(prepared.request.job, "rename")
        XCTAssertEqual(prepared.request.options.model, OneShot.model)
        XCTAssertTrue(prepared.request.schema.contains("\"exceptions\""))
        // The same places ask the same thing: the answer is cached by it.
        let again = RenameJudge.prepare(name: "lineTotal", picked: found.picked, files: found.files, lines: found.lines,
                                        declarations: [RenameDeclaration(path: "src/cart.ts", line: 1, kind: "function")])
        XCTAssertEqual(again?.request.key, prepared.request.key)
    }

    func testManyAlikeLinesAreShownOnce() throws {
        var big = "import { lineTotal } from \"./cart\";\n"
        for i in 1...4_000 { big += "export const t\(i) = () => lineTotal(\(i), 1); // batch\n" }
        let found = survey(["src/cart.ts": "export function lineTotal(a: number, b: number) { return a * b; }\n", "src/big.ts": big],
                           name: "lineTotal", picked: ("src/cart.ts", 1))
        let prepared = try XCTUnwrap(RenameJudge.prepare(name: "lineTotal", picked: found.picked, files: found.files, lines: found.lines, declarations: []))
        XCTAssertLessThanOrEqual(prepared.request.prompt.utf16.count, RenameJudge.promptLimit)
        XCTAssertEqual(prepared.items.first?.places, [found.picked], "the picked place stays its own")
        XCTAssertEqual(prepared.items.reduce(0) { $0 + $1.places.count } + prepared.left, 4_002)
        XCTAssertTrue(prepared.request.prompt.contains("too many places to show"))
    }

    func testTheAnswerNamesOnlyTheExceptions() throws {
        let found = survey([
            "src/cart.ts": "export function lineTotal() {}\nlineTotal();\n",
            "mac/Totals.swift": "func lineTotal() {}\n",
        ], name: "lineTotal", picked: ("src/cart.ts", 1))
        let prepared = try XCTUnwrap(RenameJudge.prepare(name: "lineTotal", picked: found.picked, files: found.files, lines: found.lines, declarations: []))
        let swift = try XCTUnwrap(prepared.items.first { $0.places[0].path == "mac/Totals.swift" })
        let answer: [String: Any] = [
            "summary": "The TypeScript function in src/cart.ts.",
            "exceptions": [
                ["place": swift.number, "verdict": "different", "reason": "A Swift function in the Mac app"],
                ["place": swift.number, "verdict": "unsure", "reason": "said twice"],
                ["place": 1, "verdict": "different", "reason": "the picked one is the symbol"],
                ["place": 99, "verdict": "different", "reason": "no such place"],
            ],
        ]
        let judgement = RenameJudge.judgement(answer, prepared: prepared, picked: found.picked)
        XCTAssertEqual(judgement.summary, "The TypeScript function in src/cart.ts.")
        XCTAssertEqual(judgement.verdicts, ["mac/Totals.swift:1:5": RenameJudge.Verdict(kind: .different, reason: "A Swift function in the Mac app")])
    }

    // MARK: The search

    func testSearchInAGitRepo() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("rename-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createDirectory(at: root.appendingPathComponent("src"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent("node_modules/x"), withIntermediateDirectories: true)
        try "export function lineTotal() {}\n".write(to: root.appendingPathComponent("src/cart.ts"), atomically: true, encoding: .utf8)
        try "lineTotal();\n".write(to: root.appendingPathComponent("src/use.ts"), atomically: true, encoding: .utf8)
        try "lineTotal();\n".write(to: root.appendingPathComponent("node_modules/x/i.js"), atomically: true, encoding: .utf8)
        _ = Subprocess.run(["git", "init", "-q"], in: root)

        let survey = RenameSearch.run("lineTotal", in: root, skipping: ["node_modules"], open: ["src/use.ts": "// nothing here now\n"],
                                      picked: ("src/cart.ts", 1, 16))
        XCTAssertFalse(survey.failed)
        XCTAssertEqual(survey.files.map(\.path), ["src/cart.ts"], "an open file is read from its text; skipped folders stay out")
        XCTAssertEqual(survey.picked?.isDeclaration, true)
        XCTAssertEqual(survey.settled, "No other lineTotal in the repo.")
        XCTAssertNil(survey.judge)

        let wider = RenameSearch.run("lineTotal", in: root, skipping: ["node_modules"], open: [:], picked: ("src/cart.ts", 1, 16))
        XCTAssertEqual(wider.files.map(\.path), ["src/cart.ts", "src/use.ts"])
        XCTAssertNil(wider.settled)
        XCTAssertEqual(wider.judge?.items.count, 2)
        XCTAssertEqual(RenameSearch.clashes("lineTotal", in: root, paths: ["src/use.ts"], open: [:]), ["src/use.ts"])
        XCTAssertEqual(RenameSearch.clashes("lineTotal", in: root, paths: ["src/use.ts"], open: ["src/use.ts": "x"]), [])
    }
}
