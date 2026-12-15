import AppKit

extension Notification.Name {
    /// Posted with a repo-relative path as the object: the file's conflicts were resolved by hand, stage it.
    static let markConflictResolved = Notification.Name("initd.markConflictResolved")
}

/// A file git could not merge, open in the editor: the bar above it says so and offers the merge view, as VS Code's
/// "Resolve in Merge Editor" does. Once the file has no conflict markers left (resolved by hand and saved), the bar
/// offers Mark resolved instead.
extension ReaderViewController {
    func updateConflictBar() {
        guard let tab = state.active, tab.kind == .file, let root = gitRootPath,
              let relative = ReaderPaths.relative(tab.path, to: root), gitLetter?(tab.path) == "!" else {
            conflictBar.isHidden = true
            conflictBarHeight?.constant = 0
            return
        }
        let buffer = buffers[tab.path]
        let text = buffer?.storage.string ?? (try? String(contentsOfFile: tab.path, encoding: .utf8)) ?? ""
        conflictBar.show(path: relative, markers: ConflictMarkers.count(in: text), unsaved: buffer?.isDirty == true)
        conflictBar.isHidden = false
        conflictBarHeight?.constant = Metric.viewerBar + Space.xs
    }
}

/// Above a conflicted file: how many conflicts its markers hold, Resolve conflicts (the merge view) and, once none
/// are left and the file is saved, Mark resolved (`git add`).
final class ConflictBar: NSView {
    private var path = ""
    private let icon = NSImageView()
    private let title = NSTextField(labelWithString: "Merge conflicts")
    private let detail = NSTextField(labelWithString: "")
    private lazy var resolve = FlatButton(title: "Resolve conflicts", kind: .secondary, size: .compact, target: self, action: #selector(resolvePressed))
    private lazy var mark = FlatButton(title: "Mark resolved", kind: .ghost, size: .compact, target: self, action: #selector(markPressed))

    override func draw(_ dirtyRect: NSRect) {
        Theme.accentWash.setFill()
        bounds.fill()
        Theme.border.setFill()
        NSRect(x: 0, y: isFlipped ? bounds.maxY - Stroke.hairline : 0, width: bounds.width, height: Stroke.hairline).fill()
    }

    init() {
        super.init(frame: .zero)
        icon.image = NSImage(systemSymbolName: "arrow.triangle.merge", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: IconSize.glyph, weight: .regular))
        icon.contentTintColor = Theme.accent // it needs the user
        title.font = Theme.font(TextStyle.callout)
        title.textColor = Theme.strong
        detail.font = Theme.font(TextStyle.callout)
        detail.textColor = Theme.muted
        detail.lineBreakMode = .byTruncatingTail
        detail.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        resolve.addTip("Opens the merge view: yours, the result and theirs, side by side")
        mark.addTip("Stages the file with git add. Nothing is committed.")
        let stack = NSStackView(views: [icon, title, detail, NSView(), mark, resolve])
        stack.orientation = .horizontal
        stack.spacing = Space.s
        stack.setCustomSpacing(Metric.iconGap, after: icon)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Metric.sidebarInset),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Metric.sidebarInset),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        clipsToBounds = true
        isHidden = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    /// `markers`: conflicts still marked in the text; `unsaved`: the text has edits not on disk yet.
    func show(path: String, markers: Int, unsaved: Bool) {
        self.path = path
        if markers > 0 {
            detail.stringValue = markers == 1 ? "1 conflict in this file" : "\(markers) conflicts in this file"
        } else {
            detail.stringValue = unsaved ? "No conflict markers left. Save, then mark it resolved." : "No conflict markers left."
        }
        mark.isHidden = markers > 0
        mark.isEnabled = !unsaved
        setAccessibilityLabel("Merge conflicts: " + detail.stringValue)
    }

    @objc private func resolvePressed() { NotificationCenter.default.post(name: .resolveConflicts, object: path) }
    @objc private func markPressed() { NotificationCenter.default.post(name: .markConflictResolved, object: path) }
}
