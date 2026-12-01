import XCTest

final class CodeSymbolsTests: XCTestCase {
    /// "name kind container@line" for each symbol, for compact comparisons.
    private func describe(_ text: String, _ file: String, locals: Bool = false) -> [String] {
        CodeSymbols.symbols(in: text, fileName: file, locals: locals).map { symbol in
            "\(symbol.name) \(symbol.kind.rawValue)" + (symbol.container.map { " " + $0 } ?? "") + "@\(symbol.line)"
        }
    }

    // MARK: Swift

    func testSwiftTypesMembersAndLocals() {
        let source = """
        import SwiftUI

        /// The basket.
        @MainActor
        struct CartView: View {
            @State private var items: [Item] = []
            let currency = "EUR"
            static let shared = CartView()

            var body: some View {
                let rows = items.count
                return Text("\\(rows)")
            }

            func total(of items: [Item]) -> Double {
                let sum = items.reduce(0) { $0 + $1.price }
                return sum
            }

            class func make() -> CartView { CartView() }
        }

        enum Region: String {
            case eu, us = "us"
            case jp(Int)

            func label() -> String {
                switch self {
                case .eu: return "EU"
                default: return ""
                }
            }
        }

        protocol Priced {
            var price: Double { get }
            func discounted(by rate: Double) -> Double
        }

        extension CartView {
            func clear() {}
        }

        typealias Money = Double
        func lineTotal(price: Double, quantity: Int) -> Double { price * Double(quantity) }
        private let `default` = 1
        """
        XCTAssertEqual(describe(source, "CartView.swift"), [
            "CartView type@5",
            "items property CartView@6",
            "currency property CartView@7",
            "shared property CartView@8",
            "body property CartView@10",
            "total method CartView@15",
            "make method CartView@20",
            "Region type@23",
            "eu enumCase Region@24",
            "us enumCase Region@24",
            "jp enumCase Region@25",
            "label method Region@27",
            "Priced type@35",
            "price property Priced@36",
            "discounted method Priced@37",
            "clear method CartView@41",
            "Money type@44",
            "lineTotal function@45",
            "default constant@46",
        ])
    }

    func testSwiftLocalsOnlyWhenAsked() {
        let source = "func f() {\n    let total = 1\n    if total > 0 {\n        var inner = 2\n    }\n}\n"
        XCTAssertEqual(describe(source, "a.swift"), ["f function@1"])
        XCTAssertEqual(describe(source, "a.swift", locals: true), ["f function@1", "total variable@2", "inner variable@4"])
    }

    func testSwiftSkipsCommentsAndMultilineStrings() {
        let source = """
        /*
        func notReal() {}
        */
        let text = \"\"\"
        func alsoNotReal() {}
        \"\"\"
        // func commented() {}
        func real() {}
        """
        XCTAssertEqual(describe(source, "a.swift"), ["text constant@4", "real function@8"])
    }

    func testColumnIsTheNameInUTF16() {
        let symbols = CodeSymbols.symbols(in: "  /* é */ func x() {}\nstruct Ünïcode {}", fileName: "a.swift")
        // The first line starts in a comment that closes on it: not read, as it does not start a declaration.
        XCTAssertEqual(symbols.map(\.name), ["Ünïcode"])
        XCTAssertEqual(symbols.first?.column, 7)
        let wide = CodeSymbols.symbols(in: "@objc(é) func go() {}", fileName: "a.swift")
        XCTAssertEqual(wide.first?.name, "go")
        XCTAssertEqual(wide.first?.column, ("@objc(é) func " as NSString).length)
    }

    // MARK: TypeScript and JavaScript

    func testTypeScript() {
        let source = """
        import { lineTotal } from "./cart";

        const BASE = "http://localhost:8000"; // the local server
        let counter = 0;

        /** Loads the open orders. */
        export async function loadOrders(region: string): Promise<Order[]> {
          const res = await fetch(`${BASE}/orders`);
          const rows: Order[] = await res.json();
          return rows;
        }

        type Order = { id: number; region: string };
        export const summary = (orders: Order[]) => `${orders.length} orders`;
        export const handler = async (event) => {
          const inner = 1;
        };

        export interface Props {
          items: Item[];
          onChange?(next: Item[]): void;
        }

        export default class Cart extends Base {
          private items: Item[] = [];
          static readonly limit = 10;
          #secret = 1;

          constructor(items: Item[]) {
            super();
            this.items = items;
          }

          get total(): number {
            return 0;
          }

          async add(item: Item) {
            if (item) {
              this.items.push(item);
            }
          }

          handleClick = () => {
            const local = 2;
          };
        }

        enum Colour {
          Red = "red",
          Green,
        }
        namespace Shop {
          export function open() {}
        }
        """
        XCTAssertEqual(describe(source, "api.ts"), [
            "BASE constant@3",
            "counter variable@4",
            "loadOrders function@7",
            "Order type@13",
            "summary function@14",
            "handler function@15",
            "Props type@19",
            "items property Props@20",
            "onChange method Props@21",
            "Cart type@24",
            "items property Cart@25",
            "limit property Cart@26",
            "#secret property Cart@27",
            "total property Cart@34",
            "add method Cart@38",
            "handleClick method Cart@44",
            "Colour type@49",
            "Red enumCase Colour@50",
            "Green enumCase Colour@51",
            "Shop module@53",
            "open function Shop@54",
        ])
    }

    func testJavaScriptComponentAndTemplates() {
        let source = """
        export function Cart({ items }) {
          const total = items.reduce((sum, item) => sum + lineTotal(item.price, item.quantity), 0);
          return <output>{total}</output>;
        }
        const message = `
        function notReal() {}
        `;
        function* ids() {}
        """
        XCTAssertEqual(describe(source, "Cart.jsx"), ["Cart function@1", "message constant@5", "ids function@8"])
    }

    // MARK: Python

    func testPython() {
        let source = """
        \"\"\"Seed the database.

        def notReal(): pass
        \"\"\"
        import argparse

        REGION = "eu"
        retries: int = 3

        class Seeder(Base):
            batch = 100
            name: str
            config = dict(
                default=1,
            )

            @property
            def total(self):
                count = 0
                return count

            async def run(self):
                pass

        def main():
            parser = argparse.ArgumentParser()
            try:
                pass
            except Exception:
                pass

        if __name__ == "__main__":
            main()
        else:
            pass
        """
        XCTAssertEqual(describe(source, "seed_db.py"), [
            "REGION constant@7",
            "retries variable@8",
            "Seeder type@10",
            "batch property Seeder@11",
            "name property Seeder@12",
            "config property Seeder@13",
            "total method Seeder@18",
            "run method Seeder@22",
            "main function@25",
        ])
    }

    // MARK: Go

    func testGo() {
        let source = """
        package cart

        import "fmt"

        const VAT = 0.24

        const (
        \tSmall Size = iota
        \tLarge
        )

        var (
        \tdebug = false
        )

        type Cart struct {
        \tItems []Item `json:"items"`
        \tsync.Mutex
        \tA, B int
        }

        type Pricer interface {
        \tPrice() float64
        \tio.Reader
        }

        type (
        \tID string
        \tLine struct {
        \t\tQty int
        \t}
        )

        func LineTotal(price float64, qty int) float64 {
        \tvar local = 1
        \treturn price * float64(qty)
        }

        func (c *Cart) Total() float64 {
        \treturn 0
        }

        func (Cart) Name() string { return "cart" }
        """
        XCTAssertEqual(describe(source, "cart.go"), [
            "VAT constant@5",
            "Small constant@8",
            "Large constant@9",
            "debug variable@13",
            "Cart type@16",
            "Items field Cart@17",
            "A field Cart@19",
            "B field Cart@19",
            "Pricer type@22",
            "Price method Pricer@23",
            "ID type@28",
            "Line type@29",
            "Qty field Line@30",
            "LineTotal function@34",
            "Total method Cart@39",
            "Name method Cart@43",
        ])
    }

    // MARK: Rust

    func testRust() {
        let source = """
        use std::fmt;

        /// A line in the cart.
        #[derive(Debug)]
        pub struct Line {
            pub price: f64,
            pub(crate) quantity: u32,
        }

        pub enum Region {
            Eu,
            Us(String),
            Jp { yen: u32 },
        }

        pub trait Priced {
            fn price(&self) -> f64;
        }

        impl fmt::Display for Line {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                let total = 1;
                write!(f, "{}", total)
            }
        }

        impl<T> Wrapper<T> {
            pub const fn new() -> Self { Wrapper }
        }

        pub const MAX: u32 = 5;
        static mut COUNTER: u32 = 0;
        type Money = f64;

        pub fn line_total(price: f64, quantity: u32) -> f64 {
            price * quantity as f64
        }

        macro_rules! total {
            () => {};
        }

        mod tests {
            fn helper() {}
        }
        """
        XCTAssertEqual(describe(source, "cart.rs"), [
            "Line type@5",
            "price field Line@6",
            "quantity field Line@7",
            "Region type@10",
            "Eu enumCase Region@11",
            "Us enumCase Region@12",
            "Jp enumCase Region@13",
            "Priced type@16",
            "price method Priced@17",
            "fmt method Line@21",
            "new method Wrapper@28",
            "MAX constant@31",
            "COUNTER constant@32",
            "Money type@33",
            "line_total function@35",
            "total function@39",
            "tests module@43",
            "helper function tests@44",
        ])
    }

    // MARK: Other languages and limits

    func testOtherLanguagesUseTheOutlineRules() {
        XCTAssertEqual(describe("class Cart\n  def total\n  end\nend\n", "cart.rb"), ["Cart type@1", "total function@2"])
        XCTAssertEqual(describe("deploy() {\n  echo hi\n}\n", "deploy.sh"), ["deploy function@1"])
        XCTAssertEqual(describe("# Title\n", "README.md"), [])
        XCTAssertNil(CodeLanguage.of(fileName: "config.yaml"), "data files are not indexed: every key would be a symbol")
    }

    func testLongLinesAreSkipped() {
        let minified = "function a(){}" + String(repeating: ";", count: CodeSymbols.lineLimit) + "\nfunction b() {}\n"
        XCTAssertEqual(describe(minified, "bundle.js"), ["b function@2"])
    }

    func testCRLFLineEndings() {
        XCTAssertEqual(describe("def a():\r\n    pass\r\ndef b():\r\n    pass\r\n", "x.py"), ["a function@1", "b function@3"])
    }
}
