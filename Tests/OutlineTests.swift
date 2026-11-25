import XCTest

/// What `@` lists: markdown headings (never inside code or front matter) and code declarations.
final class OutlineTests: XCTestCase {
    /// The demo repo's README as the fixture leaves it.
    private let readme = """
    # demo

    A small shop back end used to try things out.

    ## Run it

    1. `make dev`
    2. Open http://localhost:8000

    | Station | Port | Owner |
    | ------- | ---- | ----- |
    | cart    | 8000 | Aiko  |

    ## Seed data

    `python scripts/seed_db.py acme --region eu`

    See docs/architecture.md for the request path.
    """

    func testTheReadmeHasExactlyItsThreeHeadings() {
        let items = Outline.items(in: readme, fileName: "README.md")
        XCTAssertEqual(items.map(\.title), ["demo", "Run it", "Seed data"])
        XCTAssertEqual(items.map(\.level), [1, 2, 2])
        XCTAssertEqual(items.map(\.line), [1, 5, 14])
        XCTAssertEqual(items.map(\.anchor), ["demo", "run-it", "seed-data"])
    }

    func testHashesInCodeFencesAndFrontMatterAreNotHeadings() {
        let text = """
        ---
        title: Working on the shop
        ---

        # Working on the shop

        ```sh
        # not a heading
        ```

        ~~~~
        ## nor this
        ~~~~

        #hashtag is not a heading either
        ### Last ###
        """
        XCTAssertEqual(Outline.items(in: text, fileName: "guide.md").map(\.title), ["Working on the shop", "Last"])
    }

    func testSetextHeadingsAndInlineMarkup() {
        let text = """
        Title
        =====

        Part *two* with `code`
        ----------------------

        - a list item
        ---
        """
        let items = Outline.headings(in: text)
        XCTAssertEqual(items.map(\.title), ["Title", "Part two with code"])
        XCTAssertEqual(items.map(\.level), [1, 2])
    }

    func testAnchorsFollowGitHub() {
        XCTAssertEqual(Outline.slug("Run it"), "run-it")
        XCTAssertEqual(Outline.slug("What's new in 2.0?"), "whats-new-in-20")
        XCTAssertEqual(Outline.slug("snake_case and kebab-case"), "snake_case-and-kebab-case")
        let twice = Outline.headings(in: "# Notes\n## Notes\n## Notes")
        XCTAssertEqual(twice.map(\.anchor), ["notes", "notes-1", "notes-2"])
    }

    func testPythonDefinitions() {
        let text = """
        import argparse

        class Seeder:
            def run(self):
                pass

        async def main():
            pass
        """
        let items = Outline.items(in: text, fileName: "seed_db.py")
        XCTAssertEqual(items.map(\.title), ["Seeder", "run", "main"])
        XCTAssertEqual(items.map(\.kind), [.type, .function, .function])
        XCTAssertEqual(items.map(\.level), [1, 2, 1])
        XCTAssertEqual(items.map(\.line), [3, 4, 7])
    }

    func testTypeScriptExports() {
        let text = """
        export function lineTotal(price: number, quantity: number): number {
          return Math.round(price * quantity * 100) / 100;
        }
        export const Cart = ({ items }: Props) => {
        export interface Props { items: Item[] }
        type Item = { price: number };
        const VAT = 0.24;
        """
        XCTAssertEqual(Outline.items(in: text, fileName: "cart.ts").map(\.title), ["lineTotal", "Cart", "Props", "Item"])
    }

    func testSwiftDeclarations() {
        let text = """
        /// The class of things.
        final class PaletteController: NSObject {
            @objc private func runSelected() {}
            override init() {}
            static func make() -> Self {}
        }
        extension MainWindowController: PaletteHost {
        private struct Row {}
        """
        let items = Outline.items(in: text, fileName: "Palette.swift")
        XCTAssertEqual(items.map(\.title), ["PaletteController", "runSelected", "init", "make", "MainWindowController", "Row"])
        XCTAssertEqual(items.map(\.kind), [.type, .function, .function, .function, .type, .type])
    }

    func testOtherFilesHaveNoOutline() {
        XCTAssertEqual(Outline.items(in: "a,b\n1,2", fileName: "orders.csv"), [])
        XCTAssertEqual(Outline.items(in: "dev:\n\tsh serve.sh\ntest:\n\tpytest", fileName: "Makefile").map(\.title), ["dev", "test"])
    }
}
