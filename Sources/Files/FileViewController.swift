import AppKit

extension Notification.Name {
    /// Posted by the file list with the file's URL as the object.
    static let openFile = Notification.Name("initd.openFile")
}

/// Read-only view of one file. Markdown is rendered; everything else is shown as monospaced text.
final class FileViewController: NSViewController {
    /// Back to the conversation.
    var onClose: (() -> Void)?
    /// Start a message about this file: receives its path relative to the repo.
    var onAsk: ((String) -> Void)?
    /// Keep this file beside the conversation: receives its full path.
    var onPin: ((URL) -> Void)?
    private var currentFile: URL?

    private let scrollView = NSTextView.scrollableTextView()
    private var textView: NSTextView { scrollView.documentView as! NSTextView }
    private let pathLabel = NSTextField(labelWithString: "")
    private var relativePath = ""
    private var isProse = false

    private static let columnWidth: CGFloat = 760
    private static let maxBytes = 1_500_000

    override func loadView() {
        let root = FlatView(Theme.background)

        pathLabel.font = .systemFont(ofSize: 12)
        pathLabel.textColor = Theme.muted
        pathLabel.lineBreakMode = .byTruncatingMiddle
        pathLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let ask = NSButton(title: "Ask Claude", target: self, action: #selector(askPressed(_:)))
        ask.bezelStyle = .accessoryBarAction
        ask.toolTip = "Start a message about this file"
        let close = NSButton(image: NSImage(systemSymbolName: "xmark", accessibilityDescription: "Close")!, target: self, action: #selector(closePressed(_:)))
        close.isBordered = false
        close.contentTintColor = Theme.muted
        close.keyEquivalent = "\u{1b}"
        close.toolTip = "Back to the conversation (Esc)"

        let bar = NSStackView()
        bar.orientation = .horizontal
        bar.spacing = 10
        bar.edgeInsets = NSEdgeInsets(top: 0, left: 16, bottom: 0, right: 12)
        bar.setViews([pathLabel], in: .leading)
        let pin = NSButton(image: NSImage(systemSymbolName: "pin", accessibilityDescription: "Pin")!, target: self, action: #selector(pinPressed(_:)))
        pin.isBordered = false
        pin.contentTintColor = Theme.muted
        pin.toolTip = "Pin this file beside the conversation"
        bar.setViews([pin, ask, close], in: .trailing)

        let rule = RuleView()

        textView.textContainer?.replaceLayoutManager(LineBackgroundLayoutManager()) // full-width diff colours
        textView.isEditable = false
        textView.isSelectable = true
        textView.usesFindBar = true
        textView.isIncrementalSearchingEnabled = true
        textView.backgroundColor = Theme.background
        textView.textContainerInset = NSSize(width: 24, height: 20)
        textView.linkTextAttributes = [.foregroundColor: NSColor.linkColor, .cursor: NSCursor.pointingHand]
        scrollView.backgroundColor = Theme.background
        scrollView.hasVerticalScroller = true
        scrollView.verticalRulerView = LineNumberRuler(textView: textView, scrollView: scrollView)
        scrollView.hasVerticalRuler = true
        scrollView.rulersVisible = false
        scrollView.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: scrollView.contentView, queue: .main) { [weak self] _ in
            self?.scrollView.verticalRulerView?.needsDisplay = true
        }

        for v in [bar, rule, scrollView] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
        }
        NSLayoutConstraint.activate([
            bar.topAnchor.constraint(equalTo: root.topAnchor),
            bar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            bar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bar.heightAnchor.constraint(equalToConstant: 32),
            rule.topAnchor.constraint(equalTo: bar.bottomAnchor),
            rule.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            rule.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            scrollView.topAnchor.constraint(equalTo: rule.bottomAnchor),
            scrollView.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        view = root
    }

    /// Rendered prose sits in a centred column; code uses the full width.
    override func viewDidLayout() {
        super.viewDidLayout()
        let inset = isProse ? max(24, floor((scrollView.contentSize.width - Self.columnWidth) / 2)) : 24
        if textView.textContainerInset.width != inset {
            textView.textContainerInset = NSSize(width: inset, height: 20)
        }
    }

    func show(_ file: URL, in repo: Repo?) {
        loadViewIfNeeded()
        currentFile = file
        let root = repo?.url.path ?? file.deletingLastPathComponent().path
        relativePath = file.path.hasPrefix(root + "/") ? String(file.path.dropFirst(root.count + 1)) : file.lastPathComponent
        pathLabel.stringValue = ([repo?.name].compactMap { $0 } + relativePath.split(separator: "/").map(String.init)).joined(separator: "  ›  ")

        let content: NSAttributedString
        let size = (try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        if size > Self.maxBytes {
            isProse = true
            content = NSAttributedString(string: "This file is too large to show here (\(size / 1_000_000) MB).", attributes: ChatStyle.note)
        } else if let text = try? String(contentsOf: file, encoding: .utf8) {
            isProse = ["md", "markdown"].contains(file.pathExtension.lowercased())
            if isProse {
                content = ChatStyle.markdown(text)
            } else {
                let code = NSMutableAttributedString(string: text, attributes: Self.code)
                Highlighter.highlight(code, fileName: file.lastPathComponent)
                content = code
            }
        } else {
            isProse = true
            content = NSAttributedString(string: "This file is not text, so there is nothing to show.", attributes: ChatStyle.note)
        }
        textView.textStorage?.setAttributedString(content)
        scrollView.rulersVisible = !isProse
        textView.scroll(.zero)
        view.needsLayout = true
    }

    /// Shows what changed in one file since the last commit, as a coloured unified diff.
    func showDiff(of path: String, in repo: Repo) {
        loadViewIfNeeded()
        relativePath = path
        currentFile = repo.url.appendingPathComponent(path)
        isProse = false
        scrollView.rulersVisible = false
        pathLabel.stringValue = ([repo.name] + path.split(separator: "/").map(String.init)).joined(separator: "  ›  ") + "   ·   changes"
        textView.textStorage?.setAttributedString(NSAttributedString(string: "", attributes: Self.code))
        Task { @MainActor in
            var result = await Shell.run("git", ["diff", "HEAD", "--", path], in: repo.url)
            if result.output.isEmpty { // untracked: show the whole file as added
                result = await Shell.run("git", ["diff", "--no-index", "--", "/dev/null", path], in: repo.url)
            }
            guard self.relativePath == path else { return }
            self.textView.textStorage?.setAttributedString(Self.render(diff: result.output))
            self.textView.scroll(.zero)
            self.view.needsLayout = true
        }
    }

    private static func render(diff: String) -> NSAttributedString {
        let out = NSMutableAttributedString()
        let added = Theme.added, removed = Theme.removed
        var inHunk = false
        for line in diff.components(separatedBy: "\n") {
            var attributes = code
            if line.hasPrefix("@@") {
                inHunk = true
                attributes[.foregroundColor] = Theme.faint
            } else if !inHunk {
                continue // file headers: the path bar already says which file this is
            } else if line.hasPrefix("+") {
                attributes[.foregroundColor] = added
                attributes[.lineBackground] = added.withAlphaComponent(0.13)
            } else if line.hasPrefix("-") {
                attributes[.foregroundColor] = removed
                attributes[.lineBackground] = removed.withAlphaComponent(0.13)
            }
            out.append(NSAttributedString(string: line + "\n", attributes: attributes))
        }
        if out.length == 0 { return NSAttributedString(string: "No changes since the last commit.", attributes: ChatStyle.note) }
        return out
    }

    private static var code: [NSAttributedString.Key: Any] {
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineSpacing = 2
        paragraph.tabStops = (1...40).map { NSTextTab(textAlignment: .left, location: CGFloat($0) * 30) }
        return [.font: ChatStyle.codeFont, .foregroundColor: Theme.text, .paragraphStyle: paragraph]
    }

    @objc private func pinPressed(_ sender: Any?) {
        if let currentFile { onPin?(currentFile) }
    }

    @objc private func askPressed(_ sender: Any?) {
        onAsk?(relativePath)
    }

    @objc private func closePressed(_ sender: Any?) {
        onClose?()
    }
}
