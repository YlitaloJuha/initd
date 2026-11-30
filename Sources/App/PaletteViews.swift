import AppKit

// The palette's views, drawn from tokens only: rows, section labels, the footer and the panel's card.

enum PaletteIcons {
    /// The icon of a file row: the same one the file tree shows.
    static func file(_ path: String) -> NSImage? {
        FileIcon.image(for: URL(fileURLWithPath: path), isDirectory: false)
    }

    static func image(_ icon: PaletteIcon) -> NSImage? {
        switch icon {
        case .none: return nil
        case .symbol(let name): return NSImage(systemSymbolName: name, accessibilityDescription: nil)
        case .file(let path): return file(path)
        case .claude: return NSImage(systemSymbolName: "sparkle", accessibilityDescription: nil)
        }
    }

    /// The glyph at the start of the field: what kind of search the text is.
    static func mode(_ query: PaletteQuery) -> String {
        switch query {
        case .search: return "magnifyingglass"
        case .commands: return "command"
        case .line: return "arrow.right.to.line"
        case .symbols: return "list.bullet.indent"
        case .text: return "text.magnifyingglass"
        }
    }

    /// Draws a symbol in a 16 pt box, tinted when it is a template image (SF Symbols); coloured images as they are.
    static func draw(_ image: NSImage, in box: NSRect, tint: NSColor) {
        let configured = image.isTemplate ? image.withSymbolConfiguration(.init(pointSize: IconSize.glyph, weight: .regular)) ?? image : image
        let size = configured.size
        let scale = min(1, box.width / max(size.width, 1), box.height / max(size.height, 1))
        let rect = NSRect(x: box.midX - size.width * scale / 2, y: box.midY - size.height * scale / 2, width: size.width * scale, height: size.height * scale)
        guard configured.isTemplate else {
            configured.draw(in: rect)
            return
        }
        NSImage(size: rect.size, flipped: false) { frame in
            configured.draw(in: frame)
            tint.set()
            frame.fill(using: .sourceAtop)
            return true
        }.draw(in: rect)
    }
}

// MARK: - Text

enum PaletteText {
    /// `text` with the characters at `marks` (UTF-8 offsets) in semibold `strong`.
    static func marked(_ text: String, marks: [Int], font: NSFont, color: NSColor, markFont: NSFont, markColor: NSColor, truncateHead: Bool = false) -> NSAttributedString {
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = truncateHead ? .byTruncatingHead : .byTruncatingTail
        let string = NSMutableAttributedString(string: text, attributes: [.font: font, .foregroundColor: color, .paragraphStyle: paragraph])
        for range in ranges(of: marks, in: text) {
            string.addAttributes([.font: markFont, .foregroundColor: markColor], range: range)
        }
        return string
    }

    /// UTF-8 offsets to UTF-16 ranges, merged where they touch.
    static func ranges(of marks: [Int], in text: String) -> [NSRange] {
        guard !marks.isEmpty else { return [] }
        let wanted = Set(marks)
        var ranges: [NSRange] = []
        var utf8 = 0, utf16 = 0
        for scalar in text.unicodeScalars {
            let length8 = scalar.utf8.count, length16 = scalar.utf16.count
            if (utf8..<utf8 + length8).contains(where: wanted.contains) {
                if let last = ranges.last, last.location + last.length == utf16 {
                    ranges[ranges.count - 1].length += length16
                } else {
                    ranges.append(NSRange(location: utf16, length: length16))
                }
            }
            utf8 += length8
            utf16 += length16
        }
        return ranges
    }

    static func font(_ style: PaletteItem.Style, weight: TextSpec.Weight = .regular) -> NSFont {
        switch style {
        case .plain: return Theme.font(TextStyle.body.weight(weight))
        case .mono: return Theme.font(TextStyle.body.monospaced.weight(weight))
        case .code: return Theme.codeFont(TextStyle.code.weight(weight))
        }
    }
}

// MARK: - Rows

/// Draws the selection pill and the hover fill. Never the system's selection colour.
final class PaletteRowView: NSTableRowView {
    var picked = false { didSet { if picked != oldValue { needsDisplay = true } } }
    private var hovering = false { didSet { if hovering != oldValue { needsDisplay = true } } }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { hovering = true }
    override func mouseExited(with event: NSEvent) { hovering = false }

    override func drawBackground(in dirtyRect: NSRect) {
        guard picked || hovering else { return }
        let pill = NSBezierPath(roundedRect: bounds.insetBy(dx: Space.m, dy: 0), xRadius: Radius.m, yRadius: Radius.m)
        (picked ? Theme.selection : Theme.hover).setFill()
        pill.fill()
    }

    override func drawSelection(in dirtyRect: NSRect) {}
}

/// One result: icon, title with the matched characters marked, a quieter subtitle, and keycaps at the right.
final class PaletteCellView: NSView {
    var row: PaletteRow? { didSet { configure() } }
    var picked = false { didSet { if picked != oldValue { needsDisplay = true } } }
    var onPress: (() -> Void)?
    private let caps = NSStackView()

    override init(frame: NSRect) {
        super.init(frame: frame)
        caps.orientation = .horizontal
        caps.spacing = Space.xxs
        caps.translatesAutoresizingMaskIntoConstraints = false
        addSubview(caps)
        NSLayoutConstraint.activate([
            caps.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Space.xl),
            caps.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private func configure() {
        caps.arrangedSubviews.forEach { $0.removeFromSuperview() }
        for key in row?.item.keys ?? [] { caps.addArrangedSubview(KbdView(key)) }
        let item = row?.item
        setAccessibilityLabel(item?.title)
        setAccessibilityHelp([item?.subtitle, item?.keys.isEmpty == false ? item?.keys.joined() : nil].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: ", "))
        setAccessibilityEnabled(item?.enabled ?? false)
        needsDisplay = true
    }

    override func accessibilityPerformPress() -> Bool {
        guard row?.item.enabled == true else { return false }
        onPress?()
        return true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let row else { return }
        let item = row.item
        var x = Space.xl + CGFloat(item.indent) * Metric.indent
        if let image = PaletteIcons.image(item.icon) {
            let box = NSRect(x: x, y: (bounds.height - IconSize.box) / 2, width: IconSize.box, height: IconSize.box)
            if case .claude = item.icon {
                PaletteIcons.draw(image.withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .semibold)) ?? image, in: box, tint: Theme.accent)
            } else {
                PaletteIcons.draw(image, in: box, tint: picked ? Theme.text : Theme.muted)
            }
            x += IconSize.box + Metric.iconGap
        }
        let right = bounds.width - Space.xl - (caps.arrangedSubviews.isEmpty ? 0 : caps.fittingSize.width + Space.m)
        let available = max(0, right - x)

        let titleColor = item.enabled ? Theme.text : Theme.muted
        let title = PaletteText.marked(item.title, marks: row.titleMarks, font: PaletteText.font(item.style), color: titleColor,
                                       markFont: PaletteText.font(item.style, weight: .semibold), markColor: Theme.strong)
        let subtitleStyle = item.monoSubtitle ? TextStyle.mono : TextStyle.callout
        // On the selected row, secondary text steps up a tier.
        let subtitleColor = picked ? Theme.text : Theme.muted
        let subtitle = PaletteText.marked(item.subtitle, marks: row.subtitleMarks, font: Theme.font(subtitleStyle), color: subtitleColor,
                                          markFont: Theme.font(subtitleStyle.weight(.semibold)), markColor: Theme.strong,
                                          truncateHead: item.path != nil || item.style == .code)
        let titleSize = title.size(), subtitleSize = subtitle.size()
        // A line of code gives up room so its file and line stay readable.
        let kept = item.style == .code && !item.subtitle.isEmpty ? min(ceil(subtitleSize.width), available * Self.locationShare) + Space.m : 0
        let titleWidth = min(ceil(titleSize.width), available - kept)
        title.draw(with: NSRect(x: x, y: (bounds.height - titleSize.height) / 2, width: titleWidth, height: titleSize.height),
                   options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])

        let left = available - titleWidth - Space.m
        guard !item.subtitle.isEmpty, left > Space.x5 else { return }
        subtitle.draw(with: NSRect(x: x + titleWidth + Space.m, y: (bounds.height - subtitleSize.height) / 2, width: min(ceil(subtitleSize.width), left), height: subtitleSize.height),
                      options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
    }

    /// The most of a row a code line's location may take.
    private static let locationShare: CGFloat = 0.4
}

/// A section label: small caps in `muted`, with an optional note at the right ("12 matches").
final class PaletteHeaderView: NSView {
    var title = "" { didSet { setAccessibilityLabel(title); needsDisplay = true } }
    var detail: String? { didSet { needsDisplay = true } }

    override init(frame: NSRect) {
        super.init(frame: frame)
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func draw(_ dirtyRect: NSRect) {
        var attributes: [NSAttributedString.Key: Any] = [.font: Theme.font(TextStyle.label), .foregroundColor: Theme.muted]
        attributes[.kern] = TextStyle.label.tracking
        let label = NSAttributedString(string: title.uppercased(), attributes: attributes)
        let size = label.size()
        label.draw(at: NSPoint(x: Space.xl, y: (bounds.height - size.height) / 2))
        guard let detail else { return }
        let note = NSAttributedString(string: detail, attributes: [.font: Theme.font(TextStyle.caption, tabular: true), .foregroundColor: Theme.faint])
        let noteSize = note.size()
        note.draw(at: NSPoint(x: bounds.width - Space.xl - noteSize.width, y: (bounds.height - noteSize.height) / 2))
    }
}

// MARK: - Footer

/// The bottom line: what the prefixes do and the keys that matter, as keycaps.
final class PaletteFooter: NSView {
    override init(frame: NSRect) {
        super.init(frame: frame)
        let modes = NSStackView(views: [hint([":"], "line"), hint(["@"], "symbol"), hint(["#"], "text"), hint([">"], "command")])
        let keys = NSStackView(views: [hint(["↩"], "open"), hint(["⌘", "↩"], "ask Claude")])
        for stack in [modes, keys] {
            stack.orientation = .horizontal
            stack.spacing = Space.l
            stack.translatesAutoresizingMaskIntoConstraints = false
            addSubview(stack)
        }
        NSLayoutConstraint.activate([
            modes.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Space.xl),
            modes.centerYAnchor.constraint(equalTo: centerYAnchor),
            keys.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Space.xl),
            keys.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var intrinsicContentSize: NSSize { NSSize(width: NSView.noIntrinsicMetric, height: Metric.row) }

    private func hint(_ caps: [String], _ text: String) -> NSView {
        let label = NSTextField(labelWithString: text)
        label.font = Theme.font(TextStyle.caption)
        label.textColor = Theme.muted
        let views: [NSView] = caps.map { KbdView($0) } + [label]
        let stack = NSStackView(views: views)
        stack.orientation = .horizontal
        stack.spacing = Space.xxs
        stack.setCustomSpacing(Space.xs, after: views[views.count - 2])
        return stack
    }
}

// MARK: - Card and field

/// The palette's card: `raised` fill, the floating panels' glass edge and `Radius.xl` corners, following the appearance.
final class PaletteCard: NSView {
    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.cornerRadius = Radius.xl
        // Circular, as the glass edge's path is, so the mask never shaves the edge at the corners.
        layer?.cornerCurve = .circular
        layer?.masksToBounds = true
        addGlassEdge(radius: Radius.xl, top: Theme.raisedEdgeTop, bottom: Theme.raisedEdgeBottom)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var wantsUpdateLayer: Bool { true }

    override func updateLayer() {
        effectiveAppearance.performAsCurrentDrawingAppearance {
            layer?.backgroundColor = Theme.raised.cgColor
        }
    }
}

/// The search field: theme-coloured caret and selection, no focus ring, no bezel.
final class PaletteField: NSTextField {
    override func becomeFirstResponder() -> Bool {
        let became = super.becomeFirstResponder()
        if became, let editor = currentEditor() as? NSTextView { Theme.style(editor) }
        return became
    }
}

/// A borderless panel that can still take the keyboard, and catches ⌘Return before the field editor sees it.
final class PalettePanel: NSPanel {
    var onCommandReturn: (() -> Void)?

    override var canBecomeKey: Bool { true }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let returnKeys: Set<UInt16> = [36, 76] // Return, keypad Enter
        if returnKeys.contains(event.keyCode), event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command {
            onCommandReturn?()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}
