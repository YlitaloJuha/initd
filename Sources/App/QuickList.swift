import AppKit

/// A small floating list with a filter field, drawn with the palette's own rows, labels and card: Recent Files (⌘E),
/// Recent Locations (⇧⌘E), the choice among several definitions, and Show Usages (⌥⌘F7). Typing narrows it (the same
/// fuzzy match as ⌘K, keeping the list's own order), ↑↓ move, Return opens, Escape or a click elsewhere closes. One is
/// open at a time.
final class QuickList: NSObject, NSTextFieldDelegate, NSTableViewDataSource, NSTableViewDelegate, NSWindowDelegate {
    static let shared = QuickList()

    struct Group {
        var title: String
        var detail: String?
        /// Rows as first shown, with their own marks (the name in a line of code); typing marks what it matched.
        var rows: [PaletteRow]
    }

    enum Placement {
        /// Near the top of the window, as ⌘K opens.
        case centred(NSWindow?)
        /// Under a rectangle in screen coordinates (a word in the editor), above it when there is no room below.
        case below(NSRect, NSWindow?)
    }

    private let panel = PalettePanel(contentRect: NSRect(x: 0, y: 0, width: Metric.paletteWidth, height: Metric.paletteField),
                                     styleMask: [.borderless], backing: .buffered, defer: true)
    private let card = PaletteCard()
    private let field = PaletteField()
    private let icon = NSImageView()
    private let table = NSTableView()
    private let scroll = NSScrollView()
    private let footer = QuickListFooter()

    private enum Line {
        case header(String, String?)
        case row(PaletteRow)
    }
    private var groups: [Group] = []
    private var lines: [Line] = []
    private var selected: Int?
    private var placement: Placement = .centred(nil)
    /// What is showing ("recent", "usages", …), for launch actions and reports.
    private(set) var name = ""
    private(set) var title = ""

    private var background: Bool { UserDefaults.standard.bool(forKey: "background") }

    var isVisible: Bool { panel.isVisible }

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

        field.font = Theme.font(TextStyle.body)
        field.textColor = Theme.text
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.cell?.isScrollable = true
        field.cell?.wraps = false
        field.delegate = self

        icon.contentTintColor = Theme.muted
        icon.symbolConfiguration = .init(pointSize: IconSize.glyph, weight: .regular)
        icon.setAccessibilityElement(false)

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

        let rule = RuleView()
        let lowerRule = RuleView()
        for view in [icon, field, rule, scroll, lowerRule, footer] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            card.addSubview(view)
        }
        NSLayoutConstraint.activate([
            icon.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: Space.xl),
            icon.widthAnchor.constraint(equalToConstant: IconSize.box),
            icon.centerYAnchor.constraint(equalTo: card.topAnchor, constant: Metric.row / 2 + Space.xs),
            field.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: Metric.iconGap),
            field.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -Space.xl),
            field.centerYAnchor.constraint(equalTo: icon.centerYAnchor),
            rule.topAnchor.constraint(equalTo: card.topAnchor, constant: Metric.row + Space.s),
            rule.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            rule.trailingAnchor.constraint(equalTo: card.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: rule.bottomAnchor),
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
    }

    // MARK: Showing

    /// Shows a list. `select`: the row (counting rows only) selected at first; nil for the first. `note`: a hint at
    /// the foot's left ("⇧⌘E again: changed only").
    func show(_ name: String, title: String, symbol: String, groups: [Group], placement: Placement, select: Int? = nil, note: String? = nil) {
        self.name = name
        self.title = title
        self.groups = groups
        self.placement = placement
        footer.note = note
        panel.appearance = Theme.appearance
        panel.setAccessibilityLabel(title)
        field.stringValue = ""
        field.placeholderAttributedString = NSAttributedString(string: title, attributes: [.font: Theme.font(TextStyle.body), .foregroundColor: Theme.faint])
        field.setAccessibilityLabel("Filter " + title.lowercased())
        icon.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
        filter()
        if let select {
            let rows = lines.indices.filter { selectable($0) }
            if rows.indices.contains(select) { self.selected = rows[select] }
        }
        reload()
        let opening = !panel.isVisible
        place()
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(field)
        if opening { fadeIn() }
    }

    func close() {
        guard panel.isVisible else { return }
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

    private func fadeIn() {
        panel.alphaValue = 0
        NSAnimationContext.runAnimationGroup { context in
            context.duration = Motion.overlayIn
            context.timingFunction = Theme.timing(Motion.enter)
            panel.animator().alphaValue = 1
        }
    }

    func windowDidResignKey(_ notification: Notification) {
        if !background { close() }
    }

    /// Rows up to `paletteMaxRows` high; placed as asked and kept on the screen.
    private func place() {
        var list: CGFloat = 0
        var rows = 0
        for line in lines {
            if case .row = line {
                guard rows < Metric.paletteMaxRows else { break }
                rows += 1
            }
            list += height(line)
        }
        let height = Metric.row + Space.s + Stroke.hairline + list + (list > 0 ? Space.s * 2 : 0) + Stroke.hairline + Metric.row
        let width = Metric.paletteWidth
        var frame: NSRect
        switch placement {
        case .centred(let window):
            let area = window?.frame ?? NSScreen.main?.visibleFrame ?? .zero
            frame = NSRect(x: area.midX - width / 2, y: area.maxY - area.height / 6 - height, width: width, height: height)
        case .below(let rect, let window):
            let screen = (window?.screen ?? NSScreen.main)?.visibleFrame ?? .zero
            frame = NSRect(x: rect.minX - Space.xl, y: rect.minY - Space.xs - height, width: width, height: height)
            if frame.minY < screen.minY { frame.origin.y = rect.maxY + Space.xs }
            frame.origin.x = min(max(frame.minX, screen.minX), screen.maxX - width)
        }
        panel.setFrame(frame, display: true)
        panel.invalidateShadow()
    }

    // MARK: Filtering

    func controlTextDidChange(_ obj: Notification) {
        filter()
        reload()
        place()
    }

    /// Keeps the rows that match the typed text, in their own order, with the matched letters marked.
    private func filter() {
        let text = field.stringValue.trimmingCharacters(in: .whitespaces)
        let pattern = FuzzyMatch.Pattern(text)
        lines = []
        for group in groups {
            var rows: [PaletteRow] = []
            for row in group.rows {
                let item = row.item
                guard !pattern.isEmpty, item.enabled else {
                    rows.append(row)
                    continue
                }
                if let path = item.path, let match = FuzzyMatch.matchFile(pattern, path: path) {
                    rows.append(PaletteSearch.row(item, match.positions))
                } else if item.path == nil, let match = FuzzyMatch.match(pattern, item.title) {
                    rows.append(PaletteRow(item: item, titleMarks: match.positions))
                } else if item.path == nil, let match = FuzzyMatch.match(pattern, item.subtitle) {
                    rows.append(PaletteRow(item: item, subtitleMarks: match.positions))
                }
            }
            guard !rows.isEmpty else { continue }
            if !group.title.isEmpty { lines.append(.header(group.title, group.detail)) }
            lines += rows.map { .row($0) }
        }
        if lines.isEmpty {
            lines = [.row(PaletteRow(item: .note(text.isEmpty ? "Nothing here yet" : "Nothing matches “\(text)”", section: .recent)))]
        }
        selected = lines.indices.first { selectable($0) }
    }

    private func reload() {
        table.reloadData()
        scroll.contentView.scroll(to: NSPoint(x: 0, y: -scroll.contentInsets.top))
        if let selected { table.scrollRowToVisible(selected) }
    }

    private func selectable(_ index: Int) -> Bool {
        guard lines.indices.contains(index), case .row(let row) = lines[index] else { return false }
        return row.item.enabled
    }

    // MARK: Keys

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard let key = PaletteNavigation.key(forSelector: NSStringFromSelector(selector), command: false) else { return false }
        perform(key)
        return true
    }

    func perform(_ key: PaletteKey) {
        switch key {
        case .open:
            guard let index = selected, case .row(let row) = lines[index], row.item.enabled else { return }
            close()
            row.item.run()
        case .close, .ask:
            close()
        default:
            let page = max(1, Int(scroll.contentView.bounds.height / Metric.paletteRow) - 1)
            select(PaletteNavigation.move(from: selected, key, selectable: lines.indices.map(selectable), page: page))
        }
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

    @objc private func clicked() {
        let row = table.clickedRow
        guard selectable(row) else { return }
        select(row)
        perform(.open)
    }

    /// The list as shown, one line a row (labels in capitals, the selected row marked ›): for launch actions.
    func report() -> String {
        var out = ["\(name): \(title)" + (field.stringValue.isEmpty ? "" : " filtered by “\(field.stringValue)”")]
        for (index, line) in lines.enumerated() {
            switch line {
            case .header(let title, let detail): out.append(title.uppercased() + (detail.map { " (\($0))" } ?? ""))
            case .row(let row):
                out.append((index == selected ? "› " : "  ") + row.item.title + (row.item.subtitle.isEmpty ? "" : " · " + row.item.subtitle))
            }
        }
        return out.joined(separator: "\n") + "\n"
    }

    /// Draws the list into a PNG, for pictures while the display sleeps (when the screen cannot be captured).
    func snapshot(to path: String) {
        guard panel.isVisible, let view = panel.contentView, let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }

    /// Types into the filter, as the keyboard would (for launch actions).
    func type(_ text: String) {
        field.stringValue = text
        controlTextDidChange(Notification(name: NSControl.textDidChangeNotification))
    }

    // MARK: Table

    func numberOfRows(in tableView: NSTableView) -> Int { lines.count }

    private func height(_ line: Line) -> CGFloat {
        if case .header = line { return Metric.rowDense }
        return Metric.paletteRow
    }

    func tableView(_ tableView: NSTableView, heightOfRow row: Int) -> CGFloat { height(lines[row]) }

    func tableView(_ tableView: NSTableView, shouldSelectRow row: Int) -> Bool { false }

    func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
        let view = tableView.makeView(withIdentifier: .init("quickRowView"), owner: nil) as? PaletteRowView ?? PaletteRowView()
        view.identifier = .init("quickRowView")
        view.picked = row == selected
        return view
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        switch lines[row] {
        case .header(let title, let detail):
            let view = tableView.makeView(withIdentifier: .init("quickHeader"), owner: nil) as? PaletteHeaderView ?? PaletteHeaderView()
            view.identifier = .init("quickHeader")
            view.title = title
            view.detail = detail
            return view
        case .row(let item):
            let view = tableView.makeView(withIdentifier: .init("quickCell"), owner: nil) as? PaletteCellView ?? PaletteCellView()
            view.identifier = .init("quickCell")
            view.row = item
            view.picked = row == selected
            view.onPress = { [weak self] in
                guard let self else { return }
                self.select(row)
                self.perform(.open)
            }
            return view
        }
    }
}

/// The list's foot: a hint of its own at the left, the keys that matter at the right, as the palette's foot.
private final class QuickListFooter: NSView {
    private let label = NSTextField(labelWithString: "")

    var note: String? {
        didSet { label.stringValue = note ?? "" }
    }

    override init(frame: NSRect) {
        super.init(frame: frame)
        label.font = Theme.font(TextStyle.caption)
        label.textColor = Theme.muted
        label.lineBreakMode = .byTruncatingTail
        let keys = NSStackView(views: [hint(["↑", "↓"], "move"), hint(["↩"], "open"), hint(["esc"], "close")])
        keys.orientation = .horizontal
        keys.spacing = Space.l
        for view in [label, keys] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Space.xl),
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
            label.trailingAnchor.constraint(lessThanOrEqualTo: keys.leadingAnchor, constant: -Space.l),
            keys.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Space.xl),
            keys.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private func hint(_ caps: [String], _ text: String) -> NSView {
        let words = NSTextField(labelWithString: text)
        words.font = Theme.font(TextStyle.caption)
        words.textColor = Theme.muted
        let views: [NSView] = caps.map { KbdView($0) } + [words]
        let stack = NSStackView(views: views)
        stack.orientation = .horizontal
        stack.spacing = Space.xxs
        stack.setCustomSpacing(Space.xs, after: views[views.count - 2])
        return stack
    }
}
