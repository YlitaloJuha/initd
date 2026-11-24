import AppKit

struct PaletteItem {
    let kind: String // "repo", "branch", "action" … shown dimmed on the left
    let title: String
    let subtitle: String
    let run: () -> Void
}

/// ⌘K. The only search in the app: repos, branches, actions, or send the text to Claude.
final class PaletteController: NSObject, NSTextFieldDelegate, NSTableViewDataSource, NSTableViewDelegate {
    var provider: (() -> [PaletteItem])?
    var onAsk: ((String) -> Void)?

    private let panel = KeyPanel(contentRect: NSRect(x: 0, y: 0, width: 560, height: 360), styleMask: [.titled, .fullSizeContentView], backing: .buffered, defer: true)
    private let field = NSTextField()
    private let table = NSTableView()
    private var all: [PaletteItem] = []
    private var shown: [PaletteItem] = []

    override init() {
        super.init()
        panel.titleVisibility = .hidden
        panel.titlebarAppearsTransparent = true
        panel.isMovableByWindowBackground = true
        panel.hidesOnDeactivate = !UserDefaults.standard.bool(forKey: "background") // stay up in background test runs
        panel.isReleasedWhenClosed = false
        panel.level = .floating
        for button in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] { panel.standardWindowButton(button)?.isHidden = true }

        let background = FlatView(Theme.raised)
        panel.appearance = Theme.appearance
        panel.backgroundColor = Theme.raised
        panel.contentView = background

        field.placeholderString = "Search repos, branches and actions, or ask Claude"
        field.font = .systemFont(ofSize: 17)
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.delegate = self

        let column = NSTableColumn(identifier: .init("item"))
        table.addTableColumn(column)
        table.headerView = nil
        table.rowHeight = 34
        table.style = .inset
        table.backgroundColor = .clear
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.doubleAction = #selector(runSelected)
        table.action = #selector(runSelected)

        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true

        let rule = RuleView()
        for v in [field, rule, scroll] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            background.addSubview(v)
        }
        NSLayoutConstraint.activate([
            field.topAnchor.constraint(equalTo: background.topAnchor, constant: 16),
            field.leadingAnchor.constraint(equalTo: background.leadingAnchor, constant: 18),
            field.trailingAnchor.constraint(equalTo: background.trailingAnchor, constant: -18),
            rule.topAnchor.constraint(equalTo: field.bottomAnchor, constant: 12),
            rule.leadingAnchor.constraint(equalTo: background.leadingAnchor),
            rule.trailingAnchor.constraint(equalTo: background.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: rule.bottomAnchor, constant: 4),
            scroll.leadingAnchor.constraint(equalTo: background.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: background.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: background.bottomAnchor, constant: -6),
        ])
    }

    func toggle(over window: NSWindow?, query: String = "") {
        if panel.isVisible {
            panel.orderOut(nil)
            return
        }
        all = provider?() ?? []
        field.stringValue = query
        filter()
        if let frame = window?.frame {
            panel.setFrameOrigin(NSPoint(x: frame.midX - panel.frame.width / 2, y: frame.maxY - panel.frame.height - 110))
        } else {
            panel.center()
        }
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(field)
    }

    // MARK: Filtering

    func controlTextDidChange(_ notification: Notification) {
        filter()
    }

    private func filter() {
        let query = field.stringValue.trimmingCharacters(in: .whitespaces)
        let words = query.lowercased().split(separator: " ")
        shown = words.isEmpty ? all : all.filter { item in
            let haystack = (item.title + " " + item.subtitle + " " + item.kind).lowercased()
            return words.allSatisfy { haystack.contains($0) }
        }
        if !query.isEmpty {
            shown.append(PaletteItem(kind: "ask", title: "Ask Claude: “\(query)”", subtitle: "in the current repo") { [weak self] in self?.onAsk?(query) })
        }
        table.reloadData()
        if !shown.isEmpty { table.selectRowIndexes([0], byExtendingSelection: false) }
    }

    // MARK: Keys

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.moveDown(_:)): move(1)
        case #selector(NSResponder.moveUp(_:)): move(-1)
        case #selector(NSResponder.insertNewline(_:)): runSelected()
        case #selector(NSResponder.cancelOperation(_:)): panel.orderOut(nil)
        default: return false
        }
        return true
    }

    private func move(_ delta: Int) {
        guard !shown.isEmpty else { return }
        let row = min(max(table.selectedRow + delta, 0), shown.count - 1)
        table.selectRowIndexes([row], byExtendingSelection: false)
        table.scrollRowToVisible(row)
    }

    @objc private func runSelected() {
        let row = table.selectedRow
        guard shown.indices.contains(row) else { return }
        let item = shown[row]
        panel.orderOut(nil)
        item.run()
    }

    // MARK: Table

    func numberOfRows(in tableView: NSTableView) -> Int { shown.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let item = shown[row]
        let kind = NSTextField(labelWithString: item.kind)
        kind.font = .monospacedSystemFont(ofSize: 10.5, weight: .regular)
        kind.textColor = .tertiaryLabelColor
        kind.widthAnchor.constraint(equalToConstant: 52).isActive = true
        let title = NSTextField(labelWithString: item.title)
        title.font = item.kind == "branch" ? .monospacedSystemFont(ofSize: 12.5, weight: .regular) : .systemFont(ofSize: 13.5)
        title.lineBreakMode = .byTruncatingTail
        let subtitle = NSTextField(labelWithString: item.subtitle)
        subtitle.font = .systemFont(ofSize: 11.5)
        subtitle.textColor = .secondaryLabelColor
        subtitle.lineBreakMode = .byTruncatingTail
        subtitle.alignment = .right
        subtitle.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        title.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let stack = NSStackView(views: [kind, title, subtitle])
        stack.orientation = .horizontal
        stack.spacing = 10
        stack.edgeInsets = NSEdgeInsets(top: 0, left: 6, bottom: 0, right: 6)
        return stack
    }
}

private final class KeyPanel: NSPanel {
    override var canBecomeKey: Bool { true }
}
