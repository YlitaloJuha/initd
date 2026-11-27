import AppKit

/// Reading files and diffs: tab and history commands, the status bar toggle, and their launch actions.
extension MainWindowController {
    // MARK: Actions

    /// File ▸ Close Tab (⌘W). In another window (Settings) it closes that window instead.
    @objc func closeReaderTab(_ sender: Any?) {
        if let key = NSApp.keyWindow, key !== window {
            key.performClose(sender)
            return
        }
        reader.closeActive()
    }

    @objc func closeOtherReaderTabs(_ sender: Any?) { reader.closeOthers() }

    @objc func reopenClosedReaderTab(_ sender: Any?) {
        main.reveal(.reader)
        reader.reopenClosed()
    }

    /// File ▸ Keep Tab Open: the preview tab stays when the next file opens.
    @objc func keepReaderTabOpen(_ sender: Any?) { reader.keepActive() }

    @objc func goBackInReader(_ sender: Any?) {
        main.reveal(.reader)
        reader.goBack()
    }

    @objc func goForwardInReader(_ sender: Any?) {
        main.reveal(.reader)
        reader.goForward()
    }

    @objc func showNextReaderTab(_ sender: Any?) {
        main.reveal(.reader)
        reader.cycle(by: 1)
    }

    @objc func showPreviousReaderTab(_ sender: Any?) {
        main.reveal(.reader)
        reader.cycle(by: -1)
    }

    /// Go ▸ Move Tab Left / Right: the active tab swaps with its neighbour, as dragging it one place would.
    @objc func moveReaderTabLeft(_ sender: Any?) { reader.moveActive(by: -1) }
    @objc func moveReaderTabRight(_ sender: Any?) { reader.moveActive(by: 1) }

    /// View ▸ Reader Only: hide the conversation while reading, or switch between the two when only one fits.
    @objc func toggleReaderOnly(_ sender: Any?) {
        main.toggleReaderOnly()
    }

    /// View ▸ Show Status Bar.
    @objc func toggleStatusBar(_ sender: Any?) {
        root.showsStatusBar.toggle()
        UserDefaults.standard.set(root.showsStatusBar, forKey: "showStatusBar")
    }

    /// View ▸ Word Wrap (⌥Z) and the breadcrumb's "Wrap": code wraps at the edge or runs on. One setting for all
    /// code, kept between launches; prose and markdown always wrap.
    @objc func toggleWordWrap(_ sender: Any?) {
        CodeLayout.toggleWrap()
    }

    /// View ▸ Markdown Source: the markdown file in front as its own text, or rendered again.
    @objc func toggleMarkdownSource(_ sender: Any?) {
        reader.setMarkdownMode(MarkdownMode.current == .source ? .preview : .source)
    }

    /// A localhost link in a markdown file opens beside the app, as a script's local address does.
    func openInSideBrowser(_ url: URL) {
        browser.load(url.absoluteString)
        if browserItem.isCollapsed { browserItem.animator().isCollapsed = false }
    }

    // MARK: Menu enabling

    /// True while the reader's tabs are on screen.
    private var readerInView: Bool { main.overlay == nil && store.selected != nil && main.visible.reader }
    /// True while the repo in front has tabs, shown or not.
    private var readerHasTabs: Bool { main.overlay == nil && store.selected != nil && reader.hasTabs }

    /// The reader's part of `validateMenuItem`; nil for items that are not the reader's.
    func validateReaderMenuItem(_ item: NSMenuItem) -> Bool? {
        switch item.action {
        case #selector(closeReaderTab(_:)):
            if let key = NSApp.keyWindow, key !== window { return true }
            return readerInView
        case #selector(closeOtherReaderTabs(_:)):
            return readerInView && reader.tabCount > 1
        case #selector(reopenClosedReaderTab(_:)):
            return main.overlay == nil && store.selected != nil && reader.canReopen
        case #selector(keepReaderTabOpen(_:)):
            return readerInView && reader.activeIsPreview
        case #selector(goBackInReader(_:)):
            return readerHasTabs && reader.canGoBack
        case #selector(goForwardInReader(_:)):
            return readerHasTabs && reader.canGoForward
        case #selector(showNextReaderTab(_:)), #selector(showPreviousReaderTab(_:)):
            return readerHasTabs && reader.tabCount > 1
        case #selector(moveReaderTabLeft(_:)):
            return readerInView && (reader.activeTabIndex ?? 0) > 0
        case #selector(moveReaderTabRight(_:)):
            return readerInView && reader.activeTabIndex.map { $0 < reader.tabCount - 1 } ?? false
        case #selector(toggleReaderOnly(_:)):
            item.state = main.conversationHidden ? .on : .off
            return readerHasTabs
        case #selector(toggleStatusBar(_:)):
            item.state = root.showsStatusBar ? .on : .off
            return true
        case #selector(toggleWordWrap(_:)):
            item.state = CodeLayout.wrapsCode ? .on : .off
            return readerInView && reader.canToggleWrap
        case #selector(toggleMarkdownSource(_:)):
            item.state = MarkdownMode.current == .source ? .on : .off
            return readerInView && reader.showsMarkdown
        default:
            return nil
        }
    }

    // MARK: Launch actions

    /// The first visible view whose accessibility label is `label` (case-insensitive).
    private static func find(_ label: String, in view: NSView) -> NSView? {
        if !view.isHiddenOrHasHiddenAncestor, view.accessibilityLabel()?.caseInsensitiveCompare(label) == .orderedSame { return view }
        for child in view.subviews {
            if let found = find(label, in: child) { return found }
        }
        return nil
    }

    /// `file:<path>` and `preview:<path>` open a preview tab, as a click in the tree does; `tabs:<a>,<b>` opens
    /// kept tabs with the last in front; `diff:<path>` the changes in a file; `line:<path>:<n>` and
    /// `anchor:<path>#<heading>` open at a place. `back`, `forward`, `closetab`, `closeall`, `nexttab`, `reopen`, `keep`,
    /// `readeronly` and `conversation` act as their menu items do; `readermenus` notes which of them are enabled.
    /// `claudechanged:<path>` marks a file as changed by Claude; `homefile:<path>` opens a file of the home repo, as
    /// the Home screen does. `press:<label>` presses an AppKit control by its accessibility label, and
    /// `snapshot:[<seconds>|]<file.png>` draws the window into a file: both for when the display is asleep or the
    /// accessibility API cannot see into a background window. `statusdemo` fills Claude's status bar slots.
    func readerLaunchAction(_ name: String, _ argument: String) -> Bool {
        let repo = store.activeWorkingCopy
        func url(_ path: String) -> URL? { repo.map { $0.url.appendingPathComponent(path) } }
        switch name {
        case "file", "preview":
            guard !argument.isEmpty, let file = url(argument) else { break }
            NotificationCenter.default.post(name: .openFile, object: file)
        case "tabs":
            for path in argument.split(separator: ",") {
                guard let file = url(String(path)) else { continue }
                NotificationCenter.default.post(name: .openFile, object: file, userInfo: ["keep": true])
            }
        case "diff":
            guard !argument.isEmpty else { break }
            NotificationCenter.default.post(name: .openDiff, object: argument)
        case "line":
            guard let colon = argument.lastIndex(of: ":"), let line = Int(argument[argument.index(after: colon)...]), let file = url(String(argument[..<colon])) else { break }
            NotificationCenter.default.post(name: .openFile, object: file, userInfo: ["keep": true, "line": line])
        case "anchor":
            let parts = argument.split(separator: "#", maxSplits: 1).map(String.init)
            guard parts.count == 2, let file = url(parts[0]) else { break }
            NotificationCenter.default.post(name: .openFile, object: file, userInfo: ["keep": true, "anchor": parts[1]])
        case "back": goBackInReader(nil)
        case "forward": goForwardInReader(nil)
        case "closetab": reader.closeActive()
        case "closeall": reader.closeAll()
        case "nexttab": showNextReaderTab(nil)
        case "movetab": // "movetab:left", "movetab:right" (the menu items) or "movetab:<from>,<to>" (what a drop does)
            switch argument {
            case "left": moveReaderTabLeft(nil)
            case "right": moveReaderTabRight(nil)
            default:
                let parts = argument.split(separator: ",").compactMap { Int($0) }
                if parts.count == 2 { reader.move(from: parts[0], to: parts[1]) }
            }
        case "tabdrag": // "tabdrag:<tab>,<gap>": a drag held mid-way, the tab dimmed and the line at gap 0…count
            let parts = argument.split(separator: ",").compactMap { Int($0) }
            if parts.count == 2 { reader.previewDrag(source: parts[0], gap: parts[1]) }
        case "reopen": reopenClosedReaderTab(nil)
        case "keep": keepReaderTabOpen(nil)
        case "readeronly": toggleReaderOnly(nil)
        case "conversation": main.reveal(.conversation)
        case "claudechanged":
            guard let file = url(argument) else { break }
            NotificationCenter.default.post(name: .claudeChangedFiles, object: [file])
        case "homefile": // what a row on the Home screen does: open a file of the home repo
            guard let home = store.home else { break }
            NotificationCenter.default.post(name: .openFile, object: home.url.appendingPathComponent(argument))
        case "press":
            // Presses an AppKit control in this window by its accessibility label, as scripts/press.swift would,
            // for when the accessibility API cannot see into the window (a window opened in the background).
            guard let root = window?.contentView, let control = Self.find(argument, in: root) else {
                NSLog("initd: nothing labelled %@", argument)
                break
            }
            if let button = control as? NSButton { button.performClick(nil) } else { _ = control.accessibilityPerformPress() }
        case "snapshot":
            // "snapshot:<file.png>" or "snapshot:<seconds>|<file.png>": draws the window into a PNG a moment (or
            // that many seconds) later, without the screen. For checks while the display is asleep, when
            // screencapture only gets black.
            let parts = argument.split(separator: "|", maxSplits: 1).map(String.init)
            let delay = parts.count == 2 ? Double(parts[0]) ?? 2 : 2
            let path = parts.last ?? argument
            DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
                guard let frame = self?.window?.contentView?.superview else { return }
                guard let rep = frame.bitmapImageRepForCachingDisplay(in: frame.bounds) else { return }
                frame.cacheDisplay(in: frame.bounds, to: rep)
                try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
            }
        case "readermenus": // the menu bar cannot be pictured: say which reader commands are enabled now
            let commands: [(String, Selector)] = [
                ("Close Tab", #selector(closeReaderTab(_:))), ("Close Other Tabs", #selector(closeOtherReaderTabs(_:))),
                ("Reopen Closed Tab", #selector(reopenClosedReaderTab(_:))), ("Keep Tab Open", #selector(keepReaderTabOpen(_:))),
                ("Back", #selector(goBackInReader(_:))), ("Forward", #selector(goForwardInReader(_:))),
                ("Next Tab", #selector(showNextReaderTab(_:))), ("Reader Only", #selector(toggleReaderOnly(_:))),
                ("Move Tab Left", #selector(moveReaderTabLeft(_:))), ("Move Tab Right", #selector(moveReaderTabRight(_:))),
            ]
            let enabled = commands.filter { validateMenuItem(NSMenuItem(title: $0.0, action: $0.1, keyEquivalent: "")) }.map(\.0)
            chat.appendNote("Enabled: " + (enabled.isEmpty ? "none" : enabled.joined(separator: ", ")) + ".")
        case "statusdemo":
            status.claude = .waiting
            status.model = "Opus"
            status.context = 0.62
            status.permissionMode = "Ask before edits"
        case "wrap": // "wrap:on" or "wrap:off" sets View ▸ Word Wrap; "wrap" flips it
            if argument.isEmpty || (argument == "on") != CodeLayout.wrapsCode { CodeLayout.toggleWrap() }
        case "markdown": // "markdown:source" or "markdown:preview", as the breadcrumb's switch does
            guard let mode = MarkdownMode(rawValue: argument) else { break }
            // The file may still be loading: wait until it is in front.
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in
                if self?.reader.showsMarkdown == true { self?.reader.setMarkdownMode(mode) } else { MarkdownMode.current = mode }
            }
        case "link": // "link:<href>": what clicking that link in the markdown file in front does
            guard let url = URL(string: argument) else { break }
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in _ = self?.reader.follow(url) }
        default: return false
        }
        return true
    }
}
