import XCTest

/// Menu shortcuts drawn as keycaps in ⌘K.
final class KeyShortcutTests: XCTestCase {
    func testModifiersComeInTheMacOrder() {
        XCTAssertEqual(KeyShortcut.keys("p", [.command, .shift]), ["⇧", "⌘", "P"])
        XCTAssertEqual(KeyShortcut.keys("s", [.command, .control]), ["⌃", "⌘", "S"])
        XCTAssertEqual(KeyShortcut.keys("c", [.command, .option]), ["⌥", "⌘", "C"])
        XCTAssertEqual(KeyShortcut.keys("0", [.command]), ["⌘", "0"])
        XCTAssertEqual(KeyShortcut.keys(",", [.command]), ["⌘", ","])
    }

    func testAnUpperCaseKeyImpliesShift() {
        XCTAssertEqual(KeyShortcut.keys("P", [.command]), ["⇧", "⌘", "P"])
    }

    func testSpecialKeysHaveGlyphs() {
        XCTAssertEqual(KeyShortcut.keys("\r", [.command]), ["⌘", "↩"])
        XCTAssertEqual(KeyShortcut.keys("\u{1b}", []), ["⎋"])
        XCTAssertEqual(KeyShortcut.keys("\u{F700}", [.command]), ["⌘", "↑"])
        XCTAssertEqual(KeyShortcut.keys("\u{F704}", []), ["F1"])
        XCTAssertEqual(KeyShortcut.keys(" ", [.control, .option]), ["⌃", "⌥", "Space"])
    }

    func testNoKeyNoCaps() {
        XCTAssertEqual(KeyShortcut.keys("", [.command]), [])
    }
}
