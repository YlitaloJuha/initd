import AppKit
import XCTest

/// The name-to-icon rules: special names win over extensions, the last extension decides, case does not matter,
/// and only Claude's own files are orange.
final class FileKindsTests: XCTestCase {
    private func kind(_ name: String, directory: Bool = false, expanded: Bool = false, parent: String? = nil) -> FileKind {
        FileKind.of(name: name, isDirectory: directory, isExpanded: expanded, parent: parent)
    }

    private func assertSymbol(_ name: String, _ symbol: String, _ tint: FileKind.Tint, file: StaticString = #filePath, line: UInt = #line) {
        let found = kind(name)
        XCTAssertEqual(found.symbol, symbol, name, file: file, line: line)
        XCTAssertEqual(found.tint, tint, name, file: file, line: line)
    }

    private func assertTile(_ name: String, _ letters: String, _ tint: FileKind.Tint, file: StaticString = #filePath, line: UInt = #line) {
        let found = kind(name)
        XCTAssertEqual(found.letters, letters, name, file: file, line: line)
        XCTAssertEqual(found.tint, tint, name, file: file, line: line)
    }

    func testSpecialNames() {
        assertSymbol("README.md", "info.circle", .blue)
        assertSymbol("readme", "info.circle", .blue)
        assertSymbol("LICENSE", "checkmark.seal", .yellow)
        assertSymbol("LICENCE.txt", "checkmark.seal", .yellow)
        assertSymbol("LICENSE-MIT", "checkmark.seal", .yellow)
        assertSymbol("CHANGELOG.md", "clock.arrow.circlepath", .blue)
        assertSymbol("package.json", "shippingbox", .yellow)
        assertSymbol("Package.swift", "shippingbox", .amber)
        assertSymbol("pyproject.toml", "shippingbox", .blue)
        assertSymbol("requirements-dev.txt", "shippingbox", .blue)
        assertSymbol("Makefile", "hammer", .amber)
        assertSymbol("build.mk", "hammer", .amber)
        assertSymbol("Dockerfile", "square.stack.3d.up", .blue)
        assertSymbol("Dockerfile.dev", "square.stack.3d.up", .blue)
        assertSymbol("docker-compose.yml", "square.stack.3d.up", .blue)
        assertSymbol(".gitignore", "arrow.triangle.branch", .slate)
        assertSymbol(".gitattributes", "arrow.triangle.branch", .slate)
        assertSymbol(".env", "key", .slate)
        assertSymbol(".env.local", "key", .slate)
        assertSymbol("tsconfig.json", "gearshape", .slate)
        assertSymbol("tsconfig.build.json", "gearshape", .slate)
        assertSymbol(".pre-commit-config.yaml", "gearshape", .slate)
        assertSymbol("yarn.lock", "lock", .neutral)
        assertSymbol("package-lock.json", "lock", .neutral)
        assertSymbol("Package.resolved", "lock", .neutral)
    }

    func testOnlyClaudesOwnFilesAreAccent() {
        for name in ["CLAUDE.md", "claude.md", "CLAUDE.local.md", "AGENTS.md", "SKILL.md"] {
            XCTAssertEqual(kind(name).tint, .accent, name)
            XCTAssertEqual(kind(name).symbol, "sparkle", name)
        }
        XCTAssertEqual(kind(".claude", directory: true).tint, .accent)
        XCTAssertEqual(kind("skills", directory: true, parent: ".claude").tint, .accent)
        XCTAssertEqual(kind("skills", directory: true, parent: "src").tint, .neutral)
        XCTAssertEqual(kind("settings.json", parent: ".claude").tint, .yellow, "files inside .claude keep their own type")
        // Nothing reached through an extension or another special name is orange.
        let samples = ["a.py", "a.ts", "a.swift", "a.html", "a.rs", "a.kt", "a.json", "Makefile", "README.md", "x.unknown", "a.TcPOU", "a.st"]
        for name in samples { XCTAssertNotEqual(kind(name).tint, .accent, name) }
    }

    func testLanguages() {
        assertTile("seed_db.py", "Py", .blue)
        assertTile("cart.ts", "TS", .blue)
        assertTile("foo.test.ts", "TS", .blue)
        assertTile("index.d.ts", "TS", .blue)
        assertTile("main.js", "JS", .yellow)
        assertTile("guide.md", "MD", .blue)
        assertTile("util.c", "C", .blue)
        assertTile("core.cpp", "C+", .blue)
        assertTile("core.h", "H", .purple)
        assertTile("main.go", "Go", .blue)
        assertSymbol("Cart.tsx", "atom", .blue)
        assertSymbol("Cart.jsx", "atom", .yellow)
        assertSymbol("App.swift", "swift", .amber)
        assertSymbol("data.json", "curlybraces", .yellow)
        assertSymbol("ci.yml", "list.bullet.indent", .purple)
        assertSymbol("ruff.toml", "gearshape", .slate)
        assertSymbol("Cargo.toml", "shippingbox", .amber)
        assertSymbol("serve.sh", "terminal", .green)
        assertSymbol("tokens.css", "paintbrush", .blue)
        assertSymbol("index.html", "chevron.left.forwardslash.chevron.right", .amber)
        assertSymbol("schema.sql", "cylinder", .pink)
    }

    func testTwinCAT() {
        assertTile("MAIN.TcPOU", "ST", .red)
        assertTile("FB_Axis.tcpou", "ST", .red)
        assertTile("logic.st", "ST", .red)
        assertSymbol("GVL_IO.TcGVL", "globe", .red)
        assertSymbol("ST_Recipe.TcDUT", "list.bullet.rectangle", .red)
        assertSymbol("PlcTask.TcTTO", "timer", .red)
        assertSymbol("Machine.tsproj", "cpu", .red)
        assertSymbol("Machine.plcproj", "cpu", .red)
        XCTAssertEqual(kind("MAIN.TcPOU").language, "Structured Text")
    }

    func testCaseAndExtensionRules() {
        XCTAssertEqual(kind("SEED.PY"), kind("seed.py"))
        XCTAssertEqual(kind("archive.tar.gz").symbol, "doc.zipper", "the last extension decides")
        XCTAssertEqual(kind("readme_test.go").letters, "Go", "a known code extension beats a special prefix")
        XCTAssertEqual(kind("history.py").letters, "Py")
        XCTAssertEqual(kind("license.rs").letters, "Rs")
        XCTAssertEqual(FileKind.split(".env").ext, nil, "a leading dot does not start an extension")
        XCTAssertEqual(FileKind.split(".eslintrc.json").ext, "json")
        XCTAssertEqual(FileKind.split("trailing.").ext, nil)
    }

    func testUnknownAndFolders() {
        XCTAssertEqual(kind("notes.unknownext"), FileKind.unknown)
        XCTAssertEqual(kind("no_extension"), FileKind.unknown)
        XCTAssertEqual(kind(".DS_Store"), FileKind.unknown)
        XCTAssertEqual(FileKind.unknown.symbol, "doc")
        XCTAssertEqual(FileKind.unknown.tint, .neutral)
        XCTAssertEqual(kind("src", directory: true).glyph, .folder(open: false))
        XCTAssertEqual(kind("src", directory: true, expanded: true).glyph, .folder(open: true))
        XCTAssertEqual(kind("src", directory: true).tint, .neutral)
        XCTAssertEqual(kind("node.py", directory: true).tint, .neutral, "a folder is a folder whatever its name")
    }

    func testSpecialNamesKeepTheirLanguage() {
        XCTAssertEqual(kind("README.md").language, "Markdown")
        XCTAssertEqual(kind("package.json").language, "JSON")
        XCTAssertNil(kind("Makefile").language)
        XCTAssertNil(kind("photo.png").language)
    }

    func testPathVariant() {
        XCTAssertEqual(FileKind.of(path: "/repo/.claude/skills", isDirectory: true).tint, .accent)
        XCTAssertEqual(FileKind.of(path: "src/components/Cart.tsx", isDirectory: false).symbol, "atom")
    }

    func testTilesFitTwoLetters() {
        for letters in FileKind.allLetters { XCTAssertTrue((1...2).contains(letters.count), letters) }
    }

    /// Every symbol the rules can return, and the two folders `FileIcon` draws, exist on this Mac.
    func testEverySymbolExists() {
        for name in FileKind.allSymbols.union(["folder", "folder.fill"]) {
            XCTAssertNotNil(NSImage(systemSymbolName: name, accessibilityDescription: nil), name)
        }
    }

    /// The app runs on macOS 14.4, so no symbol may be newer than SF Symbols 5.3 (2023.3). The release of each symbol
    /// comes from the system's own table; the check is skipped where that table is missing.
    func testEverySymbolRunsOnTheDeploymentTarget() throws {
        let url = URL(fileURLWithPath: "/System/Library/CoreServices/CoreGlyphs.bundle/Contents/Resources/name_availability.plist")
        guard let table = NSDictionary(contentsOf: url)?["symbols"] as? [String: String] else { throw XCTSkip("no symbol availability table") }
        for name in FileKind.allSymbols.union(["folder", "folder.fill"]) {
            let release = try XCTUnwrap(table[name], name)
            XCTAssertLessThanOrEqual(Double(release) ?? .infinity, 2023.3, "\(name) needs SF Symbols \(release)")
        }
    }
}
