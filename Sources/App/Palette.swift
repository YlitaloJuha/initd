import AppKit
import os

/// ⌘K. The only search in the app: files (by name and path), lines (`cart:42`, `:42`), headings and symbols (`@`),
/// text in the repo (`#`), commands (`>`), and repos, branches, screens and pull requests; or, with ⌘Return, the typed
/// text goes to Claude in the active repo. The query syntax is in Core/PaletteQuery.swift, the ranking in
/// Core/PaletteRanking.swift, the sources in PaletteSources.swift.
final class PaletteController: NSObject, NSTextFieldDelegate, NSTableViewDataSource, NSTableViewDelegate, NSWindowDelegate {
    /// The always-there rows, for a window that is not a `PaletteHost`. The host's own list wins.
    var provider: (() -> [PaletteItem])?
    /// ⌘Return, for a window that is not a `PaletteHost`.
    var onAsk: ((String) -> Void)?

    private weak var host: PaletteHost?
    private weak var anchor: NSWindow?
    private var registered: [PaletteSource] = []

    private let panel = PalettePanel(contentRect: NSRect(x: 0, y: 0, width: Metric.paletteWidth, height: Metric.paletteField),
                                     styleMask: [.borderless], backing: .buffered, defer: true)
    private let card = PaletteCard()
    private let field = PaletteField()
    private let modeIcon = NSImageView()
    private let table = NSTableView()
    private let scroll = NSScrollView()
    private let footer = PaletteFooter()
    private let lowerRule = RuleView()

    // What one open of the palette works with.
    private var fixed: [PaletteItem] = []
    private var sources: [PaletteSource] = []
    private var context = PaletteContext()

    // What the list shows.
    private enum Line {
        case header(PaletteSection, String?)
        case row(PaletteRow)
    }
    private var groups: [PaletteGroup<PaletteRow>] = []
    private var ask: PaletteItem?
    private var lines: [Line] = []
    private var selected: Int?
    /// The user moved the selection during this query, so rows that arrive later must not take it away.
    private var userMoved = false

    // The search in flight.
    private var task: Task<Void, Never>?
    private var generation = 0
    private var settled = true
    private var afterSettled: [() -> Void] = []

    private static let recentKey = "paletteRecent"
    private var recent: [String] {
        get { UserDefaults.standard.stringArray(forKey: Self.recentKey) ?? [] }
        set { UserDefaults.standard.set(newValue, forKey: Self.recentKey) }
    }

    /// Background test runs keep the palette up while the app is not active.
    private var background: Bool { UserDefaults.standard.bool(forKey: "background") }

    override init() {
        super.init()
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.hidesOnDeactivate = !background
        panel.isReleasedWhenClosed = false
        panel.level = .floating
        panel.delegate = self
        panel.contentView = card
        panel.onCommandReturn = { [weak self] in self?.perform(.ask) }
        panel.setAccessibilityLabel("Search or ask")

        field.placeholderAttributedString = NSAttributedString(string: "Search files, repos and commands, or ask Claude",
                                                               attributes: [.font: Self.fieldFont, .foregroundColor: Theme.faint])
        field.font = Self.fieldFont
        field.textColor = Theme.text
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.cell?.isScrollable = true
        field.cell?.wraps = false
        field.delegate = self
        field.setAccessibilityLabel("Search or ask Claude")

        modeIcon.contentTintColor = Theme.muted
        modeIcon.symbolConfiguration = .init(pointSize: IconSize.glyph, weight: .regular)
        modeIcon.setAccessibilityElement(false)

        let column = NSTableColumn(identifier: .init("row"))
        column.resizingMask = .autoresizingMask
        table.addTableColumn(column)
        table.headerView = nil
        table.style = .plain
        table.selectionHighlightStyle = .none
        table.intercellSpacing = .zero
        table.backgroundColor = .clear
        table.gridStyleMask = []
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.action = #selector(clicked)
        table.refusesFirstResponder = true

        scroll.documentView = table
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.contentInsets = NSEdgeInsets(top: Space.s, left: 0, bottom: Space.s, right: 0)
        scroll.automaticallyAdjustsContentInsets = false

        let upperRule = RuleView()
        for view in [modeIcon, field, upperRule, scroll, lowerRule, footer] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            card.addSubview(view)
        }
        NSLayoutConstraint.activate([
            modeIcon.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: Space.xl),
            modeIcon.widthAnchor.constraint(equalToConstant: IconSize.box),
            modeIcon.centerYAnchor.constraint(equalTo: card.topAnchor, constant: Metric.paletteField / 2),
            field.leadingAnchor.constraint(equalTo: modeIcon.trailingAnchor, constant: Space.m),
            field.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -Space.xl),
            field.centerYAnchor.constraint(equalTo: modeIcon.centerYAnchor),
            upperRule.topAnchor.constraint(equalTo: card.topAnchor, constant: Metric.paletteField),
            upperRule.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            upperRule.trailingAnchor.constraint(equalTo: card.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: upperRule.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: card.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: lowerRule.topAnchor),
            lowerRule.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            lowerRule.trailingAnchor.constraint(equalTo: card.trailingAnchor),
            lowerRule.bottomAnchor.constraint(equalTo: footer.topAnchor),
            footer.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            footer.trailingAnchor.constraint(equalTo: card.trailingAnchor),
            footer.bottomAnchor.constraint(equalTo: card.bottomAnchor),
            footer.heightAnchor.constraint(equalToConstant: Metric.row),
        ])

        // Files opened anywhere (the tree, a pin, the palette) count as recently used.
        NotificationCenter.default.addObserver(forName: .openFile, object: nil, queue: .main) { [weak self] note in
            guard let self, let url = note.object as? URL else { return }
            self.recent = PaletteRanking.recording(PaletteItems.fileID(url), in: self.recent)
        }
    }

    private static var fieldFont: NSFont { Theme.font(TextStyle.title3.weight(.regular)) }

    /// Adds a source for every later open, for code that has no place in `paletteSources()`.
    func register(_ source: PaletteSource) {
        registered.append(source)
    }

    var isVisible: Bool { panel.isVisible }

    // MARK: Opening and closing

    func toggle(over window: NSWindow?, query: String = "") {
        if panel.isVisible || revealing { close() } else { show(over: window, query: query) }
    }

    /// Opens the palette over `window` with `query` typed, or changes the text if it is already open.
    func show(over window: NSWindow?, query: String = "") {
        let opening = !panel.isVisible && !revealing
        if opening {
            anchor = window
            host = window?.windowController as? PaletteHost
            fixed = host?.paletteItems() ?? provider?() ?? []
            sources = (host?.paletteSources() ?? []) + registered
            panel.appearance = Theme.appearance
            groups = []
            lines = []
            selected = nil
            table.reloadData()
            prebuildIndex()
            // Shown with its first results, so it never opens empty and then jumps to size; a slow first frame
            // does not hold it back for long.
            revealing = true
            DispatchQueue.main.asyncAfter(deadline: .now() + Self.revealWait) { [weak self] in self?.reveal() }
        }
        field.stringValue = query
        queryChanged()
    }

    /// The longest the palette waits for its first results before it shows anyway.
    private static let revealWait: TimeInterval = 0.1
    private var revealing = false

    private func reveal() {
        guard revealing else { return }
        revealing = false
        resizeToFit()
        panel.alphaValue = 0
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(field)
        field.currentEditor()?.selectedRange = NSRange(location: (field.stringValue as NSString).length, length: 0)
        animateIn()
    }

    func close() {
        revealing = false
        guard panel.isVisible else { return }
        task?.cancel()
        let finish = { [panel] in
            panel.orderOut(nil)
            panel.alphaValue = 1
        }
        NSAnimationContext.runAnimationGroup({ context in
            context.duration = Motion.overlayOut
            context.timingFunction = Theme.timing(Motion.easeIn)
            panel.animator().alphaValue = 0
        }, completionHandler: finish)
    }

    func windowDidResignKey(_ notification: Notification) {
        // Clicking elsewhere closes it, as a menu would; background test runs are never key, so they keep it.
        if !background { close() }
    }

    private func animateIn() {
        NSAnimationContext.runAnimationGroup { context in
            context.duration = Motion.overlayIn
            context.timingFunction = Theme.timing(Motion.enter)
            panel.animator().alphaValue = 1
        }
        guard !Theme.reduceMotion, let layer = card.layer else { return }
        // Scale up from just under full size, about the card's centre; with Reduce Motion it only fades.
        let centre = CGPoint(x: card.bounds.midX, y: card.bounds.midY)
        var start = CATransform3DMakeTranslation(centre.x, centre.y, 0)
        start = CATransform3DScale(start, Motion.overlayScale, Motion.overlayScale, 1)
        start = CATransform3DTranslate(start, -centre.x, -centre.y, 0)
        let grow = CABasicAnimation(keyPath: "transform")
        grow.fromValue = start
        grow.toValue = CATransform3DIdentity
        grow.duration = Motion.overlayIn
        grow.timingFunction = Theme.timing(Motion.enter)
        layer.add(grow, forKey: "open")
    }

    /// The file index of the active repo is built (or refreshed) as soon as the palette opens, before the first letter.
    private func prebuildIndex() {
        guard let repo = host?.paletteContext.repo else { return }
        let skipping = host?.paletteContext.skipping ?? SkippedFolders.names
        Task.detached(priority: .userInitiated) {
            _ = await FileIndexStore.shared.list(for: repo.url, skipping: skipping, maxAge: FileSource.maxAge)
        }
    }

    // MARK: Size and place

    private func height(forListHeight list: CGFloat) -> CGFloat {
        let insets = list > 0 ? Space.s * 2 : 0
        return Metric.paletteField + Stroke.hairline + list + insets + Stroke.hairline + Metric.row
    }


    /// Top-anchored: the field stays put while the list grows or shrinks below it.
    private func place(height: CGFloat) {
        var frame = panel.frame
        if !panel.isVisible || frame.width != Metric.paletteWidth {
            let area = anchor?.frame ?? NSScreen.main?.visibleFrame ?? .zero
            let top = area.maxY - area.height / 6
            frame = NSRect(x: area.midX - Metric.paletteWidth / 2, y: top - height, width: Metric.paletteWidth, height: height)
        } else {
            frame.origin.y = frame.maxY - height
            frame.size.height = height
        }
        panel.setFrame(frame, display: true)
        panel.invalidateShadow()
    }

    /// Tall enough for the first `paletteMaxRows` results and the labels among them, so no row is ever cut in half.
    private func resizeToFit() {
        var list: CGFloat = 0
        var results = 0
        for line in lines {
            if case .row = line {
                guard results < Metric.paletteMaxRows else { break }
                results += 1
            }
            list += rowHeight(line)
        }
        place(height: height(forListHeight: list))
    }

    // MARK: Searching

    func controlTextDidChange(_ notification: Notification) {
        queryChanged()
    }

    private func queryChanged() {
        generation += 1
        let generation = generation
        task?.cancel()
        settled = false
        userMoved = false
        started = Date()
        let text = field.stringValue
        let query = PaletteQuery.parse(text)
        modeIcon.image = NSImage(systemSymbolName: PaletteIcons.mode(query), accessibilityDescription: nil)
        context = host?.paletteContext ?? PaletteContext()
        context.recent = recent
        ask = askItem(text, query)

        // The search runs off the main thread and hands each frame back to it; a stale generation is dropped there.
        let show: @MainActor (PaletteUpdate) -> Void = { [weak self] update in self?.apply(update, generation: generation) }
        let done: @MainActor () -> Void = { [weak self] in self?.finished(generation) }
        let search = PaletteSearch(text: text, query: query, context: context, fixed: fixed, sources: sources) { update in
            await MainActor.run { show(update) }
        }
        task = Task.detached(priority: .userInitiated) {
            await search.run()
            await MainActor.run { done() }
        }
    }

    /// The last row while searching everything: send the text to Claude.
    private func askItem(_ text: String, _ query: PaletteQuery) -> PaletteItem? {
        let typed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard case .search = query, !typed.isEmpty else { return nil }
        let repo = context.repo
        return PaletteItem(id: "ask", section: .ask, title: "Ask Claude: “\(typed)”", subtitle: repo.map { "in \($0.name)" } ?? "open a repo first",
                           icon: .claude, keys: ["⌘", "↩"], enabled: repo != nil, remember: false) { [weak self] in self?.perform(.ask) }
    }

    private func apply(_ update: PaletteUpdate, generation: Int) {
        guard generation == self.generation else { return }
        let previous = selectedRow?.item.id
        let sameQuery: Bool
        switch update {
        case .replace(let fresh):
            groups = fresh
            sameQuery = false
            trace("first frame", rows: fresh.reduce(0) { $0 + $1.rows.count })
        case .append(let late):
            groups = PaletteRanking.appending(late, to: groups) { $0.item.id }
            sameQuery = true
        }
        lines = []
        for group in groups where !group.rows.isEmpty || group.detail != nil {
            if !group.section.title.isEmpty { lines.append(.header(group.section, group.detail)) }
            lines += group.rows.map { .row($0) }
        }
        if let ask { lines.append(.row(PaletteRow(item: ask))) }
        selected = PaletteNavigation.reselect(previous: previous, sameQuery: sameQuery, userMoved: userMoved, ids: lines.map(selectableID))
        table.reloadData()
        resizeToFit()
        if !sameQuery { scrollToTop() }
        if let selected, !sameQuery { table.scrollRowToVisible(selected) }
        if revealing { reveal() }
    }

    /// The very top, including the list's inset above the first row.
    private func scrollToTop() {
        scroll.contentView.scroll(to: NSPoint(x: 0, y: -scroll.contentInsets.top))
        scroll.reflectScrolledClipView(scroll.contentView)
    }

    private func finished(_ generation: Int) {
        guard generation == self.generation else { return }
        settled = true
        trace("finished", rows: lines.count)
        // One at a time: an action that starts a new search leaves the rest waiting for that one.
        while settled, !afterSettled.isEmpty {
            afterSettled.removeFirst()()
        }
    }

    private var started = Date()

    /// Debug builds log how long each query took and, when it finishes, the list as shown (labels in capitals, the
    /// selected row marked with ›): log show --predicate 'subsystem == "dev.initd.palette"'
    private func trace(_ what: String, rows: Int) {
        #if DEBUG
        let elapsed = Int(Date().timeIntervalSince(started) * 1000)
        Logger(subsystem: "dev.initd.palette", category: "timing").notice("\(what, privacy: .public) “\(self.field.stringValue, privacy: .public)” \(elapsed) ms, \(rows) rows")
        guard what == "finished" else { return }
        let shown = lines.prefix(16).enumerated().map { index, line -> String in
            switch line {
            case .header(let section, let detail): return section.title.uppercased() + (detail.map { " (\($0))" } ?? "")
            case .row(let row):
                let caps = row.item.keys.isEmpty ? "" : " [" + row.item.keys.joined() + "]"
                return (index == selected ? "› " : "  ") + row.item.title + (row.item.subtitle.isEmpty ? "" : " · " + row.item.subtitle) + caps
            }
        }
        Logger(subsystem: "dev.initd.palette", category: "rows").notice("“\(self.field.stringValue, privacy: .public)”: \(shown.joined(separator: " | "), privacy: .public)")
        #endif
    }

    /// Runs `action` once the current search has finished (launch actions use it to act on real results).
    func afterResults(_ action: @escaping () -> Void) {
        if settled { action() } else { afterSettled.append(action) }
    }

    // MARK: Keys

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        let command = NSApp.currentEvent?.modifierFlags.contains(.command) ?? false
        guard let key = PaletteNavigation.key(forSelector: NSStringFromSelector(selector), command: command) else { return false }
        perform(key)
        return true
    }

    /// What every key, click and launch action goes through.
    func perform(_ key: PaletteKey) {
        switch key {
        case .open:
            guard let row = selectedRow, row.item.enabled else { return }
            run(row.item)
        case .ask:
            let text = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else { return }
            close()
            if let host { host.paletteAsk(text) } else { onAsk?(text) }
        case .close:
            close()
        default:
            userMoved = true
            let page = max(1, Int(scroll.contentView.bounds.height / Metric.paletteRow) - 1)
            select(PaletteNavigation.move(from: selected, key, selectable: lines.map { selectableID($0) != nil }, page: page))
        }
    }

    private func run(_ item: PaletteItem) {
        if item.remember { recent = PaletteRanking.recording(item.id, in: recent) }
        close()
        item.run()
    }

    @objc private func clicked() {
        let row = table.clickedRow
        guard lines.indices.contains(row), selectableID(lines[row]) != nil else { return }
        select(row)
        perform(.open)
    }

    private func select(_ row: Int?) {
        let old = selected
        selected = row
        for index in [old, row].compactMap({ $0 }) where lines.indices.contains(index) {
            (table.rowView(atRow: index, makeIfNecessary: false) as? PaletteRowView)?.picked = index == selected
            (table.view(atColumn: 0, row: index, makeIfNecessary: false) as? PaletteCellView)?.picked = index == selected
        }
        if let row { table.scrollRowToVisible(row) }
    }

    private var selectedRow: PaletteRow? {
        guard let selected, lines.indices.contains(selected), case .row(let row) = lines[selected] else { return nil }
        return row
    }

    private var firstSelectable: Int? { lines.firstIndex { selectableID($0) != nil } }

    private func selectableID(_ line: Line) -> String? {
        guard case .row(let row) = line, row.item.enabled else { return nil }
        return row.item.id
    }

    // MARK: Table

    func numberOfRows(in tableView: NSTableView) -> Int { lines.count }

    private func rowHeight(_ line: Line) -> CGFloat {
        if case .header = line { return Metric.rowDense }
        return Metric.paletteRow
    }

    func tableView(_ tableView: NSTableView, heightOfRow row: Int) -> CGFloat { rowHeight(lines[row]) }

    func tableView(_ tableView: NSTableView, shouldSelectRow row: Int) -> Bool { false }

    func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
        let view = tableView.makeView(withIdentifier: .init("paletteRowView"), owner: nil) as? PaletteRowView ?? PaletteRowView()
        view.identifier = .init("paletteRowView")
        view.picked = row == selected
        return view
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        switch lines[row] {
        case .header(let section, let detail):
            let view = tableView.makeView(withIdentifier: .init("paletteHeader"), owner: nil) as? PaletteHeaderView ?? PaletteHeaderView()
            view.identifier = .init("paletteHeader")
            view.title = section.title
            view.detail = detail
            return view
        case .row(let item):
            let view = tableView.makeView(withIdentifier: .init("paletteCell"), owner: nil) as? PaletteCellView ?? PaletteCellView()
            view.identifier = .init("paletteCell")
            view.row = item
            view.picked = row == selected
            view.onPress = { [weak self] in
                guard let self, let index = self.lines.firstIndex(where: { self.selectableID($0) == item.item.id }) else { return }
                self.select(index)
                self.perform(.open)
            }
            return view
        }
    }
}
