import XCTest

/// Settings ▸ Keymap: the user's shortcuts over the menu's, their conflicts and how they are saved.
final class KeymapTests: XCTestCase {
    private func binding(_ spec: String) -> KeyShortcut.Binding { KeyShortcut.Binding(spec: spec)! }

    private lazy var commands: [KeymapCommand] = [
        KeymapCommand(id: "performFindPanelAction:#1", title: "Find…", menu: "Edit", defaultBinding: binding("cmd+f")),
        KeymapCommand(id: "findInFiles:", title: "Find in Files…", menu: "Edit", defaultBinding: binding("shift+cmd+f")),
        KeymapCommand(id: "goBackInReader:", title: "Back", menu: "Go", defaultBinding: binding("cmd+["), alternates: [binding("ctrl+-")]),
        KeymapCommand(id: "toggleBlame:", title: "Git Blame", menu: "View", defaultBinding: .none),
    ]

    func testBindingsAreOneValueHoweverWritten() {
        XCTAssertEqual(KeyShortcut.Binding(key: "F", modifiers: [.command]), KeyShortcut.Binding(key: "f", modifiers: [.command, .shift]))
        XCTAssertEqual(binding("shift+cmd+f").keys, ["⇧", "⌘", "F"])
        XCTAssertEqual(binding("ctrl+shift+r").text, "⌃⇧R")
        XCTAssertEqual(binding("f7").keys, ["F7"])
        XCTAssertEqual(binding("shift+f7").keys, ["⇧", "F7"])
        XCTAssertEqual(binding("cmd+up").keys, ["⌘", "↑"])
        XCTAssertNil(KeyShortcut.Binding(spec: "cmd+shift"))
        XCTAssertTrue(KeyShortcut.Binding(key: "", modifiers: [.command]).modifiers.isEmpty, "no key, no modifiers")
    }

    func testAShortcutMustNotGetInTheWayOfTyping() {
        XCTAssertTrue(binding("cmd+k").isUsable)
        XCTAssertTrue(binding("opt+z").isUsable)
        XCTAssertTrue(binding("f7").isUsable)
        XCTAssertFalse(binding("k").isUsable)
        XCTAssertFalse(binding("shift+k").isUsable)
        XCTAssertFalse(binding("return").isUsable)
        XCTAssertFalse(KeyShortcut.Binding.none.isUsable)
    }

    func testOverridesLieOverTheDefaults() {
        var keymap = Keymap()
        let blame = commands[3]
        XCTAssertEqual(keymap.binding(for: blame), .none)
        keymap.assign(binding("opt+cmd+b"), to: blame)
        XCTAssertEqual(keymap.binding(for: blame), binding("opt+cmd+b"))
        XCTAssertTrue(keymap.isChanged(blame))
        keymap.assign(.none, to: blame)
        XCTAssertTrue(keymap.isEmpty, "back at its default, it is no longer an override")
        keymap.assign(.none, to: commands[0])
        XCTAssertEqual(keymap.binding(for: commands[0]), .none, "a shortcut can be taken away")
        keymap.reset(commands[0])
        XCTAssertEqual(keymap.binding(for: commands[0]), binding("cmd+f"))
    }

    func testConflictsNameTheOtherCommandsAndTheirAlwaysOnKeys() {
        var keymap = Keymap()
        let blame = commands[3]
        XCTAssertEqual(keymap.conflicts(binding("cmd+f"), for: blame.id, in: commands).map(\.title), ["Find…"])
        XCTAssertEqual(keymap.conflicts(binding("ctrl+-"), for: blame.id, in: commands).map(\.title), ["Back"])
        XCTAssertTrue(keymap.conflicts(binding("cmd+f"), for: commands[0].id, in: commands).isEmpty, "its own shortcut is no conflict")
        XCTAssertTrue(keymap.conflicts(.none, for: blame.id, in: commands).isEmpty)
        // Moving it: the other command loses the shortcut, and the map has no clash left.
        keymap.assign(binding("cmd+f"), to: blame, takingFrom: [commands[0]])
        XCTAssertEqual(keymap.binding(for: commands[0]), .none)
        XCTAssertTrue(keymap.clashes(in: commands).isEmpty)
        keymap.reset(commands[0])
        XCTAssertEqual(keymap.clashes(in: commands)[binding("cmd+f")]?.sorted(), ["performFindPanelAction:#1", "toggleBlame:"])
    }

    func testSavedAndReadBack() {
        var keymap = Keymap()
        keymap.assign(binding("shift+cmd+r"), to: commands[1])
        keymap.assign(.none, to: commands[0])
        let restored = Keymap.decode(keymap.encoded())
        XCTAssertEqual(restored, keymap)
        XCTAssertEqual(restored.binding(for: commands[1]), binding("shift+cmd+r"))
        XCTAssertEqual(Keymap.decode(Data("not json".utf8)), Keymap())
        XCTAssertEqual(Keymap.decode(nil), Keymap())
    }

    func testSearchFindsTitlesMenusAndKeys() {
        let find = commands[1]
        XCTAssertTrue(find.matches("files", binding: find.defaultBinding))
        XCTAssertTrue(find.matches("edit find", binding: find.defaultBinding))
        XCTAssertTrue(find.matches("⇧⌘F", binding: find.defaultBinding))
        XCTAssertFalse(find.matches("blame", binding: find.defaultBinding))
        XCTAssertEqual(KeymapCommand.id(action: "performFindPanelAction:", tag: 12), "performFindPanelAction:#12")
        XCTAssertEqual(KeymapCommand.id(action: "undo:", tag: 0), "undo:")
    }
}
