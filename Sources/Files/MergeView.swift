import AppKit
import SwiftUI

/// How strongly the merge view tints a chunk: as the diff views do while it waits, fainter once it is decided; and
/// the edges of the curves that join a chunk across two columns.
private enum MergeBand {
    static let waiting = DiffBand.line
    static let done: CGFloat = 0.05
    static let edge: CGFloat = 0.45
}

/// The merge views open in this window, by the conflicted file's path, so a tab closed and opened again finds the
/// work where it was left. A view that found nothing to merge is made again the next time.
@MainActor
final class MergeCenter {
    private var views: [String: MergeView] = [:]

    func view(at path: String) -> MergeView? { views[path] }

    func view(at path: String, make: () -> MergeView) -> MergeView {
        if let existing = views[path], !existing.failed { return existing }
        let view = make()
        views[path] = view
        return view
    }

    func forget(_ path: String) { views[path] = nil }
}

/// The three-column merge, as JetBrains' Merge dialog lays it out: yours on the left and theirs on the right, read
/// only, and the result in the middle, editable, starting as the base. Each chunk is tinted in all three columns and
/// joined across the gaps between them, where its arrow takes that side into the result (» yours, « theirs; once one
/// side is in, the other's arrow adds it after). The columns scroll together; F7 and ⇧F7 go from conflict to
/// conflict, and the bar's Accept yours, Accept theirs and Accept both act on the one at the caret. At the foot:
/// Apply non-conflicting, Ask Claude (its answers show in the result as Claude's, to accept), and Mark resolved,
/// which writes the file through the save rules and stages it. The logic is `ThreeWayMerge`, `MergeTracking`,
/// `MergeScroll`, `MergeResolve` and `MergeConflicts` in `Sources/Core`; the state is `MergeSession`.
@MainActor
final class MergeView: NSView, NSTextViewDelegate {
    enum Pending { case apply, leave }

    let repo: URL
    /// Relative to the repo.
    let path: String
    private(set) var session: MergeSession?
    /// The versions could not be read (nothing to merge, not text): the next open makes a new view.
    private(set) var failed = false
    /// The file was written: stage it, then close.
    var onWritten: ((MergeView) -> Void)?
    /// "Open file" on a view with nothing to merge.
    var onOpenFile: ((MergeView) -> Void)?

    // The bar at the top: the conflicts, and the accepts for the one at the caret.
    private lazy var previous = FlatButton(title: "Previous conflict", symbol: "chevron.up", kind: .ghost, size: .icon, target: self, action: #selector(previousPressed))
    private lazy var next = FlatButton(title: "Next conflict", symbol: "chevron.down", kind: .ghost, size: .icon, target: self, action: #selector(nextPressed))
    private let counter = NSTextField(labelWithString: "")
    private lazy var acceptYours = FlatButton(title: "Accept yours", symbol: "chevron.right.2", kind: .ghost, size: .compact, target: self, action: #selector(acceptYoursPressed))
    private lazy var acceptTheirs = FlatButton(title: "Accept theirs", symbol: "chevron.left.2", kind: .ghost, size: .compact, target: self, action: #selector(acceptTheirsPressed))
    private lazy var acceptBoth = FlatButton(title: "Accept both", kind: .ghost, size: .compact, target: self, action: #selector(acceptBothPressed))
    // Claude's answers, while some wait for the user.
    private let proposalBar = FlatView(Theme.accentWash)
    private let proposalText = NSTextField(labelWithString: "")
    private lazy var acceptOne = FlatButton(title: "Accept", kind: .secondary, size: .compact, target: self, action: #selector(acceptOnePressed))
    private lazy var acceptAll = FlatButton(title: "Accept all", kind: .ghost, size: .compact, target: self, action: #selector(acceptAllPressed))
    private lazy var discard = FlatButton(title: "Discard", kind: .ghost, size: .compact, target: self, action: #selector(discardPressed))
    private var proposalHeight: NSLayoutConstraint?
    // The columns.
    private let yoursHeader = NSTextField(labelWithString: "")
    private let resultHeader = NSTextField(labelWithString: "")
    private let theirsHeader = NSTextField(labelWithString: "")
    private let leftScroll = NSTextView.scrollableTextView()
    private let centreScroll = CodeTextView.scrollableTextView()
    private let rightScroll = NSTextView.scrollableTextView()
    private var leftText: NSTextView { leftScroll.documentView as! NSTextView }
    private var centreText: NSTextView { centreScroll.documentView as! NSTextView }
    private var rightText: NSTextView { rightScroll.documentView as! NSTextView }
    private let leftDivider = MergeDivider()
    private let rightDivider = MergeDivider()
    private let leftMarks = MergeMarks()
    private let centreMarks = MergeMarks()
    private let rightMarks = MergeMarks()
    /// The arrows in the gaps, by chunk and side, made as chunks come into view.
    private var arrows: [Int: FlatButton] = [:]
    // The foot.
    private let summary = NSTextField(labelWithString: "")
    private lazy var applyAll = FlatButton(title: "Apply non-conflicting", symbol: "wand.and.stars", kind: .ghost, size: .compact, target: self, action: #selector(applyPressed))
    private lazy var ask = FlatButton(title: "Ask Claude", claude: true, kind: .secondary, size: .compact, target: self, action: #selector(askPressed))
    private lazy var markResolved = FlatButton(title: "Mark resolved", kind: .primary, size: .compact, target: self, action: #selector(markResolvedPressed))
    private var message: NSView?

    /// The conflict at the caret or last moved to, by its place among the conflicts.
    private(set) var current: Int?
    private var syncing = false
    private var asking: Task<Void, Never>?
    /// The last thing that went wrong (an answer that did not come, a write that failed).
    private var note: String?

    init(repo: URL, path: String, context: @escaping () async -> (operation: MergeOperation?, yours: String?, theirs: String?)) {
        self.repo = repo
        self.path = path
        super.init(frame: .zero)
        build()
        show(EmptyState(symbol: "arrow.triangle.merge", title: "Reading the three versions…"))
        Task { [weak self] in
            let names = await context()
            let loaded = await MergeSession.load(repo: repo, path: path, operation: names.operation, yoursName: names.yours, theirsName: names.theirs)
            self?.loaded(loaded)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        Theme.background.setFill()
        bounds.fill()
    }

    // MARK: Building

    private func build() {
        counter.font = Theme.font(TextStyle.callout, tabular: true)
        counter.textColor = Theme.muted
        previous.addTip("Previous conflict", action: #selector(MainWindowController.previousChange(_:)))
        next.addTip("Next conflict", action: #selector(MainWindowController.nextChange(_:)))
        acceptYours.addTip("Takes yours into the result for the conflict at the caret")
        acceptTheirs.addTip("Takes theirs into the result for the conflict at the caret")
        acceptBoth.addTip("Takes yours, then theirs, for the conflict at the caret")
        let toolbar = NSStackView(views: [previous, next, counter, acceptYours, acceptTheirs, acceptBoth, NSView()])
        toolbar.orientation = .horizontal
        toolbar.alignment = .centerY
        toolbar.spacing = Space.xxs
        toolbar.setCustomSpacing(Space.s, after: next)
        toolbar.setCustomSpacing(Space.l, after: counter)
        counter.setContentCompressionResistancePriority(.required, for: .horizontal)
        // In a narrow editor the accepts step out of the bar, Accept both first; the arrows in the gaps stay.
        toolbar.setVisibilityPriority(NSStackView.VisibilityPriority(rawValue: 300), for: acceptBoth)
        toolbar.setVisibilityPriority(NSStackView.VisibilityPriority(rawValue: 400), for: acceptTheirs)
        toolbar.setVisibilityPriority(NSStackView.VisibilityPriority(rawValue: 400), for: acceptYours)

        let sparkle = NSImageView(image: NSImage(systemSymbolName: "sparkle", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: IconSize.small, weight: .semibold)) ?? NSImage())
        sparkle.contentTintColor = Theme.accent
        proposalText.font = Theme.font(TextStyle.callout)
        proposalText.textColor = Theme.text
        proposalText.lineBreakMode = .byTruncatingTail
        proposalText.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        acceptOne.addTip("Accepts Claude's answer for the conflict at the caret")
        acceptAll.addTip("Accepts every answer of Claude's still waiting in the result")
        discard.addTip("Takes Claude's answers back out: those conflicts show the base again")
        let proposalRow = NSStackView(views: [sparkle, proposalText, NSView(), acceptOne, acceptAll, discard])
        proposalRow.orientation = .horizontal
        proposalRow.alignment = .centerY
        proposalRow.spacing = Space.s
        proposalRow.setCustomSpacing(Metric.iconGap, after: sparkle)
        proposalRow.translatesAutoresizingMaskIntoConstraints = false
        proposalBar.addSubview(proposalRow)
        proposalBar.clipsToBounds = true
        proposalBar.setAccessibilityElement(true)
        proposalBar.setAccessibilityRole(.group)

        for (label, title) in [(yoursHeader, "Yours"), (resultHeader, "Result"), (theirsHeader, "Theirs")] {
            label.font = Theme.font(TextStyle.callout.weight(.medium))
            label.textColor = Theme.strong
            label.lineBreakMode = .byTruncatingTail
            label.stringValue = title
            label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        }

        summary.font = Theme.font(TextStyle.callout)
        summary.textColor = Theme.muted
        summary.lineBreakMode = .byTruncatingTail
        summary.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        applyAll.addTip("Takes every change that does not conflict into the result, from both sides")
        ask.addTip("Claude proposes lines for the conflicts left. They show in the result for you to accept; nothing is saved.")
        markResolved.addTip("Saves the result to the file and stages it with git add. Nothing is committed.")
        markResolved.setAccessibilityLabel("Mark resolved")
        let footer = NSStackView(views: [summary, NSView(), applyAll, ask, markResolved])
        footer.orientation = .horizontal
        footer.alignment = .centerY
        footer.spacing = Space.s
        // Narrow: Apply non-conflicting steps out (the arrows and the menu still apply changes); the summary truncates.
        footer.setVisibilityPriority(NSStackView.VisibilityPriority(rawValue: 400), for: applyAll)
        for button in [applyAll, ask, markResolved] { button.setContentCompressionResistancePriority(.required, for: .horizontal) }
        for button in [acceptYours, acceptTheirs, acceptBoth] { button.setContentCompressionResistancePriority(.required, for: .horizontal) }

        configure(leftScroll, label: "Yours, read-only", editable: false)
        configure(centreScroll, label: "Result", editable: true)
        configure(rightScroll, label: "Theirs, read-only", editable: false)
        // Views draw outside their frame unless told not to (macOS 14): the curves must stay in their gap.
        for view in [leftDivider, rightDivider, leftMarks, centreMarks, rightMarks] { view.clipsToBounds = true }
        for (text, marks) in [(leftText, leftMarks), (centreText, centreMarks), (rightText, rightMarks)] {
            marks.frame = text.bounds
            marks.autoresizingMask = [.width, .height]
            text.addSubview(marks)
        }

        let topLine = FlatView(Theme.border), headLine = FlatView(Theme.border), footLine = FlatView(Theme.border)
        let views: [NSView] = [toolbar, topLine, proposalBar, yoursHeader, resultHeader, theirsHeader, headLine,
                               leftScroll, leftDivider, centreScroll, rightDivider, rightScroll, footLine, footer]
        for view in views {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        let proposalHeight = proposalBar.heightAnchor.constraint(equalToConstant: 0)
        self.proposalHeight = proposalHeight
        let inset = Metric.sidebarInset
        NSLayoutConstraint.activate([
            toolbar.topAnchor.constraint(equalTo: topAnchor),
            toolbar.heightAnchor.constraint(equalToConstant: Metric.viewerBar),
            toolbar.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Space.s),
            toolbar.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -inset),
            topLine.topAnchor.constraint(equalTo: toolbar.bottomAnchor),
            topLine.leadingAnchor.constraint(equalTo: leadingAnchor),
            topLine.trailingAnchor.constraint(equalTo: trailingAnchor),
            topLine.heightAnchor.constraint(equalToConstant: Stroke.hairline),
            proposalBar.topAnchor.constraint(equalTo: topLine.bottomAnchor),
            proposalBar.leadingAnchor.constraint(equalTo: leadingAnchor),
            proposalBar.trailingAnchor.constraint(equalTo: trailingAnchor),
            proposalHeight,
            proposalRow.leadingAnchor.constraint(equalTo: proposalBar.leadingAnchor, constant: inset),
            proposalRow.trailingAnchor.constraint(equalTo: proposalBar.trailingAnchor, constant: -inset),
            proposalRow.centerYAnchor.constraint(equalTo: proposalBar.centerYAnchor),

            yoursHeader.topAnchor.constraint(equalTo: proposalBar.bottomAnchor, constant: Space.xs),
            resultHeader.centerYAnchor.constraint(equalTo: yoursHeader.centerYAnchor),
            theirsHeader.centerYAnchor.constraint(equalTo: yoursHeader.centerYAnchor),
            yoursHeader.leadingAnchor.constraint(equalTo: leftScroll.leadingAnchor, constant: inset),
            yoursHeader.trailingAnchor.constraint(lessThanOrEqualTo: leftScroll.trailingAnchor),
            resultHeader.leadingAnchor.constraint(equalTo: centreScroll.leadingAnchor, constant: inset),
            resultHeader.trailingAnchor.constraint(lessThanOrEqualTo: centreScroll.trailingAnchor),
            theirsHeader.leadingAnchor.constraint(equalTo: rightScroll.leadingAnchor, constant: inset),
            theirsHeader.trailingAnchor.constraint(lessThanOrEqualTo: rightScroll.trailingAnchor, constant: -inset),
            headLine.topAnchor.constraint(equalTo: yoursHeader.bottomAnchor, constant: Space.xs),
            headLine.leadingAnchor.constraint(equalTo: leadingAnchor),
            headLine.trailingAnchor.constraint(equalTo: trailingAnchor),
            headLine.heightAnchor.constraint(equalToConstant: Stroke.hairline),

            leftScroll.topAnchor.constraint(equalTo: headLine.bottomAnchor),
            leftScroll.bottomAnchor.constraint(equalTo: footLine.topAnchor),
            leftScroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            leftDivider.leadingAnchor.constraint(equalTo: leftScroll.trailingAnchor),
            leftDivider.widthAnchor.constraint(equalToConstant: Metric.mergeDivider),
            centreScroll.leadingAnchor.constraint(equalTo: leftDivider.trailingAnchor),
            rightDivider.leadingAnchor.constraint(equalTo: centreScroll.trailingAnchor),
            rightDivider.widthAnchor.constraint(equalToConstant: Metric.mergeDivider),
            rightScroll.leadingAnchor.constraint(equalTo: rightDivider.trailingAnchor),
            rightScroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            centreScroll.widthAnchor.constraint(equalTo: leftScroll.widthAnchor),
            rightScroll.widthAnchor.constraint(equalTo: leftScroll.widthAnchor),

            footLine.leadingAnchor.constraint(equalTo: leadingAnchor),
            footLine.trailingAnchor.constraint(equalTo: trailingAnchor),
            footLine.heightAnchor.constraint(equalToConstant: Stroke.hairline),
            footer.topAnchor.constraint(equalTo: footLine.bottomAnchor),
            footer.heightAnchor.constraint(equalToConstant: Metric.toolHeader),
            footer.bottomAnchor.constraint(equalTo: bottomAnchor),
            footer.leadingAnchor.constraint(equalTo: leadingAnchor, constant: inset),
            footer.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -inset),
        ])
        for (column, scroll) in [leftScroll, centreScroll, rightScroll].enumerated() {
            for divider in [leftDivider, rightDivider] where column == 0 {
                NSLayoutConstraint.activate([divider.topAnchor.constraint(equalTo: scroll.topAnchor), divider.bottomAnchor.constraint(equalTo: scroll.bottomAnchor)])
            }
            if column > 0 {
                NSLayoutConstraint.activate([scroll.topAnchor.constraint(equalTo: leftScroll.topAnchor), scroll.bottomAnchor.constraint(equalTo: leftScroll.bottomAnchor)])
            }
            NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: scroll.contentView, queue: .main) { [weak self, weak scroll] _ in
                MainActor.assumeIsolated {
                    guard let self, let scroll else { return }
                    self.scrolled(scroll)
                }
            }
        }
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel("Merge of \((path as NSString).lastPathComponent)")
    }

    /// A code column: the editor's font and colours, line numbers, no wrapping (the columns line up by their chunks).
    private func configure(_ scroll: NSScrollView, label: String, editable: Bool) {
        let text = scroll.documentView as! NSTextView
        text.textContainer?.replaceLayoutManager(BlockLayoutManager())
        text.layoutManager?.allowsNonContiguousLayout = true
        text.isEditable = editable
        text.isSelectable = true
        text.isRichText = true
        text.allowsUndo = editable
        text.smartInsertDeleteEnabled = false
        text.isAutomaticQuoteSubstitutionEnabled = false
        text.isAutomaticDashSubstitutionEnabled = false
        text.isAutomaticTextReplacementEnabled = false
        text.isAutomaticSpellingCorrectionEnabled = false
        text.isAutomaticTextCompletionEnabled = false
        text.isAutomaticLinkDetectionEnabled = false
        text.isContinuousSpellCheckingEnabled = false
        text.isGrammarCheckingEnabled = false
        text.inlinePredictionType = .no
        text.usesFontPanel = false
        text.drawsBackground = true
        text.backgroundColor = Theme.background
        text.textContainerInset = NSSize(width: Metric.gutterGap / 2, height: Space.s)
        text.delegate = self
        Theme.style(text)
        text.setAccessibilityLabel(label)
        scroll.drawsBackground = true
        scroll.backgroundColor = Theme.background
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.clipsToBounds = true
        let ruler = LineNumberRuler(textView: text, scrollView: scroll)
        ruler.clipsToBounds = true
        scroll.verticalRulerView = ruler
        scroll.hasVerticalRuler = true
        scroll.rulersVisible = true
        scroll.contentView.postsBoundsChangedNotifications = true
        CodeLayout.setWraps(false, textView: text, in: scroll)
    }

    private func show(_ state: EmptyState) {
        message?.removeFromSuperview()
        let host = NSHostingView(rootView: state)
        host.sizingOptions = []
        host.translatesAutoresizingMaskIntoConstraints = false
        addSubview(host)
        NSLayoutConstraint.activate([
            host.topAnchor.constraint(equalTo: topAnchor),
            host.bottomAnchor.constraint(equalTo: bottomAnchor),
            host.leadingAnchor.constraint(equalTo: leadingAnchor),
            host.trailingAnchor.constraint(equalTo: trailingAnchor),
        ])
        message = host
    }

    // MARK: Loading

    private func loaded(_ result: Result<MergeSession, MergeSession.LoadFailure>) {
        switch result {
        case .failure(let failure):
            failed = true
            show(EmptyState(symbol: "checkmark.circle", title: failure.title, detail: failure.detail,
                            action: .init(title: "Open file") { [weak self] in if let self { self.onOpenFile?(self) } }))
        case .success(let session):
            message?.removeFromSuperview()
            message = nil
            self.session = session
            session.onChange = { [weak self] in self?.refresh() }
            fill(session)
        }
    }

    private func fill(_ session: MergeSession) {
        let attributes = ReaderDocument.codeAttributes
        leftText.textStorage?.setAttributedString(NSAttributedString(string: VersionLines.join(session.merge.ours), attributes: attributes))
        rightText.textStorage?.setAttributedString(NSAttributedString(string: VersionLines.join(session.merge.theirs), attributes: attributes))
        centreText.layoutManager?.replaceTextStorage(session.buffer.storage)
        (centreText as? CodeTextView)?.buffer = session.buffer
        (centreScroll.verticalRulerView as? LineNumberRuler)?.textStorageChanged()
        for (text, side) in [(leftText, session.merge.ours), (rightText, session.merge.theirs)] {
            Task { [weak text] in
                guard let coloured = await Highlighter.highlighted(VersionLines.join(side), fileName: session.fileName, attributes: attributes), let text else { return }
                Highlighter.show(coloured, in: text)
            }
        }
        let sides = session.operation?.sides
        header(yoursHeader, "Yours", session.yoursName, tip: sides?.yours)
        header(theirsHeader, "Theirs", session.theirsName, tip: sides?.theirs)
        header(resultHeader, "Result", session.fileName, tip: "What the file will hold. It starts as the base, the version both sides began from.")
        needsLayout = true
        layoutSubtreeIfNeeded()
        refresh()
        if !session.merge.conflicts.isEmpty { select(conflict: 0) }
    }

    private func header(_ label: NSTextField, _ title: String, _ detail: String?, tip: String?) {
        // One line, cut at its end: a long branch name never pushes the columns' headers onto two lines.
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = .byTruncatingTail
        let text = NSMutableAttributedString(string: title, attributes: [.font: Theme.font(TextStyle.callout.weight(.medium)), .foregroundColor: Theme.strong,
                                                                         .paragraphStyle: paragraph])
        if let detail {
            text.append(NSAttributedString(string: "  " + detail, attributes: [.font: Theme.font(TextStyle.mono), .foregroundColor: Theme.muted, .paragraphStyle: paragraph]))
        }
        label.usesSingleLineMode = true
        label.maximumNumberOfLines = 1
        label.attributedStringValue = text
        label.setAccessibilityLabel(detail.map { "\(title), \($0)" } ?? title)
        if let tip { label.addTip(tip) }
    }

    // MARK: Drawing the chunks

    private enum Column { case yours, result, theirs }

    /// The colour of chunk `index` in a column, and how strongly: red for a conflict, the accent for Claude's answer
    /// in the result, and for a change one side made what it did (added green, changed amber, deleted grey).
    private func tint(_ index: Int, _ status: MergeChunkStatus, in column: Column) -> (NSColor, CGFloat)? {
        guard let session else { return nil }
        let chunk = session.merge.chunks[index]
        let alpha = status.isDecided ? MergeBand.done : MergeBand.waiting
        if column == .result, status == .proposed || status == .claude { return (Theme.accent, alpha) }
        if chunk.isConflict { return (Theme.removed, alpha) }
        func change(_ side: [String]) -> NSColor { chunk.baseLines.isEmpty ? Theme.added : side.isEmpty ? Theme.muted : Theme.modified }
        switch column {
        case .yours: return chunk.oursChanged ? (change(chunk.oursLines), alpha) : nil
        case .theirs: return chunk.theirsChanged ? (change(chunk.theirsLines), alpha) : nil
        case .result: return (change(chunk.kind == .theirs ? chunk.theirsLines : chunk.oursLines), alpha)
        }
    }

    /// Everything that follows the session: bands, marks, the arrows, the bars.
    func refresh() {
        guard let session else { return }
        let statuses = session.statuses
        let chunks = session.merge.chunks
        let oursLength = leftText.textStorage?.length ?? 0, theirsLength = rightText.textStorage?.length ?? 0
        let resultLength = session.buffer.storage.length
        var left: [(range: NSRange, color: NSColor)] = [], centre: [(range: NSRange, color: NSColor)] = [], right: [(range: NSRange, color: NSColor)] = []
        for index in chunks.indices {
            let chunk = chunks[index], status = statuses[index]
            if let (colour, alpha) = tint(index, status, in: .yours), !chunk.ours.isEmpty {
                left.append((MergeSession.characters(chunk.ours, starts: session.oursStarts, length: oursLength), colour.withAlphaComponent(alpha)))
            }
            if let (colour, alpha) = tint(index, status, in: .theirs), !chunk.theirs.isEmpty {
                right.append((MergeSession.characters(chunk.theirs, starts: session.theirsStarts, length: theirsLength), colour.withAlphaComponent(alpha)))
            }
            if let (colour, alpha) = tint(index, status, in: .result), !session.ranges[index].isEmpty {
                centre.append((MergeSession.characters(session.ranges[index], starts: session.starts, length: resultLength), colour.withAlphaComponent(alpha)))
            }
        }
        (leftText.layoutManager as? BlockLayoutManager)?.overlayBands = left
        (centreText.layoutManager as? BlockLayoutManager)?.overlayBands = centre
        (rightText.layoutManager as? BlockLayoutManager)?.overlayBands = right
        if let current, !session.merge.conflicts.indices.contains(current) { self.current = nil }
        updateBars(statuses)
        placeDecorations()
    }

    private func updateBars(_ statuses: [MergeChunkStatus]) {
        guard let session else { return }
        let conflicts = session.merge.conflicts
        counter.stringValue = MergeConflicts.counter(current: current, total: conflicts.count)
        counter.setAccessibilityLabel(counter.stringValue)
        previous.isEnabled = !conflicts.isEmpty
        next.isEnabled = !conflicts.isEmpty
        let here = current.map { conflicts[$0] }
        let status = here.map { statuses[$0] }
        acceptYours.isEnabled = here != nil && status != .yours
        acceptTheirs.isEnabled = here != nil && status != .theirs
        acceptBoth.isEnabled = here != nil && status != .both
        for button in [acceptYours, acceptTheirs, acceptBoth] {
            button.setAccessibilityLabel(button.title + (current.map { ", conflict \($0 + 1)" } ?? ""))
        }

        let proposed = statuses.filter { $0 == .proposed }.count
        let shown = proposed > 0
        proposalBar.isHidden = !shown
        proposalHeight?.constant = shown ? Metric.viewerBar : 0
        if shown {
            var text = proposed == 1 ? "Claude proposed an answer, in blue in the result. Accept it, or change it by hand."
                : "Claude proposed \(proposed) answers, in blue in the result. Accept them, or change them by hand."
            if let here, status == .proposed, let reason = session.proposals[here]?.reason, !reason.isEmpty, let current {
                text = "Conflict \(current + 1): " + reason
            }
            proposalText.stringValue = text
            proposalBar.setAccessibilityLabel(text)
            acceptOne.isHidden = status != .proposed
            acceptOne.setAccessibilityLabel("Accept Claude's answer" + (current.map { ", conflict \($0 + 1)" } ?? ""))
        }

        summary.stringValue = note ?? MergeConflicts.summary(conflictsLeft: session.conflictsLeft, changesLeft: session.changesLeft, proposed: proposed)
        summary.textColor = note == nil ? Theme.muted : Theme.removed
        applyAll.isEnabled = session.changesLeft > 0
        ask.isEnabled = asking == nil && !session.openForClaude.isEmpty
        let title = asking == nil ? "Ask Claude" : "Asking Claude…"
        if ask.title != title {
            ask.title = title
            ask.invalidateIntrinsicContentSize()
        }
        ask.setAccessibilityLabel(title)
        markResolved.isEnabled = session.canMarkResolved
    }

    /// The y of the top of a line (0-based) in a column, in the text view's coordinates; past the last line, the
    /// bottom of the text.
    private func top(ofLine line: Int, starts: [Int], in text: NSTextView) -> CGFloat {
        guard let manager = text.layoutManager, let container = text.textContainer else { return 0 }
        let origin = text.textContainerOrigin.y
        let length = text.textStorage?.length ?? 0
        if line >= starts.count - 1 { return manager.usedRect(for: container).maxY + origin }
        let character = starts[line]
        if character >= length {
            let extra = manager.extraLineFragmentRect
            return (extra.isEmpty ? manager.usedRect(for: container).maxY : extra.minY) + origin
        }
        let glyph = manager.glyphIndexForCharacter(at: character)
        return manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil).minY + origin
    }

    /// The matching points of the three columns (`MergeScroll`): each chunk's top and bottom, then the end.
    private func points() -> (yours: [Double], result: [Double], theirs: [Double])? {
        guard let session else { return nil }
        let lines = session.merge.boundaries(result: session.ranges, resultCount: session.lines.count)
        let yours = lines.ours.map { Double(top(ofLine: $0, starts: session.oursStarts, in: leftText)) }
        let result = lines.result.map { Double(top(ofLine: $0, starts: session.starts, in: centreText)) }
        let theirs = lines.theirs.map { Double(top(ofLine: $0, starts: session.theirsStarts, in: rightText)) }
        return (yours, result, theirs)
    }

    /// The marks for chunks with no lines in a column, the outline of the conflict at the caret, the curves in the
    /// gaps and the arrows on them.
    private func placeDecorations() {
        guard let session else { return }
        let statuses = session.statuses
        var leftBands: [MergeDivider.Band] = [], rightBands: [MergeDivider.Band] = []
        var marks: (left: [MergeMarks.Mark], centre: [MergeMarks.Mark], right: [MergeMarks.Mark]) = ([], [], [])
        var used = Set<Int>()
        let here = current.map { session.merge.conflicts[$0] }
        for (index, chunk) in session.merge.chunks.enumerated() {
            let status = statuses[index], range = session.ranges[index]
            let yours = (top(ofLine: chunk.ours.lowerBound, starts: session.oursStarts, in: leftText), top(ofLine: chunk.ours.upperBound, starts: session.oursStarts, in: leftText))
            let result = (top(ofLine: range.lowerBound, starts: session.starts, in: centreText), top(ofLine: range.upperBound, starts: session.starts, in: centreText))
            let theirs = (top(ofLine: chunk.theirs.lowerBound, starts: session.theirsStarts, in: rightText), top(ofLine: chunk.theirs.upperBound, starts: session.theirsStarts, in: rightText))
            let colour = tint(index, status, in: .result)?.0 ?? Theme.muted
            let alpha = status.isDecided ? MergeBand.done : MergeBand.waiting
            if chunk.ours.isEmpty, chunk.oursChanged || chunk.isConflict { marks.left.append(.init(y: yours.0, colour: colour)) }
            if chunk.theirs.isEmpty, chunk.theirsChanged || chunk.isConflict { marks.right.append(.init(y: theirs.0, colour: colour)) }
            if range.isEmpty { marks.centre.append(.init(y: result.0, colour: colour)) }
            if index == here {
                marks.left.append(.init(y: yours.0, colour: colour, outline: yours.1))
                marks.centre.append(.init(y: result.0, colour: colour, outline: result.1))
                marks.right.append(.init(y: theirs.0, colour: colour, outline: theirs.1))
            }
            // The curves join yours to the result on the left, the result to theirs on the right.
            func inDivider(_ divider: MergeDivider, _ text: NSTextView, _ y: CGFloat) -> CGFloat { divider.convert(NSPoint(x: 0, y: y), from: text).y }
            if chunk.oursChanged {
                leftBands.append(.init(leftTop: inDivider(leftDivider, leftText, yours.0), leftBottom: inDivider(leftDivider, leftText, yours.1),
                                       rightTop: inDivider(leftDivider, centreText, result.0), rightBottom: inDivider(leftDivider, centreText, result.1),
                                       colour: tint(index, status, in: .yours)?.0 ?? colour, alpha: alpha))
                if let mode = arrowMode(index, .yours, status) {
                    place(arrow(index, .yours, mode), in: leftDivider, top: leftBands.last!.leftTop, bottom: leftBands.last!.leftBottom)
                    used.insert(index * 2)
                }
            }
            if chunk.theirsChanged {
                rightBands.append(.init(leftTop: inDivider(rightDivider, centreText, result.0), leftBottom: inDivider(rightDivider, centreText, result.1),
                                        rightTop: inDivider(rightDivider, rightText, theirs.0), rightBottom: inDivider(rightDivider, rightText, theirs.1),
                                        colour: tint(index, status, in: .theirs)?.0 ?? colour, alpha: alpha))
                if let mode = arrowMode(index, .theirs, status) {
                    place(arrow(index, .theirs, mode), in: rightDivider, top: rightBands.last!.rightTop, bottom: rightBands.last!.rightBottom)
                    used.insert(index * 2 + 1)
                }
            }
        }
        for (key, button) in arrows where !used.contains(key) { button.isHidden = true }
        leftDivider.bands = leftBands
        rightDivider.bands = rightBands
        leftMarks.marks = marks.left
        centreMarks.marks = marks.centre
        rightMarks.marks = marks.right
    }

    private enum ArrowMode { case accept, append }

    /// Yours' arrow takes yours in; once theirs is in a conflict, it adds yours after. Hidden once yours is in.
    private func arrowMode(_ index: Int, _ side: MergeChoice, _ status: MergeChunkStatus) -> ArrowMode? {
        guard let chunk = session?.merge.chunks[index] else { return nil }
        switch (side, status) {
        case (.yours, .yours), (.yours, .both), (.theirs, .theirs), (.theirs, .both): return nil
        case (.yours, .theirs), (.theirs, .yours): return chunk.isConflict ? .append : .accept
        default: return .accept
        }
    }

    private func arrow(_ index: Int, _ side: MergeChoice, _ mode: ArrowMode) -> FlatButton {
        let key = index * 2 + (side == .theirs ? 1 : 0)
        let symbol = mode == .append ? "text.append" : side == .yours ? "chevron.right.2" : "chevron.left.2"
        let who = side == .yours ? "yours" : "theirs"
        let title = mode == .append ? "Add \(who) after \(side == .yours ? "theirs" : "yours")" : "Accept \(who)"
        let label = title + ", " + name(of: index)
        if let button = arrows[key], button.accessibilityLabel() == label { return button }
        arrows[key]?.removeFromSuperview()
        let button = FlatButton(title: title, symbol: symbol, kind: .ghost, size: .icon, target: self, action: #selector(arrowPressed(_:)))
        button.tag = key
        button.setAccessibilityLabel(label)
        button.addTip(title)
        (side == .yours ? leftDivider : rightDivider).addSubview(button)
        arrows[key] = button
        return button
    }

    /// "conflict 2" or "change 3", as the arrows and the report name a chunk.
    private func name(of index: Int) -> String {
        guard let session else { return "" }
        let chunks = session.merge.chunks
        if chunks[index].isConflict { return "conflict \((session.merge.conflicts.firstIndex(of: index) ?? 0) + 1)" }
        return "change \(chunks[..<index].filter { !$0.isConflict }.count + 1)"
    }

    /// At the chunk's top in the gap, kept inside the chunk and the gap; hidden while the chunk is out of view.
    private func place(_ button: FlatButton, in divider: MergeDivider, top: CGFloat, bottom: CGFloat) {
        let size = Metric.buttonCompact
        let visible = bottom >= 0 && top <= divider.bounds.height
        button.isHidden = !visible
        guard visible else { return }
        let y = min(max(top, 0), max(top, bottom - size), divider.bounds.height - size)
        button.frame = NSRect(x: (divider.bounds.width - size) / 2, y: y, width: size, height: size)
    }

    override func layout() {
        super.layout()
        // Bands reach across the visible width even where the lines are short.
        for scroll in [leftScroll, centreScroll, rightScroll] {
            guard let text = scroll.documentView as? NSTextView else { continue }
            let width = scroll.contentSize.width
            if text.minSize.width != width { text.minSize = NSSize(width: width, height: text.minSize.height) }
            if text.frame.width < width { text.setFrameSize(NSSize(width: width, height: text.frame.height)) }
        }
        placeDecorations()
    }

    // MARK: Scrolling together

    /// One column scrolled: the other two follow, matched at the middle of the view (`MergeScroll`); sideways
    /// they keep the same place.
    private func scrolled(_ source: NSScrollView) {
        defer { leftDivider.needsDisplay = true; rightDivider.needsDisplay = true; placeDecorations() }
        guard !syncing, session != nil, let points = points() else { return }
        syncing = true
        defer { syncing = false }
        let columns: [(NSScrollView, [Double])] = [(leftScroll, points.yours), (centreScroll, points.result), (rightScroll, points.theirs)]
        guard let from = columns.first(where: { $0.0 === source }) else { return }
        let clip = source.contentView.bounds
        let middle = Double(clip.midY)
        for (target, to) in columns where target !== source {
            let view = target.contentView
            let mapped = MergeScroll.map(middle, from: from.1, to: to)
            let height = Double(view.bounds.height)
            let document = Double(target.documentView?.frame.height ?? 0)
            let y = min(max(mapped - height / 2, 0), max(0, document - height))
            let origin = view.constrainBoundsRect(NSRect(x: clip.minX, y: CGFloat(y), width: view.bounds.width, height: view.bounds.height)).origin
            if origin != view.bounds.origin {
                view.setBoundsOrigin(origin)
                target.reflectScrolledClipView(view)
            }
        }
    }

    /// Scrolls one column ("yours", "result" or "theirs") to `y`, as a trackpad would: the others follow.
    func scroll(_ column: String, to y: CGFloat) {
        let scroll = column == "yours" ? leftScroll : column == "theirs" ? rightScroll : centreScroll
        let clip = scroll.contentView
        clip.setBoundsOrigin(clip.constrainBoundsRect(NSRect(x: clip.bounds.minX, y: y, width: clip.bounds.width, height: clip.bounds.height)).origin)
        scroll.reflectScrolledClipView(clip)
    }

    // MARK: Moving between conflicts

    var canMoveToConflict: Bool { session.map { !$0.merge.conflicts.isEmpty } ?? false }

    /// F7 and ⇧F7: the next or previous conflict, round to the first or last.
    func moveToConflict(forward: Bool) {
        guard let session, !session.merge.conflicts.isEmpty else { return }
        let count = session.merge.conflicts.count
        let target: Int
        if let current { target = (current + (forward ? 1 : -1) + count) % count } else { target = forward ? 0 : count - 1 }
        select(conflict: target)
    }

    /// Puts the caret at a conflict's first line in the result and brings it a third of the way down the view.
    func select(conflict: Int) {
        guard let session, session.merge.conflicts.indices.contains(conflict) else { return }
        current = conflict
        let range = session.ranges[session.merge.conflicts[conflict]]
        let start = MergeSession.characters(range, starts: session.starts, length: session.buffer.storage.length).location
        centreText.setSelectedRange(NSRange(location: start, length: 0))
        let y = top(ofLine: range.lowerBound, starts: session.starts, in: centreText)
        let clip = centreScroll.contentView
        let target = clip.constrainBoundsRect(NSRect(x: clip.bounds.minX, y: max(0, y - clip.bounds.height / 3), width: clip.bounds.width, height: clip.bounds.height))
        clip.setBoundsOrigin(target.origin)
        centreScroll.reflectScrolledClipView(clip)
        refresh()
    }

    // MARK: Actions

    /// The chunk the toolbar's accepts act on: the conflict at the caret.
    private var currentChunk: Int? { current.flatMap { session?.merge.conflicts[$0] } }

    /// `mergeaccept` and the toolbar: one side, or both, into a conflict (by its place among the conflicts).
    func accept(_ choice: MergeChoice, conflict: Int) {
        guard let session, session.merge.conflicts.indices.contains(conflict) else { return }
        current = conflict
        session.accept(choice, at: session.merge.conflicts[conflict], in: centreText)
    }

    @objc private func previousPressed() { moveToConflict(forward: false) }
    @objc private func nextPressed() { moveToConflict(forward: true) }
    @objc private func acceptYoursPressed() { if let current { accept(.yours, conflict: current) } }
    @objc private func acceptTheirsPressed() { if let current { accept(.theirs, conflict: current) } }
    @objc private func acceptBothPressed() { if let current { accept(.both, conflict: current) } }

    @objc private func arrowPressed(_ sender: NSButton) {
        guard let session else { return }
        let index = sender.tag / 2, side: MergeChoice = sender.tag % 2 == 0 ? .yours : .theirs
        guard session.merge.chunks.indices.contains(index) else { return }
        if let place = session.merge.conflicts.firstIndex(of: index) { current = place }
        if arrowMode(index, side, session.status(index)) == .append {
            session.append(side, at: index, in: centreText)
        } else {
            session.accept(side, at: index, in: centreText)
        }
    }

    @objc func applyPressed() {
        session?.applyNonConflicting(in: centreText)
    }

    @objc private func acceptAllPressed() { session?.acceptProposal(nil) }
    @objc private func acceptOnePressed() { if let currentChunk { session?.acceptProposal(currentChunk) } }

    @objc private func discardPressed() {
        guard let session else { return }
        session.discardProposals(in: centreText)
    }

    /// Ask Claude to resolve: answers for the conflicts left, shown in the result as Claude's.
    @objc func askPressed() {
        guard let session, asking == nil else { return }
        note = nil
        asking = Task { [weak self] in
            let result = await session.askClaude(language: DocumentKind.language(of: session.fileName))
            guard let self else { return }
            self.asking = nil
            switch result {
            case .success(let answers):
                // A conflict decided while Claude was thinking keeps what the user chose.
                let open = Set(session.openForClaude)
                session.show(answers.filter { open.contains($0.key) }, in: self.centreText)
                if let first = session.merge.conflicts.firstIndex(where: { answers[$0] != nil }) { self.select(conflict: first) }
            case .failure(let failure):
                self.note = failure.text
            }
            self.refresh()
        }
        refresh()
    }

    @objc private func markResolvedPressed() { finish(pending: nil) }

    /// Mark resolved: once every conflict is decided and Claude's answers reviewed, the result is written to the file
    /// through the save rules, then staged (`onWritten`). Changes not applied are asked about first; a file changed on
    /// disk since it was read is asked about too. Nothing is committed.
    func finish(pending: Pending?, anyway: Bool = false) {
        guard let session, session.canMarkResolved else { NSSound.beep(); return }
        if session.changesLeft > 0, pending == nil {
            let alert = NSAlert()
            let count = session.changesLeft
            alert.messageText = count == 1 ? "1 change is not in the result" : "\(count) changes are not in the result"
            alert.informativeText = "Changes from one side that do not conflict are left out until they are applied."
            alert.addButton(withTitle: "Apply Them")
            alert.addButton(withTitle: "Leave Them Out")
            alert.addButton(withTitle: "Cancel")
            ask(alert) { [weak self] response in
                switch response {
                case .alertFirstButtonReturn: self?.finish(pending: .apply)
                case .alertSecondButtonReturn: self?.finish(pending: .leave)
                default: break
                }
            }
            return
        }
        switch pending {
        case .apply?: session.applyNonConflicting(in: centreText)
        case .leave?:
            for index in session.merge.chunks.indices where !session.merge.chunks[index].isConflict && session.status(index) == .pending {
                session.leaveOut(index, in: centreText)
            }
        case nil: break
        }
        switch session.write(anyway: anyway) {
        case .written:
            note = nil
            onWritten?(self)
        case .changedOnDisk:
            let alert = NSAlert()
            alert.messageText = "\(session.fileName) changed on disk"
            alert.informativeText = "It changed after the merge view read it. Writing the result replaces that change."
            alert.addButton(withTitle: "Write Anyway")
            alert.addButton(withTitle: "Cancel")
            ask(alert) { [weak self] response in
                if response == .alertFirstButtonReturn { self?.finish(pending: pending ?? .apply, anyway: true) }
            }
        case .failed(let reason):
            note = "Couldn't save \(session.fileName): \(reason)"
            refresh()
        }
    }

    /// Something went wrong after the file was written (git add refused): said at the foot.
    func failed(_ text: String) {
        note = text
        refresh()
    }

    private func ask(_ alert: NSAlert, _ answer: @escaping (NSApplication.ModalResponse) -> Void) {
        if let window, window.isVisible { alert.beginSheetModal(for: window, completionHandler: answer) } else { answer(alert.runModal()) }
    }

    // MARK: The result's text view

    func undoManager(for view: NSTextView) -> UndoManager? {
        view === centreText ? session?.buffer.undo : view.window?.undoManager
    }

    func textDidChange(_ notification: Notification) {
        session?.buffer.finishEdit()
    }

    /// Return keeps the line's indentation; Tab indents with the file's own, as in the editor.
    func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard textView === centreText, let buffer = session?.buffer, textView.isEditable else { return false }
        let text = textView.string as NSString
        let selection = textView.selectedRange()
        let lineStart = text.lineRange(for: NSRange(location: selection.location, length: 0)).location
        let beforeCaret = text.substring(with: NSRange(location: lineStart, length: selection.location - lineStart))
        switch selector {
        case #selector(NSResponder.insertNewline(_:)):
            textView.insertText(IndentStyle.newline(beforeCaret: beforeCaret, lineEnding: buffer.format.lineEnding.rawValue), replacementRange: selection)
        case #selector(NSResponder.insertTab(_:)):
            textView.insertText(buffer.indent.tabInsertion(beforeCaret: beforeCaret), replacementRange: selection)
        default:
            return false
        }
        return true
    }

    /// The caret in a conflict makes it the one the toolbar acts on.
    func textViewDidChangeSelection(_ notification: Notification) {
        guard let session, (notification.object as? NSTextView) === centreText else { return }
        let line = session.line(atOffset: centreText.selectedRange().location)
        guard let index = session.chunk(atLine: line), let place = session.merge.conflicts.firstIndex(of: index), place != current else { return }
        current = place
        refresh()
    }

    /// The result's menu: the chunk under the pointer can be taken from either side, both, or left as the base.
    func textView(_ view: NSTextView, menu: NSMenu, for event: NSEvent, at charIndex: Int) -> NSMenu? {
        guard view === centreText, let session else { return menu }
        let line = session.line(atOffset: charIndex)
        guard let index = session.chunk(atLine: line) else { return menu }
        let chunk = session.merge.chunks[index]
        let status = session.status(index)
        var items: [NSMenuItem] = []
        func add(_ title: String, _ action: @escaping () -> Void) {
            let handler = MenuAction(action)
            let item = NSMenuItem(title: title, action: #selector(MenuAction.perform(_:)), keyEquivalent: "")
            item.target = handler
            item.representedObject = handler
            items.append(item)
        }
        if status == .proposed { add("Accept Claude's Answer") { session.acceptProposal(index) } }
        if chunk.oursChanged { add("Accept Yours") { [weak self] in if let self { session.accept(.yours, at: index, in: self.centreText) } } }
        if chunk.theirsChanged { add("Accept Theirs") { [weak self] in if let self { session.accept(.theirs, at: index, in: self.centreText) } } }
        if chunk.isConflict { add("Accept Both") { [weak self] in if let self { session.accept(.both, at: index, in: self.centreText) } } }
        add(chunk.isConflict ? "Keep the Base" : "Leave the Change Out") { [weak self] in if let self { session.leaveOut(index, in: self.centreText) } }
        for (offset, item) in items.enumerated() { menu.insertItem(item, at: offset) }
        menu.insertItem(.separator(), at: items.count)
        return menu
    }

    // MARK: Report

    /// What the merge view shows, as text, for `mergereport`.
    var report: String {
        guard let session else { return "file: \(path)\nstate: \(failed ? "nothing to merge" : "loading")\n" }
        let statuses = session.statuses
        var out = "file: \(path)\n"
        out += "operation: \(session.operation?.rawValue ?? "none")\n"
        out += "yours: \(session.yoursName ?? "?")\ntheirs: \(session.theirsName ?? "?")\n"
        out += "counter: \(counter.stringValue)\n"
        out += "summary: \(summary.stringValue)\n"
        out += "proposal bar: \(proposalBar.isHidden ? "hidden" : proposalText.stringValue)\n"
        out += "mark resolved: \(markResolved.isEnabled ? "enabled" : "disabled")\n"
        out += "chunks:\n"
        for (index, chunk) in session.merge.chunks.enumerated() {
            let range = session.ranges[index]
            out += "  \(name(of: index)) (\(chunk.kind)): \(statuses[index].rawValue), base \(chunk.base), result \(range)"
            if let reason = session.proposals[index]?.reason { out += " — Claude: \(reason)" }
            out += "\n"
        }
        let visible = arrows.values.filter { !$0.isHidden }.compactMap { $0.accessibilityLabel() }.sorted()
        out += "arrows: \(visible.joined(separator: "; "))\n"
        out += "--- result\n" + session.buffer.storage.string
        return out
    }
}

/// The gap between two columns: each chunk as a band from its lines on the left to its lines on the right, curved
/// as JetBrains draws them, so a chunk of ten lines on one side and two on the other still reads as one.
private final class MergeDivider: NSView {
    struct Band {
        var leftTop: CGFloat
        var leftBottom: CGFloat
        var rightTop: CGFloat
        var rightBottom: CGFloat
        var colour: NSColor
        var alpha: CGFloat
    }

    var bands: [Band] = [] { didSet { needsDisplay = true } }

    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        Theme.background.setFill()
        bounds.fill()
        let width = bounds.width, middle = width / 2
        for band in bands where max(band.leftBottom, band.rightBottom) >= 0 && min(band.leftTop, band.rightTop) <= bounds.height {
            let top = NSBezierPath(), bottom = NSBezierPath()
            top.move(to: NSPoint(x: 0, y: band.leftTop))
            top.curve(to: NSPoint(x: width, y: band.rightTop), controlPoint1: NSPoint(x: middle, y: band.leftTop), controlPoint2: NSPoint(x: middle, y: band.rightTop))
            bottom.move(to: NSPoint(x: width, y: band.rightBottom))
            bottom.curve(to: NSPoint(x: 0, y: band.leftBottom), controlPoint1: NSPoint(x: middle, y: band.rightBottom), controlPoint2: NSPoint(x: middle, y: band.leftBottom))
            let shape = NSBezierPath()
            shape.append(top)
            shape.line(to: NSPoint(x: width, y: band.rightBottom))
            shape.append(bottom)
            shape.close()
            band.colour.withAlphaComponent(band.alpha).setFill()
            shape.fill()
            // The edges, so a chunk with no lines on one side still shows where it goes.
            band.colour.withAlphaComponent(MergeBand.edge * band.alpha / MergeBand.waiting).setStroke()
            for edge in [top, bottom] {
                edge.lineWidth = Stroke.hairline
                edge.stroke()
            }
        }
    }
}

/// Drawn over a column's text: a line where a chunk has no lines in it (an addition not taken, a deletion), and
/// lines above and below the conflict at the caret. Clicks go through to the text.
private final class MergeMarks: NSView {
    struct Mark {
        var y: CGFloat
        var colour: NSColor
        /// With a bottom: the conflict at the caret, outlined from `y` to here.
        var outline: CGFloat?
    }

    var marks: [Mark] = [] { didSet { needsDisplay = true } }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        for mark in marks {
            if let bottom = mark.outline {
                mark.colour.setFill()
                NSRect(x: 0, y: mark.y, width: bounds.width, height: Stroke.hairline).fill()
                NSRect(x: 0, y: max(mark.y, bottom - Stroke.hairline), width: bounds.width, height: Stroke.hairline).fill()
            } else {
                mark.colour.setFill()
                NSRect(x: 0, y: mark.y - Stroke.indicator / 2, width: bounds.width, height: Stroke.indicator).fill()
            }
        }
    }
}
