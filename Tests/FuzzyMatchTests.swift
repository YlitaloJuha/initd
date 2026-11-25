import XCTest

/// What ⌘K puts first. The paths are this app's own and the fixture's demo repo.
final class FuzzyMatchTests: XCTestCase {
    private let thisRepo = [
        "CLAUDE.md",
        "Sources/App/AppDelegate.swift",
        "Sources/App/Attention.swift",
        "Sources/App/Components.swift",
        "Sources/App/MainMenu.swift",
        "Sources/App/MainWindowController+Chat.swift",
        "Sources/App/MainWindowController+Files.swift",
        "Sources/App/MainWindowController+Git.swift",
        "Sources/App/MainWindowController+LaunchOptions.swift",
        "Sources/App/MainWindowController+Palette.swift",
        "Sources/App/MainWindowController.swift",
        "Sources/App/Palette.swift",
        "Sources/App/Tokens.swift",
        "Sources/Chat/ChatViewController.swift",
        "Sources/Chat/ComposerView.swift",
        "Sources/Chat/Markdown.swift",
        "Sources/Core/Schematic.swift",
        "Sources/Files/FileViewController.swift",
        "Sources/Workspace/CatchUp.swift",
        "Sources/Workspace/WorkspaceStore.swift",
        "Tests/TokenUsageTests.swift",
        "scripts/build.sh",
        "scripts/windows.swift",
    ]

    private let demo = [
        "Makefile", "README.md", "CLAUDE.md", "config/settings.yml", "data/orders.csv", "docs/architecture.md", "docs/guide.md",
        "notes.md", "package.json", "scripts/backfill.py", "scripts/seed_db.py", "scripts/serve.sh",
        "src/cart.ts", "src/components/Cart.tsx", "src/styles/tokens.css", "tests/test_seed.py", "tests/test_cart.py",
    ]

    private func files(_ query: String, in paths: [String], limit: Int = 50) -> [String] {
        FileList(root: URL(fileURLWithPath: "/tmp"), paths: paths).search(query, limit: limit).map(\.path)
    }

    private func tier(_ query: String, _ title: String) -> FuzzyMatch.Tier? {
        FuzzyMatch.match(FuzzyMatch.Pattern(query), title)?.tier
    }

    // MARK: The orderings people notice

    func testMwcFindsTheMainWindowControllerFirst() {
        XCTAssertEqual(files("mwc", in: thisRepo).first, "Sources/App/MainWindowController.swift")
    }

    func testChatPutsTheFileNamedChatAboveScatteredLetters() {
        let found = files("chat", in: thisRepo)
        XCTAssertEqual(found.first, "Sources/Chat/ChatViewController.swift")
        let chat = found.firstIndex(of: "Sources/Chat/ChatViewController.swift")!
        let scattered = found.firstIndex(of: "Sources/Core/Schematic.swift")!
        XCTAssertLessThan(chat, scattered)
        // A name with Chat as a later word comes after the name that starts with it, before scattered letters.
        let later = found.firstIndex(of: "Sources/App/MainWindowController+Chat.swift")!
        XCTAssertLessThan(chat, later)
        XCTAssertLessThan(later, scattered)
    }

    func testCartPutsTheExactNamesFirstTheShorterOneFirst() {
        let found = files("cart", in: demo)
        XCTAssertEqual(Array(found.prefix(2)), ["src/cart.ts", "src/components/Cart.tsx"])
        XCTAssertEqual(found.firstIndex(of: "tests/test_cart.py"), 2)
    }

    func testACapitalInTheQueryPrefersTheSameCase() {
        XCTAssertEqual(files("Cart", in: demo).first, "src/components/Cart.tsx")
    }

    func testAbbreviationsFindTheirFiles() {
        XCTAssertEqual(files("sdb", in: demo).first, "scripts/seed_db.py")
        XCTAssertTrue(files("rdm", in: demo).contains("README.md"))
        XCTAssertEqual(files("arch", in: demo).first, "docs/architecture.md")
    }

    func testASpaceMayStandForNothingOrForPunctuation() {
        XCTAssertEqual(files("main window", in: thisRepo).first, "Sources/App/MainWindowController.swift")
        XCTAssertEqual(files("seed db", in: demo).first, "scripts/seed_db.py")
        XCTAssertEqual(tier("pull req", "Pull Requests"), .prefix)
    }

    func testFolderWordsThenANameRankByTheName() {
        XCTAssertEqual(files("src cart", in: demo).first, "src/cart.ts")
        XCTAssertEqual(files("comp cart", in: demo).first, "src/components/Cart.tsx")
        XCTAssertEqual(files("app pal", in: thisRepo).first, "Sources/App/Palette.swift")
        let match = FuzzyMatch.matchFile(FuzzyMatch.Pattern("comp cart"), path: "src/components/Cart.tsx")
        XCTAssertEqual(match?.tier, .exact)
        XCTAssertEqual(match?.positions, [4, 5, 6, 7, 15, 16, 17, 18])
    }

    func testWordsInAnyOrderStillMatch() {
        XCTAssertEqual(files("cart test", in: demo).first, "tests/test_cart.py")
    }

    func testASlashMatchesThePath() {
        XCTAssertEqual(files("src/cart", in: demo).first, "src/cart.ts")
        XCTAssertEqual(files("comp/cart", in: demo).first, "src/components/Cart.tsx")
    }

    func testFoldersMatchOnlyWhenTheNameDoesNot() {
        let found = FileList(root: URL(fileURLWithPath: "/tmp"), paths: demo).search("styles", limit: 10)
        XCTAssertEqual(found.first?.path, "src/styles/tokens.css")
        XCTAssertEqual(found.first?.match.tier, .path)
    }

    // MARK: Tiers

    func testTiersAreOrderedAsDocumented() {
        XCTAssertEqual(tier("commit", "Commit"), .exact)
        XCTAssertEqual(tier("tog", "Toggle Sidebar"), .prefix)
        XCTAssertEqual(tier("side", "Toggle Sidebar"), .wordStarts)
        XCTAssertEqual(tier("ts", "Toggle Sidebar"), .wordStarts)
        XCTAssertEqual(tier("ggle", "Toggle Sidebar"), .substring)
        XCTAssertEqual(tier("tgsb", "Toggle Sidebar"), .scattered)
        XCTAssertNil(tier("xyz", "Toggle Sidebar"))
        // Letters scattered across a sentence are a coincidence, not a match.
        XCTAssertNil(tier("cart", "Add an app icon and an editor extension icon"))
        let tiers: [FuzzyMatch.Tier] = [.exact, .prefix, .wordStarts, .substring, .scattered, .path]
        XCTAssertEqual(tiers, tiers.sorted(by: >))
    }

    func testCamelCaseDigitsAndAcronymsStartWords() {
        XCTAssertEqual(tier("vc", "ChatViewController"), .wordStarts)
        XCTAssertEqual(tier("hp", "HTMLParser"), .wordStarts)
        XCTAssertEqual(tier("p", "HTMLParser"), .wordStarts)
        XCTAssertEqual(tier("v2", "apiV2"), .wordStarts)
    }

    func testAFileNameWithoutItsExtensionIsAnExactMatch() {
        XCTAssertEqual(FuzzyMatch.matchFile(FuzzyMatch.Pattern("cart"), path: "src/cart.ts")?.tier, .exact)
        XCTAssertEqual(FuzzyMatch.matchFile(FuzzyMatch.Pattern("cart.ts"), path: "src/cart.ts")?.tier, .exact)
        XCTAssertEqual(FuzzyMatch.matchFile(FuzzyMatch.Pattern(".gitignore"), path: ".gitignore")?.tier, .exact)
    }

    // MARK: Positions, for highlighting

    func testPositionsAreTheMatchedCharacters() {
        XCTAssertEqual(FuzzyMatch.match(FuzzyMatch.Pattern("mwc"), "MainWindowController")?.positions, [0, 4, 10])
        XCTAssertEqual(FuzzyMatch.match(FuzzyMatch.Pattern("side"), "Toggle Sidebar")?.positions, [7, 8, 9, 10])
        // Positions in a file are offsets in its whole path.
        XCTAssertEqual(FuzzyMatch.matchFile(FuzzyMatch.Pattern("cart"), path: "src/cart.ts")?.positions, [4, 5, 6, 7])
    }

    func testPositionsAreUTF8Offsets() {
        let match = FuzzyMatch.match(FuzzyMatch.Pattern("rn"), "Café Run")
        XCTAssertEqual(match?.positions, [6, 8])
    }

    // MARK: Determinism

    func testEqualMatchesAreOrderedTheSameEveryTime() {
        let paths = ["b/index.ts", "a/index.ts", "c/index.ts", "a/Index.ts", "index.ts", "z/y/index.ts"]
        let first = files("index", in: paths)
        // The shorter path, then the alphabet (ignoring case, then with it).
        XCTAssertEqual(first, ["index.ts", "a/Index.ts", "a/index.ts", "b/index.ts", "c/index.ts", "z/y/index.ts"])
        for _ in 0..<100 {
            XCTAssertEqual(files("index", in: paths.shuffled()), first)
        }
    }
}
