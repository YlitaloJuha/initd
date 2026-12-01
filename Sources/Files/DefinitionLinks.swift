import AppKit

/// ⌘ held over a name in code underlines it as a link, as JetBrains IDEs do, when it has a definition to go to;
/// ⌘-click goes there. The underline is a temporary attribute of the layout manager: the text, its colours and its
/// undo history are never touched. Everything here is a dictionary lookup on the main thread; finding the
/// definition is the window controller's (MainWindowController+Navigation.swift).
final class DefinitionLinks: NSResponder {
    /// Whether a name has a definition to go to. Asked as the pointer moves: keep it cheap.
    var canFollow: ((String) -> Bool)?
    /// ⌘-click on a name that has one: its range in the text.
    var onFollow: ((NSRange) -> Void)?
    /// Links only while code is shown.
    var isActive: (() -> Bool)?

    private weak var textView: NSTextView?
    private var monitor: Any?
    private(set) var underlined: NSRange?

    func attach(to textView: NSTextView) {
        self.textView = textView
        textView.addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
                                                owner: self, userInfo: nil))
        // ⌘ pressed or let go while the pointer rests, and ⌘-click, reach the window before the text view.
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.flagsChanged, .leftMouseDown, .keyDown, .scrollWheel]) { [weak self] event in
            self?.handle(event) ?? event
        }
    }

    deinit {
        if let monitor { NSEvent.removeMonitor(monitor) }
    }

    override func mouseMoved(with event: NSEvent) { update(event.modifierFlags) }
    override func mouseExited(with event: NSEvent) { clear() }

    private func handle(_ event: NSEvent) -> NSEvent? {
        guard let textView, event.window === textView.window else { return event }
        switch event.type {
        case .flagsChanged:
            update(event.modifierFlags)
        case .leftMouseDown:
            guard Self.commandOnly(event.modifierFlags), let range = link(at: event.locationInWindow) else {
                clear()
                return event
            }
            clear()
            onFollow?(range)
            return nil
        default:
            clear()
        }
        return event
    }

    private static func commandOnly(_ flags: NSEvent.ModifierFlags) -> Bool {
        flags.intersection([.command, .shift, .option, .control]) == .command
    }

    /// Underlines the name under the pointer while ⌘ (alone) is held, and only that one.
    private func update(_ flags: NSEvent.ModifierFlags) {
        guard Self.commandOnly(flags), let window = textView?.window, let range = link(at: window.mouseLocationOutsideOfEventStream) else {
            clear()
            return
        }
        show(range)
    }

    /// The name at a point in window coordinates, if it has a definition. The point must be on the text itself,
    /// not in the empty space after a line's end.
    func link(at windowPoint: NSPoint) -> NSRange? {
        guard isActive?() ?? false, let textView, !textView.isHiddenOrHasHiddenAncestor,
              let manager = textView.layoutManager, let container = textView.textContainer else { return nil }
        let point = textView.convert(windowPoint, from: nil)
        guard textView.visibleRect.contains(point) else { return nil }
        let origin = textView.textContainerOrigin
        let local = NSPoint(x: point.x - origin.x, y: point.y - origin.y)
        let glyph = manager.glyphIndex(for: local, in: container)
        guard glyph < manager.numberOfGlyphs,
              manager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).contains(local) else { return nil }
        let text = textView.string as NSString
        let index = manager.characterIndexForGlyph(at: glyph)
        guard index < text.length, CodeWords.isIdentifier(text.character(at: index)),
              let range = CodeWords.identifier(at: index, in: text) else { return nil }
        let name = text.substring(with: range)
        guard !CodeWords.isKeyword(name), canFollow?(name) ?? false else { return nil }
        return range
    }

    /// Draws the link look on a range: the link colour, underlined, and the pointing hand.
    func show(_ range: NSRange) {
        guard range != underlined, let manager = textView?.layoutManager else { return }
        clear()
        manager.addTemporaryAttributes([.underlineStyle: NSUnderlineStyle.single.rawValue, .foregroundColor: Theme.link], forCharacterRange: range)
        underlined = range
        NSCursor.pointingHand.set()
    }

    func clear() {
        guard let range = underlined else { return }
        underlined = nil
        if let manager = textView?.layoutManager, NSMaxRange(range) <= (textView?.textStorage?.length ?? 0) {
            manager.removeTemporaryAttribute(.underlineStyle, forCharacterRange: range)
            manager.removeTemporaryAttribute(.foregroundColor, forCharacterRange: range)
        }
        NSCursor.iBeam.set()
    }
}

// MARK: - What navigation needs from the editor

extension FileViewController {
    /// Code shown as text (not a diff, a rendered page or a picture): what go to definition and usages read.
    var showsCode: Bool { isCode && diff == nil && !textView.isHiddenOrHasHiddenAncestor }

    /// The name at the caret (or the selection, when it is one name), and its range.
    var nameAtCaret: (name: String, range: NSRange)? {
        guard showsCode else { return nil }
        let text = textView.string as NSString
        let selection = textView.selectedRange()
        guard let range = CodeWords.identifier(at: selection.location, in: text) else { return nil }
        if selection.length > 0, !NSEqualRanges(range, selection), NSMaxRange(selection) > NSMaxRange(range) { return nil }
        return (text.substring(with: range), range)
    }

    /// The 1-based line of a character.
    func line(of location: Int) -> Int {
        TextSelection(in: textView.string as NSString, location: location, length: 0).line
    }

    /// Where a range of the text is on the screen, for a list to open under it.
    func screenRect(of range: NSRange) -> NSRect? {
        guard let manager = textView.layoutManager, let container = textView.textContainer, let window = textView.window else { return nil }
        let glyphs = manager.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
        var rect = manager.boundingRect(forGlyphRange: glyphs, in: container)
        rect.origin.x += textView.textContainerOrigin.x
        rect.origin.y += textView.textContainerOrigin.y
        return window.convertToScreen(textView.convert(rect, to: nil))
    }

    /// Puts the caret on a name at a line and column (UTF-16), selected, and keeps it in view.
    func selectName(line: Int, column: Int, length: Int) {
        let text = textView.string as NSString
        let start = FileViewController.start(ofLine: line, in: text)
        let location = min(start + column, text.length)
        textView.setSelectedRange(NSRange(location: location, length: min(length, text.length - location)))
        textView.scrollRangeToVisible(textView.selectedRange())
    }
}
