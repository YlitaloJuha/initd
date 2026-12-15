import AppKit

/// The editor's two groups (`EditorGroupsController`): View ▸ Split Right (⌘\), moving the tab in front to the other
/// group (⌃⌘→, ⌃⌘←), Focus Other Group, Close Group. Focus follows the click; the menu commands and `reader` are
/// the focused group's.
///
///   -open "split:<path>"            open a file and split right: the same file in both groups, one buffer
///   -open "movetabgroup:<right|left>" the tab in front to the other group
///   -open "focusgroup:<left|right>"  give a group the focus, as a click in it does
///   -open closegroup                close the focused group's tabs
///   -open "groupreport:<file>[|<seconds>]"  both groups' tabs, the focus, and whether a shared file is one buffer
extension MainWindowController {
    // MARK: Actions

    @objc func splitEditorRight(_ sender: Any?) {
        main.reveal(.reader)
        editor.groups.splitRight()
    }

    @objc func moveTabToRightGroup(_ sender: Any?) { editor.groups.moveTab(right: true) }
    @objc func moveTabToLeftGroup(_ sender: Any?) { editor.groups.moveTab(right: false) }

    /// Focus Other Group: the keyboard's way across, where a click is the mouse's.
    @objc func focusOtherEditorGroup(_ sender: Any?) {
        guard let other = editor.groups.other else { return }
        editor.groups.focus(other)
        window?.makeFirstResponder(other.document.textView)
    }

    @objc func closeEditorGroup(_ sender: Any?) { editor.groups.closeGroup() }

    /// This area's part of `validateMenuItem`; nil for items that are not its own.
    func validateEditorGroupsMenuItem(_ item: NSMenuItem) -> Bool? {
        let inView = main.overlay == nil && store.editorFolder != nil && main.visible.reader
        switch item.action {
        case #selector(splitEditorRight(_:)): return inView && editor.groups.canSplitRight
        case #selector(moveTabToRightGroup(_:)): return inView && editor.groups.canMoveTab(right: true)
        case #selector(moveTabToLeftGroup(_:)): return inView && editor.groups.canMoveTab(right: false)
        case #selector(focusOtherEditorGroup(_:)): return inView && editor.groups.other != nil
        case #selector(closeEditorGroup(_:)): return inView && editor.groups.canCloseGroup
        default: return nil
        }
    }

    // MARK: Launch actions

    func editorGroupsLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        case "split":
            if !argument.isEmpty, let repo = store.activeWorkingCopy {
                NotificationCenter.default.post(name: .openFile, object: repo.url.appendingPathComponent(argument), userInfo: ["keep": true])
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in self?.splitEditorRight(nil) }
        case "movetabgroup":
            if argument == "left" { moveTabToLeftGroup(nil) } else { moveTabToRightGroup(nil) }
        case "focusgroup":
            let groups = editor.groups
            if let group = argument == "right" ? groups.secondary : groups.primary { groups.focus(group) }
        case "closegroup":
            closeEditorGroup(nil)
        case "groupreport":
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            let wait = parts.count > 1 ? Double(parts[1]) ?? 1 : 1
            DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
                guard let self, let path = parts.first else { return }
                try? self.groupReport().write(toFile: path, atomically: true, encoding: .utf8)
            }
        default:
            return false
        }
        return true
    }

    /// Each group's tabs (the one in front marked), which has the focus, and for a file in front of both whether
    /// they show one buffer.
    private func groupReport() -> String {
        let groups = editor.groups
        var lines = ["Split: \(groups.isSplit ? "yes" : "no")"]
        for (name, group) in [("left", groups.primary), ("right", groups.secondary)] {
            guard let group else { continue }
            let tabs = group.state.tabs.map { ($0.id == group.active?.id ? "*" : "") + $0.name + (group.buffers[$0.path]?.isDirty == true ? " (unsaved)" : "") }
            lines.append("\(name)\(groups.focused === group ? " (focus)" : ""): " + tabs.joined(separator: ", "))
            if let clip = group.document.textView.enclosingScrollView?.contentView {
                lines.append("  width \(Int(clip.bounds.width)), scrolled to x \(Int(clip.bounds.origin.x)) (resting at \(Int(-clip.contentInsets.left)))")
            }
        }
        if let left = groups.primary.document.buffer, let right = groups.secondary?.document.buffer, left.path == right.path {
            lines.append("Same buffer: \(left === right ? "yes" : "no") · same text: \(left.storage.string == groups.secondary?.document.textView.string ? "yes" : "no")")
        }
        lines.append("Menus: " + [("Split Right", #selector(splitEditorRight(_:))), ("Move Tab to Right Group", #selector(moveTabToRightGroup(_:))),
                                  ("Move Tab to Left Group", #selector(moveTabToLeftGroup(_:))), ("Close Group", #selector(closeEditorGroup(_:)))]
            .map { "\($0.0) \(validateMenuItem(NSMenuItem(title: $0.0, action: $0.1, keyEquivalent: "")) ? "on" : "off")" }.joined(separator: ", "))
        return lines.joined(separator: "\n") + "\n"
    }
}
