import XCTest

final class ToolWindowsTests: XCTestCase {
    // MARK: Layout

    func testOpensWithTheProjectAndNoEditor() {
        let layout = ToolWindowLayout()
        XCTAssertEqual(layout[.left], .files)
        XCTAssertEqual(layout.remembered(.left), .files)
        XCTAssertNil(layout[.right], "the editor opens with the first file")
        XCTAssertEqual(layout.remembered(.right), .editor)
        XCTAssertNil(layout[.bottom])
    }

    func testSessionsAreNotAToolWindow() {
        XCTAssertNil(ToolWindow(rawValue: "sessions"), "sessions are tabs above the conversation")
        XCTAssertEqual(ToolWindow.allCases.filter { $0.side == .left }, [.files, .changes, .branches, .pullRequests])
    }

    func testShowingAToolReplacesTheOneOnItsSide() {
        var layout = ToolWindowLayout()
        layout.show(.editor)
        layout.show(.changes)
        XCTAssertEqual(layout[.left], .changes)
        XCTAssertFalse(layout.isShown(.files))
        XCTAssertEqual(layout[.right], .editor, "other sides stay as they were")
    }

    func testPressingTheShownToolHidesItsSide() {
        var layout = ToolWindowLayout()
        layout.toggle(.files)
        XCTAssertNil(layout[.left])
        layout.toggle(.branches)
        XCTAssertEqual(layout[.left], .branches)
        layout.toggle(side: .left)
        layout.toggle(side: .left)
        XCTAssertEqual(layout[.left], .branches, "the side brings back its last tool")
    }

    func testTogglingASideBringsBackItsLastTool() {
        var layout = ToolWindowLayout()
        layout.show(.browser)
        layout.toggle(side: .right)
        XCTAssertNil(layout[.right])
        XCTAssertEqual(layout.remembered(.right), .browser)
        layout.toggle(side: .right)
        XCTAssertEqual(layout[.right], .browser)
        layout.toggle(side: .bottom)
        XCTAssertEqual(layout[.bottom], .run, "a side never shown brings back its first tool")
    }

    func testEveryToolHasASideTitleAndIcon() {
        for tool in ToolWindow.allCases {
            XCTAssertFalse(tool.title.isEmpty)
            XCTAssertFalse(tool.symbol.isEmpty)
        }
        XCTAssertEqual(Set(ToolWindow.allCases.map(\.side)), Set(ToolWindow.Side.allCases))
    }

    // MARK: Double Shift

    func testTwoQuickTapsOfShiftOpenSearch() {
        var shift = DoubleShift()
        XCTAssertFalse(shift.handle(.shiftDown, at: 0))
        XCTAssertFalse(shift.handle(.shiftUp, at: 0.05))
        XCTAssertFalse(shift.handle(.shiftDown, at: 0.15))
        XCTAssertTrue(shift.handle(.shiftUp, at: 0.2))
        // The count starts again: a third tap alone does nothing.
        XCTAssertFalse(shift.handle(.shiftDown, at: 0.3))
        XCTAssertFalse(shift.handle(.shiftUp, at: 0.35))
    }

    func testTypingACapitalBetweenTapsDoesNotCount() {
        var shift = DoubleShift()
        _ = shift.handle(.shiftDown, at: 0)
        _ = shift.handle(.shiftUp, at: 0.05)
        _ = shift.handle(.shiftDown, at: 0.1)
        _ = shift.handle(.other, at: 0.12) // the letter
        XCTAssertFalse(shift.handle(.shiftUp, at: 0.15))
    }

    func testSlowOrHeldTapsDoNotCount() {
        var shift = DoubleShift()
        _ = shift.handle(.shiftDown, at: 0)
        _ = shift.handle(.shiftUp, at: 0.05)
        _ = shift.handle(.shiftDown, at: 1.0)
        XCTAssertFalse(shift.handle(.shiftUp, at: 1.05), "too long after the first tap")
        _ = shift.handle(.shiftDown, at: 2.0)
        _ = shift.handle(.shiftUp, at: 3.0) // held: not a tap
        _ = shift.handle(.shiftDown, at: 3.1)
        XCTAssertFalse(shift.handle(.shiftUp, at: 3.15))
    }

    // MARK: Run configurations

    private func config(_ title: String, _ command: [String], in directory: String = "/repo") -> RunConfiguration {
        RunConfiguration(title: title, command: command, directory: directory)
    }

    func testARunBecomesTheChosenConfigurationOnce() {
        var list = RunConfigurationList()
        XCTAssertNil(list.selected)
        list.record(config("serve.sh", ["sh", "/repo/serve.sh"]))
        list.record(config("test.py", ["python3", "/repo/test.py"]))
        list.record(config("serve again", ["sh", "/repo/serve.sh"]))
        XCTAssertEqual(list.items.map(\.title), ["serve again", "test.py"])
        XCTAssertEqual(list.selected?.title, "serve again")
    }

    func testChoosingKeepsTheOrderAndTheListIsCapped() {
        var list = RunConfigurationList()
        for n in 0..<(RunConfigurationList.limit + 3) { list.record(config("\(n)", ["make", "t\(n)"])) }
        XCTAssertEqual(list.items.count, RunConfigurationList.limit)
        XCTAssertEqual(list.items.first?.title, "\(RunConfigurationList.limit + 2)")
        let older = list.items[3]
        list.choose(older.id)
        XCTAssertEqual(list.selected, older)
        XCTAssertEqual(list.items.first?.title, "\(RunConfigurationList.limit + 2)", "choosing does not reorder")
        list.choose("not there")
        XCTAssertEqual(list.selected, older)
    }
}
