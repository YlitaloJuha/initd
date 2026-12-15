import Foundation

/// One tab in the reader: a file, or the diff of a file against the last commit.
/// A tab is known by its kind and the file's absolute path, so opening the same file twice finds the same tab.
///
/// To add a kind of tab: add a case here (its raw value is saved, so never rename one), then teach
/// `ReaderViewController` how to load it (`ReaderDocument.load`) and how to label it (`TabItemView`).
struct ReaderTab: Codable, Equatable {
    /// `review` is the turn review of a repo: its path is the repo's folder, one review tab per repo.
    /// `compare` is a file as some revision changes it (`compare` says which: a commit, two branches, a pull
    /// request): one per file, so opening the same file from another commit or pull request points that tab at it.
    /// `pullRequest` is one pull request's details: its path is `ReaderPaths.pullRequestPath`, not a file.
    /// `transcript` is another app's Claude Code session, read-only: its path is the session's transcript (`.jsonl`).
    /// `merge` is a conflicted file in the merge view (yours, the result, theirs): its path is the file's.
    enum Kind: String, Codable { case file, diff, review, compare, pullRequest, transcript, merge }

    var kind: Kind
    /// Absolute path of the file.
    var path: String
    /// A preview tab (shown in italics) is replaced by the next file opened without "keep".
    var isPreview: Bool
    /// The first visible line (1-based, in the text as shown) when the tab was last left.
    var topLine: Int = 1
    /// What a `compare` tab shows; nil for every other kind.
    /// Its `file` is kept rather than worked out from the tab's path, which need not exist on disk (a file the
    /// revision adds) and so may be spelt differently from the repo's folder.
    var compare: DiffSubject?

    var id: String { Self.id(kind, path) }
    var name: String { (path as NSString).lastPathComponent }
    /// Only a file's own tab takes edits: a diff is never edited, and an old revision's least of all.
    var isEditable: Bool { kind == .file }
    /// The tab shows what is on disk now, so it is watched and reloads when the file changes. A `compare` tab names
    /// commits, which never change.
    var followsDisk: Bool { kind == .file || kind == .diff }

    static func id(_ kind: Kind, _ path: String) -> String { kind.rawValue + ":" + path }
}

/// A place to go back or forward to: a tab and the line at the top of it.
struct ReaderLocation: Codable, Equatable {
    var kind: ReaderTab.Kind
    var path: String
    var line: Int

    var id: String { ReaderTab.id(kind, path) }
}

/// The reader's tabs for one repo, with back and forward history and recently closed tabs. Pure state: the view
/// asks it what to show and tells it what the user did. Saved as JSON per repo, so tabs come back after a relaunch.
///
/// Rules, as in VS Code: a file opened without "keep" replaces the preview tab, never a kept one; opening a file
/// that already has a tab shows that tab; closing the active tab shows its right neighbour, else its left one.
struct ReaderState: Codable, Equatable {
    private(set) var tabs: [ReaderTab] = []
    private(set) var activeIndex: Int?
    private(set) var back: [ReaderLocation] = []
    private(set) var forward: [ReaderLocation] = []
    private(set) var closed: [ReaderTab] = []

    static let historyLimit = 50
    static let closedLimit = 20
    /// A jump within one file farther than this many lines is worth a step in the history.
    static let jumpLines = 30

    var active: ReaderTab? { activeIndex.map { tabs[$0] } }
    var isEmpty: Bool { tabs.isEmpty }

    /// Show only as much of the parent path as distinguishes like-named tabs.
    func disambiguation(for tab: ReaderTab) -> String? {
        let peers = tabs.filter { $0.path != tab.path && $0.name == tab.name }
        guard !peers.isEmpty else { return nil }
        let parent = (tab.path as NSString).deletingLastPathComponent
        let parts = parent.split(separator: "/")
        for count in parts.indices {
            let suffix = parts.suffix(count + 1).joined(separator: "/")
            if !peers.contains(where: { ($0.path as NSString).deletingLastPathComponent.hasSuffix("/" + suffix) }) {
                return suffix
            }
        }
        return parent
    }
    var canGoBack: Bool { !back.isEmpty }
    var canGoForward: Bool { !forward.isEmpty }
    var canReopen: Bool { closed.contains { tab in !tabs.contains { $0.id == tab.id } } }

    func index(of kind: ReaderTab.Kind, path: String) -> Int? {
        let id = ReaderTab.id(kind, path)
        return tabs.firstIndex { $0.id == id }
    }

    // MARK: Opening and switching

    /// Opens a file or a diff and makes it the active tab. A `compare` tab already open takes the new `compare`.
    mutating func open(_ kind: ReaderTab.Kind, path: String, keep: Bool, compare: DiffSubject? = nil) {
        if let existing = index(of: kind, path: path) {
            if keep { tabs[existing].isPreview = false }
            if let compare { tabs[existing].compare = compare }
            activate(existing)
            return
        }
        let from = location
        let tab = ReaderTab(kind: kind, path: path, isPreview: !keep, compare: compare)
        if !keep, let preview = tabs.firstIndex(where: \.isPreview) {
            tabs[preview] = tab
            activeIndex = preview
        } else {
            let at = activeIndex.map { $0 + 1 } ?? tabs.count
            tabs.insert(tab, at: at)
            activeIndex = at
        }
        record(from)
    }

    /// Opens a file as a kept tab beside the one in front without bringing it forward: Claude opening a file never
    /// moves what the user is reading. With no tab open it becomes the one in front. False when it was open already.
    @discardableResult
    mutating func openBehind(_ kind: ReaderTab.Kind, path: String, topLine: Int? = nil) -> Bool {
        if let existing = index(of: kind, path: path) {
            tabs[existing].isPreview = false
            if let topLine, existing != activeIndex { tabs[existing].topLine = max(1, topLine) }
            return false
        }
        var tab = ReaderTab(kind: kind, path: path, isPreview: false)
        if let topLine { tab.topLine = max(1, topLine) }
        guard let active = activeIndex else {
            tabs.append(tab)
            activeIndex = tabs.count - 1
            return true
        }
        tabs.insert(tab, at: active + 1)
        return true
    }

    mutating func activate(_ index: Int) {
        guard tabs.indices.contains(index), index != activeIndex else { return }
        let from = location
        activeIndex = index
        record(from)
    }

    /// The next or previous tab, wrapping round at the ends.
    mutating func cycle(by step: Int) {
        guard let current = activeIndex, tabs.count > 1 else { return }
        activate(((current + step) % tabs.count + tabs.count) % tabs.count)
    }

    /// A preview tab becomes an ordinary one: the next single click no longer replaces it.
    mutating func keep(_ index: Int) {
        guard tabs.indices.contains(index) else { return }
        tabs[index].isPreview = false
    }

    /// Where the active tab is scrolled to. The view reports it as the user scrolls.
    mutating func setTopLine(_ line: Int) {
        guard let activeIndex else { return }
        tabs[activeIndex].topLine = max(1, line)
    }

    /// Leaves a step in the history from where the active tab is now, however near the next place is: go to
    /// definition within one file is always a step Back undoes, as in JetBrains IDEs.
    mutating func remember() {
        guard let here = location else { return }
        push(here, onto: &back)
        forward.removeAll()
    }

    /// A jump within the active tab (to a line or a heading). A long one leaves a step in the history.
    mutating func jump(to line: Int) {
        guard let current = location else { return }
        if abs(line - current.line) > Self.jumpLines { push(current, onto: &back); forward.removeAll() }
        setTopLine(line)
    }

    // MARK: Moving

    /// Moves a tab so it ends up at `destination` (an index in the new order). The active tab stays the active
    /// one wherever it lands, and a moved preview tab is kept: you placed it, so the next file opened must not
    /// replace it there. Not a step in the history: the tabs show the same thing as before.
    mutating func move(from source: Int, to destination: Int) {
        guard tabs.indices.contains(source), tabs.indices.contains(destination) else { return }
        let activeID = active?.id
        let tab = tabs.remove(at: source)
        tabs.insert(tab, at: destination)
        if source != destination { tabs[destination].isPreview = false }
        activeIndex = activeID.flatMap { id in tabs.firstIndex { $0.id == id } }
    }

    /// Moves the active tab one place left (negative) or right, stopping at the ends.
    mutating func moveActive(by step: Int) {
        guard let current = activeIndex else { return }
        let destination = min(max(current + step, 0), tabs.count - 1)
        move(from: current, to: destination)
    }

    /// Where a tab dropped in a gap of the strip ends up. Gaps are numbered 0 (before the first tab) to
    /// `count` (after the last); dropping right of a tab's own place counts the tab itself as gone.
    /// Nil when the drop leaves the tab where it was.
    static func destination(moving source: Int, toGap gap: Int, count: Int) -> Int? {
        guard (0..<count).contains(source), (0...count).contains(gap) else { return nil }
        let destination = gap > source ? gap - 1 : gap
        return destination == source ? nil : destination
    }

    // MARK: Closing

    mutating func close(_ index: Int) {
        guard tabs.indices.contains(index) else { return }
        let removed = tabs.remove(at: index)
        closed.removeAll { $0.id == removed.id }
        closed.append(removed)
        if closed.count > Self.closedLimit { closed.removeFirst(closed.count - Self.closedLimit) }
        guard let active = activeIndex else { return }
        if tabs.isEmpty {
            activeIndex = nil
        } else if active == index {
            activeIndex = min(index, tabs.count - 1) // the right neighbour has moved into this place; else the left one
        } else if active > index {
            activeIndex = active - 1
        }
    }

    mutating func closeOthers(than index: Int) {
        guard tabs.indices.contains(index) else { return }
        let kept = tabs[index].id
        for other in tabs.indices.reversed() where tabs[other].id != kept { close(other) }
        activeIndex = tabs.isEmpty ? nil : 0
    }

    mutating func closeToTheRight(of index: Int) {
        guard tabs.indices.contains(index) else { return }
        for other in tabs.indices.reversed() where other > index { close(other) }
    }

    mutating func closeAll() {
        for index in tabs.indices.reversed() { close(index) }
    }

    /// Opens the most recently closed tab that is not open again already, where it was scrolled to.
    @discardableResult
    mutating func reopenClosed() -> ReaderTab? {
        while let tab = closed.popLast() {
            guard index(of: tab.kind, path: tab.path) == nil else { continue }
            open(tab.kind, path: tab.path, keep: true, compare: tab.compare)
            setTopLine(tab.topLine)
            return active
        }
        return nil
    }

    /// Drops tabs whose files are gone (after a relaunch, say). Diff tabs stay: a deleted file still has a diff.
    mutating func removeMissing(_ exists: (String) -> Bool) {
        for index in tabs.indices.reversed() where tabs[index].kind == .file && !exists(tabs[index].path) { close(index) }
        closed.removeAll { $0.kind == .file && !exists($0.path) }
    }

    /// Drops other apps' sessions (`transcript` tabs) after a relaunch: they were watched while open, and by now the
    /// session may have ended. Their history steps go too, so Back never brings one back.
    mutating func removeTranscripts() {
        for index in tabs.indices.reversed() where tabs[index].kind == .transcript { close(index) }
        closed.removeAll { $0.kind == .transcript }
        back.removeAll { $0.kind == .transcript }
        forward.removeAll { $0.kind == .transcript }
    }

    // MARK: History

    /// Goes back one step. Returns where to scroll to; a tab closed since is opened again.
    @discardableResult
    mutating func goBack() -> ReaderLocation? {
        step(backwards: true)
    }

    @discardableResult
    mutating func goForward() -> ReaderLocation? {
        step(backwards: false)
    }

    private var location: ReaderLocation? {
        active.map { ReaderLocation(kind: $0.kind, path: $0.path, line: $0.topLine) }
    }

    private mutating func step(backwards: Bool) -> ReaderLocation? {
        let here = location
        while let next = backwards ? back.popLast() : forward.popLast() {
            if next == here { continue } // already there
            if let here {
                if backwards { push(here, onto: &forward) } else { push(here, onto: &back) }
            }
            if let existing = index(of: next.kind, path: next.path) {
                activeIndex = existing
            } else {
                let at = activeIndex.map { $0 + 1 } ?? tabs.count
                // A closed compare tab comes back pointing where it did.
                let compare = closed.last { $0.id == next.id }?.compare
                tabs.insert(ReaderTab(kind: next.kind, path: next.path, isPreview: false, compare: compare), at: at)
                activeIndex = at
            }
            setTopLine(next.line)
            return next
        }
        return nil
    }

    /// A new step in the history, from where the user was.
    private mutating func record(_ from: ReaderLocation?) {
        guard let from, from.id != location?.id else { return }
        push(from, onto: &back)
        forward.removeAll()
    }

    private func push(_ entry: ReaderLocation, onto stack: inout [ReaderLocation]) {
        if stack.last == entry { return }
        stack.append(entry)
        if stack.count > Self.historyLimit { stack.removeFirst(stack.count - Self.historyLimit) }
    }
}

/// Where the reader and the conversation go when there is room for both, and when there is not.
enum ReaderLayout {
    enum Focus: String, Codable { case reader, conversation }

    struct Visible: Equatable {
        let reader: Bool
        let conversation: Bool
    }

    /// - width: the main area's width; `minimum`: the least either pane may have; `divider`: the line between them.
    /// - readerOnly: the user hid the conversation (View ▸ Reader Only).
    /// - focus: which pane shows when only one fits.
    static func visible(width: Double, minimum: Double, divider: Double, hasTabs: Bool, readerOnly: Bool, focus: Focus) -> Visible {
        guard hasTabs else { return Visible(reader: false, conversation: true) }
        if fitsBoth(width: width, minimum: minimum, divider: divider) {
            return Visible(reader: true, conversation: !readerOnly)
        }
        return focus == .reader ? Visible(reader: true, conversation: false) : Visible(reader: false, conversation: true)
    }

    static func fitsBoth(width: Double, minimum: Double, divider: Double) -> Bool {
        width >= minimum * 2 + divider
    }

    /// The reader's width when both panes show: its share of the width, kept clear of both minimums.
    static func readerWidth(total: Double, share: Double, minimum: Double, divider: Double) -> Double {
        let wanted = (total * share).rounded()
        return max(minimum, min(wanted, total - divider - minimum))
    }
}
