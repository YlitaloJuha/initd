import XCTest

final class ToolWindowsTests: XCTestCase {
    // MARK: Layout

    func testOpensWithFilesAndChatHidden() {
        let layout = ToolWindowLayout()
        XCTAssertEqual(layout[.left], .files)
        XCTAssertEqual(layout.remembered(.left), .files)
        XCTAssertNil(layout[.right], "chat opens on request")
        XCTAssertEqual(layout.remembered(.right), .chat)
        XCTAssertNil(layout[.bottom])
    }

    func testAgentSessionsIsFirstOnTheLeftButProjectOpens() {
        XCTAssertEqual(ToolWindow(rawValue: "sessions"), .sessions)
        XCTAssertEqual(ToolWindow.allCases.filter { $0.side == .left }, [.sessions, .files, .changes, .branches, .pullRequests, .findInFiles])
        XCTAssertEqual(ToolWindow.sessions.title, "Agent Sessions")
        XCTAssertEqual(ToolWindow.sessions.shortcut, "8")
        XCTAssertEqual(ToolWindowLayout()[.left], .files, "the left side still opens on the project")
    }

    func testASavedSessionsLayoutComesBack() {
        var layout = ToolWindowLayout()
        layout.show(.sessions)
        let restored = SavedToolWindows.decode(SavedToolWindows(layout: layout).encoded())
        XCTAssertEqual(restored.layout[.left], .sessions)
    }

    func testShowingAToolReplacesTheOneOnItsSide() {
        var layout = ToolWindowLayout()
        layout.show(.chat)
        layout.show(.changes)
        XCTAssertEqual(layout[.left], .changes)
        XCTAssertFalse(layout.isShown(.files))
        XCTAssertEqual(layout[.right], .chat, "other sides stay as they were")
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

    func testRunConfigurationsSurviveSaving() {
        var list = RunConfigurationList()
        list.record(config("serve.sh", ["sh", "/repo/serve.sh"]))
        list.record(config("test.py", ["python3", "/repo/test.py"]))
        list.choose(list.items[1].id)
        let restored = RunConfigurationList.decode(list.encoded())
        XCTAssertEqual(restored, list)
        XCTAssertEqual(restored.selected?.title, "serve.sh", "the chosen one comes back chosen")
        XCTAssertEqual(RunConfigurationList.decode(nil), RunConfigurationList())
        XCTAssertEqual(RunConfigurationList.decode(Data("not json".utf8)), RunConfigurationList())
        XCTAssertNotEqual(RunConfigurationList.defaultsKey(repo: "/a"), RunConfigurationList.defaultsKey(repo: "/b"))
    }

    // MARK: Saving the layout

    func testLayoutSurvivesSaving() {
        var layout = ToolWindowLayout()
        layout.show(.branches)
        layout.show(.pins)
        layout.show(.problems)
        layout.hide(.bottom)
        let saved = SavedToolWindows(layout: layout, sizes: ToolWindowSizes(leftWidth: 300, editorShare: 0.5, bottomHeight: 180))
        let restored = SavedToolWindows.decode(saved.encoded())
        XCTAssertEqual(restored, saved)
        XCTAssertEqual(restored.layout[.left], .branches)
        XCTAssertNil(restored.layout[.bottom], "a hidden side stays hidden")
        XCTAssertEqual(restored.layout.remembered(.bottom), .problems)
    }

    func testUnknownOrMovedToolNamesFallBackToDefaults() {
        let json = #"{"layout": {"shown": {"left": "outline", "right": "files", "bottom": "problems"}, "last": {"left": "gone", "right": "run"}}, "sizes": {"leftWidth": 260}}"#
        let restored = SavedToolWindows.decode(Data(json.utf8))
        XCTAssertEqual(restored.layout[.left], .files, "a removed tool falls back to the side's default")
        XCTAssertEqual(restored.layout.remembered(.left), .files)
        XCTAssertNil(restored.layout[.right], "a tool saved on the wrong side is not shown there")
        XCTAssertEqual(restored.layout.remembered(.right), .chat)
        XCTAssertEqual(restored.layout[.bottom], .problems)
        XCTAssertEqual(restored.sizes, ToolWindowSizes(leftWidth: 260))
    }

    func testMissingOrBrokenSavedDataIsTheDefault() {
        XCTAssertEqual(SavedToolWindows.decode(nil), SavedToolWindows())
        XCTAssertEqual(SavedToolWindows.decode(Data("{".utf8)), SavedToolWindows())
        XCTAssertEqual(SavedToolWindows.decode(Data(#"{"layout": 3, "sizes": "big"}"#.utf8)), SavedToolWindows())
    }

    func testOldEditorPanelDoesNotOpenChatAfterUpgrade() {
        let data = Data(#"{"layout":{"shown":{"left":"files","right":"editor"},"last":{"right":"editor"}}}"#.utf8)
        let layout = SavedToolWindows.decode(data).layout.forLaunch()
        XCTAssertNil(layout[.right])
        XCTAssertEqual(layout.remembered(.right), .chat)
        XCTAssertEqual(ToolWindow.chat.shortcut, "3")
    }

    func testChatAndBrowserOpenOnlyOnRequest() {
        for tool in [ToolWindow.chat, .browser] {
            var layout = ToolWindowLayout()
            layout.show(tool)
            let launched = layout.forLaunch()
            XCTAssertNil(launched[.right])
            XCTAssertEqual(launched.remembered(.right), tool)
        }
        var pins = ToolWindowLayout()
        pins.show(.pins)
        XCTAssertEqual(pins.forLaunch()[.right], .pins)
    }

    func testEditorShareIsKeptReadable() {
        XCTAssertEqual(ToolWindowSizes(editorShare: 0.99).clampedEditorShare, ToolWindowSizes.shareRange.upperBound)
        XCTAssertEqual(ToolWindowSizes(editorShare: 0.5).clampedEditorShare, 0.5)
        XCTAssertNil(ToolWindowSizes().clampedEditorShare)
    }

    func testEveryToolHasItsOwnShortcut() {
        // A tool with no digit left (Usages) opens by its own command instead.
        let keys = ToolWindow.allCases.map(\.shortcut).filter { !$0.isEmpty }
        XCTAssertEqual(Set(keys).count, keys.count)
        XCTAssertEqual([ToolWindow.files, .changes, .branches, .run, .problems].map(\.shortcut), ["1", "0", "9", "4", "6"])
    }
}
