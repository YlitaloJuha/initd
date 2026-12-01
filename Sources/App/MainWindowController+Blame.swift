import AppKit

/// View ▸ Git Blame: who last changed each block of lines of the file in front, in the gutter (`ReaderBlame`, drawn
/// by `BlameGutter.swift`, read by `Core/FileBlame.swift`). Also on the gutter's right-click menu.
///
///   -open blame                  turn it on (`blame:off` turns it off)
///   -open blametip:<line>[|<png>]  the popover of the block holding that line, as the pointer would show it; with a
///                                file name its picture is written there
///   -open blameclick:<line>      click that line's block: its commit's diff of the file
///   -open blamereport:<file>     the blocks as text
extension MainWindowController {
    @objc func toggleBlame(_ sender: Any?) {
        ReaderBlame.of(reader).toggle()
    }

    /// Ticked while it is on; there is something to blame while a file's code is in front.
    func validateBlameMenuItem(_ item: NSMenuItem) -> Bool {
        item.state = ReaderBlame.of(reader).isOn ? .on : .off
        return tools.layout.isShown(.editor) && reader.active?.kind == .file && reader.document.isCode
    }

    func blameLaunchAction(_ name: String, _ argument: String) -> Bool {
        let blame = ReaderBlame.of(reader)
        switch name {
        case "blame":
            blame.set(argument != "off")
        case "blametip":
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            guard let line = parts.first.flatMap({ Int($0) }) else { break }
            blame.whenShown { ruler, file in
                guard file.block(containing: line) != nil, let rect = ruler.rect(of: line...line, width: ruler.blameColumn?.width ?? 0) else { return }
                ruler.hoverBlame(at: NSPoint(x: rect.midX, y: rect.midY))
                guard parts.count > 1 else { return }
                // After the popover's wind-up, as the pointer resting there would see it.
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { Tooltips.shared.writePicture(to: parts[1]) }
            }
        case "blameclick":
            guard let line = Int(argument) else { break }
            blame.whenShown { _, file in
                if let block = file.block(containing: line) { blame.open(block) }
            }
        case "blamereport":
            blame.whenShown { _, _ in try? blame.report.write(toFile: argument, atomically: true, encoding: .utf8) }
        default:
            return false
        }
        return true
    }
}
