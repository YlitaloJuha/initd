import XCTest

/// How the reader splits markdown into blocks, and where its links go.
final class MarkdownBlocksTests: XCTestCase {
    func testHeadingsParagraphsAndSoftWraps() {
        let blocks = MarkdownBlocks.parse("# Title\n\nOne line\nwrapped here.\n\nSetext\n---\n\n## Closing ##")
        XCTAssertEqual(blocks, [
            .heading(level: 1, text: "Title"),
            .paragraph("One line wrapped here."),
            .heading(level: 2, text: "Setext"),
            .heading(level: 2, text: "Closing"),
        ])
    }

    func testFrontMatterOnlyAtTheFirstLine() {
        XCTAssertEqual(MarkdownBlocks.parse("---\ntitle: Guide\nowner: Aiko\n---\n\n# Guide").first, .frontMatter(["title: Guide", "owner: Aiko"]))
        let later = MarkdownBlocks.parse("Intro\n\n---\ntitle: no\n---")
        XCTAssertFalse(later.contains { if case .frontMatter = $0 { return true } else { return false } })
        XCTAssertEqual(later.first, .paragraph("Intro"))
    }

    func testTaskListsAndMarkers() {
        let blocks = MarkdownBlocks.parse("- [ ] Run `make test`\n- [x] Keep it idempotent\n* plain\n3. third")
        XCTAssertEqual(blocks, [
            .listItem(level: 0, marker: .bullet, task: false, text: "Run `make test`"),
            .listItem(level: 0, marker: .bullet, task: true, text: "Keep it idempotent"),
            .listItem(level: 0, marker: .bullet, task: nil, text: "plain"),
            .listItem(level: 0, marker: .number("3"), task: nil, text: "third"),
        ])
    }

    func testNestingFollowsTheSourcesIndentUnit() {
        let four = MarkdownBlocks.parse("- a\n    - b\n        - c\n    - d\n- e")
        XCTAssertEqual(four.map(level), [0, 1, 2, 1, 0])
        let two = MarkdownBlocks.parse("1. a\n  - b\n    - c\n2. d")
        XCTAssertEqual(two.map(level), [0, 1, 2, 0])
    }

    func testListItemsTakeTheirContinuationLines() {
        XCTAssertEqual(MarkdownBlocks.parse("- first line\n  goes on\n- next"), [
            .listItem(level: 0, marker: .bullet, task: nil, text: "first line goes on"),
            .listItem(level: 0, marker: .bullet, task: nil, text: "next"),
        ])
    }

    func testFencesKeepTheirLinesAndLanguage() {
        let blocks = MarkdownBlocks.parse("```swift\nlet a = 1\n\n# not a heading\n```\nAfter")
        XCTAssertEqual(blocks, [.code(info: "swift", lines: ["let a = 1", "", "# not a heading"]), .paragraph("After")])
        XCTAssertEqual(MarkdownBlocks.parse("~~~\nx\n~~~"), [.code(info: "", lines: ["x"])])
    }

    func testTablesWithAlignmentAndEscapedPipes() {
        let blocks = MarkdownBlocks.parse("| Station | Port |\n| :------ | ---: |\n| cart | 8000 |\n| a \\| b | `x|y` |")
        XCTAssertEqual(blocks, [.table(header: ["Station", "Port"], alignments: [.left, .right], rows: [["cart", "8000"], ["a | b", "`x|y`"]])])
    }

    func testQuotesRulesAndImages() {
        let blocks = MarkdownBlocks.parse("> One\n> two\n>\n> Three\n\n***\n\n![Request path](diagram.png)")
        XCTAssertEqual(blocks, [.quote(["One two", "Three"]), .rule, .image(alt: "Request path", source: "diagram.png")])
    }

    func testInstructionGauge() {
        XCTAssertEqual(InstructionGauge.text(fileName: "CLAUDE.md", lines: 30), "30 / 200 lines")
        XCTAssertEqual(InstructionGauge.text(fileName: "SKILL.md", lines: 201), "201 / 200 lines")
        XCTAssertNil(InstructionGauge.text(fileName: "README.md", lines: 30))
        XCTAssertFalse(InstructionGauge.isOver(200))
        XCTAssertTrue(InstructionGauge.isOver(201))
    }

    func testSlugs() {
        XCTAssertEqual(MarkdownOutline.slug("Seed data"), "seed-data")
        XCTAssertEqual(MarkdownOutline.slug("Run it!"), "run-it")
    }

    // MARK: Links

    private let document = "/repo/docs/guide.md"
    private let onDisk: Set<String> = ["/repo/docs/architecture.md", "/repo/README.md"]

    private func resolve(_ link: String) -> ReaderLink? {
        ReaderLink.resolve(URL(string: link)!, document: document) { self.onDisk.contains($0) }
    }

    func testLinkResolution() {
        XCTAssertEqual(resolve("architecture.md"), .file(path: "/repo/docs/architecture.md", anchor: nil))
        XCTAssertEqual(resolve("../README.md#run-it"), .file(path: "/repo/README.md", anchor: "run-it"))
        XCTAssertEqual(resolve("#seed-data"), .anchor("seed-data"))
        XCTAssertEqual(resolve("missing.md"), .missing("missing.md"))
        XCTAssertEqual(resolve("http://localhost:8000/orders"), .browser(URL(string: "http://localhost:8000/orders")!))
        XCTAssertEqual(resolve("http://0.0.0.0:3000"), .browser(URL(string: "http://localhost:3000")!))
        XCTAssertEqual(resolve("https://example.com/a"), .external(URL(string: "https://example.com/a")!))
        XCTAssertEqual(resolve("mailto:a@example.com"), .external(URL(string: "mailto:a@example.com")!))
    }

    private func level(_ block: MarkdownBlock) -> Int {
        if case .listItem(let level, _, _, _) = block { return level }
        return -1
    }
}
