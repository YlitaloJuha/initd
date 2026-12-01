import XCTest

final class SymbolIndexTests: XCTestCase {
    private var root: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("symbol-index-\(UUID().uuidString)")
        try write("src/cart.ts", "export function lineTotal(price: number, quantity: number): number {\n  return price * quantity;\n}\nexport const VAT = 0.24;\n")
        try write("src/components/Cart.tsx", "import { lineTotal } from \"../cart\";\n\nexport function Cart({ items }) {\n  return lineTotal(1, 2);\n}\n")
        try write("mac/Totals.swift", "func lineTotal(price: Double, quantity: Int) -> Double {\n    price * Double(quantity)\n}\n")
        try write("scripts/seed_db.py", "def seed(region):\n    pass\n\nclass Cart:\n    pass\n")
        try write("README.md", "# lineTotal\n")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    private func write(_ path: String, _ text: String) throws {
        let url = root.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private var allPaths: [String] { ["src/cart.ts", "src/components/Cart.tsx", "mac/Totals.swift", "scripts/seed_db.py", "README.md"] }

    func testBuildFindsDefinitionsByName() {
        let index = SymbolIndex.build(root: root, paths: allPaths)
        XCTAssertEqual(index.files.count, 4, "markdown is not code")
        XCTAssertEqual(Set(index.definitions(of: "lineTotal").map(\.path)), ["src/cart.ts", "mac/Totals.swift"])
        XCTAssertEqual(index.definitions(of: "Cart").map(\.path).sorted(), ["scripts/seed_db.py", "src/components/Cart.tsx"])
        XCTAssertTrue(index.hasDefinition("VAT"))
        XCTAssertFalse(index.hasDefinition("price"), "parameters are not declarations")
        XCTAssertEqual(index.filesRead, 4)
    }

    func testRefreshReadsOnlyChangedFiles() throws {
        let first = SymbolIndex.build(root: root, paths: allPaths)
        // A different size, so the change is seen even within the file system's date resolution.
        try write("src/cart.ts", "export function lineTotal(price: number) { return price; }\nexport function grandTotal() {}\n")
        let second = SymbolIndex.build(root: root, paths: allPaths, previous: first)
        XCTAssertEqual(second.filesRead, 1)
        XCTAssertTrue(second.hasDefinition("grandTotal"))
        XCTAssertFalse(second.hasDefinition("VAT"))
        XCTAssertTrue(second.hasDefinition("seed"), "unchanged files keep their symbols")

        try FileManager.default.removeItem(at: root.appendingPathComponent("scripts/seed_db.py"))
        let third = second.updating(["scripts/seed_db.py"])
        XCTAssertFalse(third.hasDefinition("seed"), "a deleted file's symbols go")
        XCTAssertTrue(third.hasDefinition("grandTotal"))
    }

    func testFuzzySearchRanksNamesThenKinds() {
        let index = SymbolIndex.build(root: root, paths: allPaths)
        let names = index.search("cart", limit: 10).map { "\($0.hit.symbol.name) \($0.hit.path)" }
        XCTAssertEqual(names.first, "Cart scripts/seed_db.py", "an exact name first; a type before a function of the same name")
        XCTAssertTrue(names.contains("Cart src/components/Cart.tsx"))
        let total = index.search("lt", limit: 10)
        XCTAssertEqual(total.first?.hit.symbol.name, "lineTotal")
        XCTAssertFalse(total.first?.match.positions.isEmpty ?? true, "positions are given for marking")
        XCTAssertTrue(index.search("", limit: 10).isEmpty)
    }

    func testDefinitionsPreferTheSameLanguageAndFolder() {
        let index = SymbolIndex.build(root: root, paths: allPaths)
        let fromComponent = DefinitionRanking.rank(index.definitions(of: "lineTotal"), from: "src/components/Cart.tsx")
        XCTAssertEqual(fromComponent.map(\.path), ["src/cart.ts"], "a TypeScript call never means the Swift function")
        let fromSwift = DefinitionRanking.rank(index.definitions(of: "lineTotal"), from: "mac/View.swift")
        XCTAssertEqual(fromSwift.map(\.path), ["mac/Totals.swift"])
        let fromMarkdown = DefinitionRanking.rank(index.definitions(of: "lineTotal"), from: "docs/notes.md")
        XCTAssertEqual(fromMarkdown.count, 2, "a file in no language keeps every candidate")
    }

    func testNearestFolderAndOwnFileComeFirst() {
        func hit(_ path: String, _ kind: CodeSymbol.Kind = .function, line: Int = 1) -> SymbolHit {
            SymbolHit(path: path, symbol: CodeSymbol(name: "load", kind: kind, line: line, column: 0), language: .script)
        }
        let ranked = DefinitionRanking.rank([hit("lib/a/load.ts"), hit("src/api/load.ts"), hit("src/api/client.ts", line: 9), hit("src/load.ts", .type)],
                                            from: "src/api/client.ts")
        XCTAssertEqual(ranked.map(\.path), ["src/api/client.ts", "src/api/load.ts", "src/load.ts", "lib/a/load.ts"])
    }

    func testLocalsNearestAboveFirst() {
        let symbols = CodeSymbols.symbols(in: "func a() {\n    let x = 1\n}\nfunc b() {\n    let x = 2\n    print(x)\n}\n", fileName: "f.swift", locals: true)
        let ranked = DefinitionRanking.local("x", in: symbols, path: "f.swift", language: .swift, before: 6)
        XCTAssertEqual(ranked.map(\.symbol.line), [5, 2])
    }

    func testStoreBuildsOnceAndUpdatesFiles() async throws {
        let store = SymbolIndexStore()
        // Not a git repo: the file list walks the folder.
        let index = await store.index(for: root, skipping: [], maxAge: 60)
        XCTAssertTrue(index.hasDefinition("lineTotal"))
        let again = await store.index(for: root, skipping: [], maxAge: 60)
        XCTAssertTrue(index === again)
        try write("src/new.ts", "export function freshOne() {}\n")
        await store.update(root: root, skipping: [], files: [root.appendingPathComponent("src/new.ts").standardizedFileURL.path])
        let updated = await store.cached(for: root, skipping: [])
        XCTAssertTrue(updated?.hasDefinition("freshOne") ?? false)
    }

    func testStoreIndexesUntrackedFilesOfAGitRepo() async throws {
        guard Subprocess.run(["git", "init", "-q"], in: root).status == 0 else { throw XCTSkip("git is not available") }
        _ = Subprocess.run(["git", "add", "src/cart.ts"], in: root)
        _ = Subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", "first"], in: root)
        try write("src/legacy/totals.ts", "export function legacyTotal() {}\n")
        let index = await SymbolIndexStore().index(for: root, skipping: [], maxAge: 60)
        XCTAssertTrue(index.hasDefinition("lineTotal"))
        XCTAssertTrue(index.hasDefinition("legacyTotal"), "a file Claude has just written, not yet in git, is indexed from the first build")
    }

    func testBuildSpeedOnAThousandFiles() throws {
        var paths: [String] = []
        let body = (0..<40).map { "export function batch\($0)(lines: Line[]): number {\n  const net = lines.length;\n  return net;\n}\n" }.joined()
        for n in 0..<1_000 {
            let path = "gen/f\(n).ts"
            try write(path, body)
            paths.append(path)
        }
        let started = Date()
        let index = SymbolIndex.build(root: root, paths: paths)
        let seconds = Date().timeIntervalSince(started)
        XCTAssertEqual(index.symbolCount, 40_000)
        XCTAssertLessThan(seconds, 2, "a thousand files (160,000 lines) read in well under two seconds")
        let lookup = Date()
        for _ in 0..<1_000 { _ = index.definitions(of: "batch7") }
        XCTAssertLessThan(Date().timeIntervalSince(lookup), 0.5)
        let search = Date()
        _ = index.search("bt7", limit: 50)
        XCTAssertLessThan(Date().timeIntervalSince(search), 0.1)
    }
}
