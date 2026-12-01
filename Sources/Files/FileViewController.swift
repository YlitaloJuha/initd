import AppKit
import SwiftUI

extension Notification.Name {
    /// Open a file in the reader. The object is the file's URL. Optional `userInfo`:
    /// - `"keep"`: Bool. True opens an ordinary tab; without it the file replaces the preview tab, as a single click
    ///   in the tree does. Send it for a double click in the tree, and from ⌘K.
    /// - `"line"`: Int, 1-based. Scrolls to that line and marks it briefly. In markdown, the heading above that
    ///   source line.
    /// - `"anchor"`: String. A markdown heading to scroll to, by its title or its slug ("seed-data").
    static let openFile = Notification.Name("initd.openFile")
}

extension Settings {
    /// "preview" or "source": how markdown files open. One choice for every file, kept between launches.
    static let markdownMode = "markdownMode"
}

/// A markdown file shown rendered, or as its own text with line numbers.
enum MarkdownMode: String {
    case preview, source

    static var current: MarkdownMode {
        get { UserDefaults.standard.string(forKey: Settings.markdownMode).flatMap(MarkdownMode.init) ?? .preview }
        set { UserDefaults.standard.set(newValue.rawValue, forKey: Settings.markdownMode) }
    }
}

/// The reader's document: one file's text, a rendered markdown file, a diff, an image, or a short message.
/// The tab strip and the breadcrumb above it belong to `ReaderViewController`; this view shows, scrolls, and lets
/// a file's text be edited lightly: code and a markdown file's Source, through the tab's `EditBuffer`, whose
/// storage is put into the text view while the tab is in front. Diffs, reviews and rendered markdown stay read-only.
final class FileViewController: NSViewController, NSTextViewDelegate {
    /// The caret or selection moved in code (nil for prose, images and messages): for the status bar.
    var onSelection: ((TextSelection?) -> Void)?
    /// The document scrolled: the reader updates the heading in the breadcrumb.
    var onScroll: (() -> Void)?
    /// A link was clicked. Return true when it was handled (a file in the repo, a heading here).
    var onLink: ((URL) -> Bool)?
    /// "Open in Default App" on a file the reader cannot show.
    var onOpenExternally: (() -> Void)?
    /// The document's context menu, before it shows: the reader adds "Comment on Lines…" in a review.
    var onMenu: ((NSMenu) -> NSMenu)?
    /// A pull request's details for its tab, by id: the Pull Requests area draws them.
    var pullRequestView: ((String) -> NSView?)?
    /// Draws another app's session, read-only, from its transcript's path (`ObservedTranscriptView`).
    var transcriptView: ((String) -> NSView?)?
    /// The merge view of a conflicted file, from its path (`MergeView`).
    var mergeView: ((String) -> NSView?)?
    /// A diff's folds or the change it is at moved: the bar above it says where it is.
    var onDiffChanged: (() -> Void)?
    /// A click on a change mark in the gutter (the line, 1-based): the reader shows that change's peek.
    var onMarkClick: ((Int) -> Void)?
    /// A key command in the code (Esc, Tab…) before the text takes it; true when handled (the change peek's Esc).
    var onCommand: ((Selector) -> Bool)?
    /// Room between lines for views: Edit with Claude's bar and proposal, the change peek.
    let zones = TextZones()
    /// Edit with Claude under way in this document (FileViewController+InlineEdit.swift).
    var inlineEdit: InlineEditSession?
    /// ⌘-hover and ⌘-click on names in code (DefinitionLinks.swift).
    let links = DefinitionLinks()
    /// Folded code: View ▸ Folding and the gutter's chevrons (CodeFolding.swift).
    let folding = CodeFolding()

    /// The diff shown, when the document is one.
    private(set) var diff: DiffDocument?
    /// The row of the change last moved to with the previous and next change buttons (F7, ⇧F7).
    private var diffRow: Int?

    private let scrollView = CodeTextView.scrollableTextView()
    /// The lasting sideways scroll bar for unwrapped code (`HorizontalScrollBar`).
    private lazy var sideways = HorizontalScrollBar(scrollView: scrollView)
    var textView: NSTextView { scrollView.documentView as! NSTextView }
    /// The same view, with the editing commands: several carets, brackets, comments and line moves.
    var codeView: CodeTextView { scrollView.documentView as! CodeTextView }
    /// The storage for everything that is not edited (prose, diffs, read-only files). Held here, as each buffer
    /// is held by its owner: a layout manager does not keep its text storage alive.
    private var readOnlyStorage: NSTextStorage?
    /// The edit buffer of the document shown (nil when it cannot be edited); shown while the text is code or
    /// a markdown file's Source.
    private var fileBuffer: EditBuffer?
    private let imageView = NSImageView()
    private let imageArea = FlatView(Theme.background)
    private var message: NSView?
    private var markToken = 0

    /// Rendered markdown (the Preview).
    private(set) var isProse = false
    /// Text with line numbers: code, or a markdown file's Source.
    private(set) var isCode = false
    /// A markdown file, in either view: it has an outline and a Preview | Source switch.
    private(set) var isMarkdown = false
    /// Code and diffs follow View ▸ Word Wrap; prose and markdown source always wrap.
    private(set) var followsWrapSetting = false
    private(set) var headings: [MarkdownHeading] = []
    /// Where each heading starts in what is shown: the rendered text, or the source in the Source view.
    private(set) var headingOffsets: [Int?] = []
    /// What is shown, so a markdown file can switch between Preview and Source without loading again.
    private var current: ReaderDocument?

    override func loadView() {
        let root = FlatView(Theme.background)

        textView.textContainer?.replaceLayoutManager(FoldingLayoutManager()) // full-width diff bands, markdown blocks and rules; folds
        textView.layoutManager?.allowsNonContiguousLayout = true
        textView.isEditable = false
        textView.isSelectable = true
        textView.isRichText = true
        textView.usesFindBar = true
        textView.isIncrementalSearchingEnabled = true
        readOnlyStorage = textView.textStorage
        // Code is typed as it is: nothing replaced, corrected or completed on the way in.
        textView.allowsUndo = true
        textView.smartInsertDeleteEnabled = false
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticTextReplacementEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.isAutomaticTextCompletionEnabled = false
        textView.isAutomaticLinkDetectionEnabled = false
        textView.isAutomaticDataDetectionEnabled = false
        textView.isContinuousSpellCheckingEnabled = false
        textView.isGrammarCheckingEnabled = false
        textView.inlinePredictionType = .no
        textView.usesFontPanel = false
        textView.drawsBackground = true
        textView.backgroundColor = Theme.background
        textView.delegate = self
        links.attach(to: textView)
        links.isActive = { [weak self] in self?.showsCode ?? false }
        Theme.style(textView)
        // Links read as VS Code's preview: the link colour, no underline, the pointing hand.
        textView.linkTextAttributes = [.foregroundColor: Theme.link, .cursor: NSCursor.pointingHand]
        NotificationCenter.default.addObserver(forName: .codeWrapChanged, object: nil, queue: .main) { [weak self] _ in
            self?.applyWrap(keepingPlace: true)
        }
        scrollView.drawsBackground = true
        scrollView.backgroundColor = Theme.background
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        let ruler = LineNumberRuler(textView: textView, scrollView: scrollView)
        // The ruler draws past its own edge unless clipped: that was the stray line through the breadcrumb.
        ruler.clipsToBounds = true
        ruler.onMarkClick = { [weak self] line in self?.onMarkClick?(line) }
        scrollView.verticalRulerView = ruler
        scrollView.hasVerticalRuler = true
        scrollView.rulersVisible = false
        scrollView.clipsToBounds = true
        scrollView.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: scrollView.contentView, queue: .main) { [weak self] _ in
            guard let self else { return }
            self.scrollView.verticalRulerView?.needsDisplay = true
            self.sideways.refresh()
            self.onScroll?()
        }
        // New text, or the same text wrapping differently: the numbers and the sideways bar must follow.
        textView.postsFrameChangedNotifications = true
        NotificationCenter.default.addObserver(forName: NSView.frameDidChangeNotification, object: textView, queue: .main) { [weak self] _ in
            self?.scrollView.verticalRulerView?.needsDisplay = true
            self?.sideways.refresh()
        }
        zones.attach(to: textView)
        folding.attach(to: codeView, zones: zones, ruler: ruler)

        imageView.imageScaling = .scaleProportionallyDown // fit, never enlarge
        imageView.imageAlignment = .alignCenter
        imageView.imageFrameStyle = .none
        imageArea.isHidden = true
        imageView.translatesAutoresizingMaskIntoConstraints = false
        // The pane decides the size; a big picture must not push the window wider.
        for axis in [NSLayoutConstraint.Orientation.horizontal, .vertical] {
            imageView.setContentCompressionResistancePriority(.fittingSizeCompression, for: axis)
            imageView.setContentHuggingPriority(.fittingSizeCompression, for: axis)
        }

        for v in [scrollView, imageArea] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(v)
            NSLayoutConstraint.activate([
                v.topAnchor.constraint(equalTo: root.topAnchor),
                v.bottomAnchor.constraint(equalTo: root.bottomAnchor),
                v.leadingAnchor.constraint(equalTo: root.leadingAnchor),
                v.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            ])
        }
        // Over the bottom of the code, from the end of the gutter: stays while there is more to the right.
        sideways.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(sideways)
        NSLayoutConstraint.activate([
            sideways.bottomAnchor.constraint(equalTo: scrollView.bottomAnchor),
            sideways.leadingAnchor.constraint(equalTo: scrollView.leadingAnchor, constant: Metric.gutterGap),
            sideways.trailingAnchor.constraint(equalTo: scrollView.trailingAnchor),
            sideways.heightAnchor.constraint(equalToConstant: Metric.scrollBarHeight),
        ])
        sideways.isHidden = true
        imageArea.addSubview(imageView)
        NSLayoutConstraint.activate([
            imageView.topAnchor.constraint(equalTo: imageArea.topAnchor, constant: Space.x3),
            imageView.bottomAnchor.constraint(equalTo: imageArea.bottomAnchor, constant: -Space.x3),
            imageView.leadingAnchor.constraint(equalTo: imageArea.leadingAnchor, constant: Space.x3),
            imageView.trailingAnchor.constraint(equalTo: imageArea.trailingAnchor, constant: -Space.x3),
        ])
        view = root
    }

    /// Prose sits in a centred reading column; code starts `Metric.gutterGap` from its line numbers.
    override func viewDidLayout() {
        super.viewDidLayout()
        updateInsets()
        // Unwrapped code no longer stretches with the window; it must still fill it when the window grows.
        if textView.textContainer?.widthTracksTextView == false, textView.frame.width < scrollView.contentSize.width {
            textView.setFrameSize(NSSize(width: scrollView.contentSize.width, height: textView.frame.height))
        }
    }

    private func updateInsets() {
        let width: CGFloat
        if isProse {
            width = max(Space.x3, floor((scrollView.contentSize.width - Metric.readingWidth) / 2))
        } else if isCode || diff?.layout != nil {
            // The ruler draws its numbers half a gutter in from its edge; the other half is this inset.
            width = Metric.gutterGap / 2
        } else {
            width = Space.xl
        }
        let size = NSSize(width: width, height: Space.xl)
        if textView.textContainerInset != size { textView.textContainerInset = size }
    }

    // MARK: Showing

    /// Replaces what is shown. `topLine` puts that line at the top; nil keeps the place when the same file reloads.
    /// `buffer` is the file's edit buffer when it can be edited: its text is shown instead of the document's for
    /// code and markdown Source, with the caret where it was left.
    func show(_ document: ReaderDocument, topLine: Int?, buffer: EditBuffer? = nil) {
        loadViewIfNeeded()
        // An edit's bar and a peek belong to the text that is leaving.
        endInlineEdit(focus: false)
        zones.removeAll()
        links.clear() // a ⌘-hover underline belongs to the text that leaves
        folding.documentWillChange() // an edited file's folds are kept for when its tab is back
        let keepY = topLine == nil ? scrollView.contentView.bounds.origin.y : nil
        let keepLine = topLine == nil && isCode ? self.topLine : nil
        message?.removeFromSuperview()
        message = nil
        markToken += 1
        current = document
        if let leaving = self.buffer {
            // Typing in the buffer that leaves ends as an undo step, in its own undo history.
            leaving.selection = textView.selectedRange()
            textView.breakUndoCoalescing()
        }
        fileBuffer = buffer
        setGutterMarks(nil) // the reader works them out again for the new text
        isMarkdown = false
        followsWrapSetting = false
        let sameDiff = diff.map { old in if case .diff(let new) = document { old.layout?.changes.count == new.layout?.changes.count } else { false } } ?? false
        if !sameDiff { diffRow = nil } // a reload of the same diff keeps its place among the changes
        diff = nil
        ruler?.diff = nil
        textView.linkTextAttributes = [.foregroundColor: Theme.link, .cursor: NSCursor.pointingHand]

        switch document {
        case .text(let text, let prose, _, let headings, let offsets, let source):
            if prose, let source, MarkdownMode.current == .source {
                if let buffer { showBuffer(buffer) } else { showText(source, prose: false, code: true) }
                refreshHeadings()
            } else if !prose, let buffer {
                followsWrapSetting = true
                showBuffer(buffer)
            } else {
                followsWrapSetting = !prose
                showText(text, prose: prose, code: !prose)
                self.headings = headings
                headingOffsets = offsets
            }
            isMarkdown = prose && source != nil
            applyWrap(keepingPlace: false)
        case .diff(let document):
            showDiff(document)
        case .review(let text, _):
            followsWrapSetting = true
            showText(text, prose: false, code: false)
            applyWrap(keepingPlace: false)
        case .pullRequest(let id):
            if let page = pullRequestView?(id) {
                showHosted(page)
            } else {
                showMessage(EmptyState(symbol: "arrow.triangle.pull", title: "This pull request is not in the list any more", detail: "Open it again from the Pull Requests tool window."))
            }
        case .transcript(let path):
            if let page = transcriptView?(path) {
                showHosted(page)
            } else {
                showMessage(EmptyState(symbol: "eye", title: "This session's transcript is gone", detail: "Claude Code deletes transcripts after 30 days."))
            }
        case .merge(let path):
            if let page = mergeView?(path) {
                showHosted(page)
            } else {
                showMessage(EmptyState(symbol: "arrow.triangle.merge", title: "Nothing to merge here", detail: "Open the file from the Commit tool window's Merge conflicts."))
            }
        case .image(let image, _, _):
            showImage(image)
        case .tooLarge(let bytes):
            showMessage(EmptyState(symbol: "doc", title: "This file is too large to show here", detail: StatusText.bytes(bytes), action: openAction))
        case .notText:
            showMessage(EmptyState(symbol: "doc.questionmark", title: "No preview", detail: "This file is not text, so there is nothing to show here.", action: openAction))
        case .missing:
            showMessage(EmptyState(symbol: "trash", title: "This file was deleted", detail: "It is no longer on disk."))
        }
        folding.documentShown(code: isCode && diff == nil && !scrollView.isHidden, buffer: self.buffer, language: self.buffer?.language)

        guard !scrollView.isHidden else { return }
        // An edited file keeps its caret; scrolling to the place it was read at must not move it.
        let select = self.buffer == nil
        if let topLine {
            scroll(toLine: topLine, placement: .top, select: select)
        } else if let keepLine {
            scroll(toLine: keepLine, placement: .top, select: select)
        } else if let keepY {
            scrollTo(y: keepY)
        }
        reportSelection()
    }

    /// The edit buffer whose text is on screen, if any.
    var buffer: EditBuffer? {
        guard let fileBuffer, textView.textStorage === fileBuffer.storage else { return nil }
        return fileBuffer
    }

    /// The headings of a markdown file's Source, from the text as it is now (after edits too).
    func refreshHeadings() {
        guard isCode, case .text(_, true, _, _, _, let source?) = current else { return }
        let raw = (buffer?.storage.string ?? source.string) as NSString
        headings = MarkdownOutline.headings(in: raw as String)
        headingOffsets = headings.map { Self.start(ofLine: $0.line, in: raw) }
    }

    /// Puts a storage into the text view.
    private func use(_ storage: NSTextStorage?, buffer: EditBuffer?) {
        guard let storage else { return }
        if textView.textStorage !== storage {
            if let shared = textView.textStorage, shared.layoutManagers.count > 1, let manager = textView.layoutManager {
                // The other editor group shows this text too: only this view's layout manager moves across
                // (`replaceTextStorage` would take the other group's along).
                shared.removeLayoutManager(manager)
                storage.addLayoutManager(manager)
            } else {
                textView.layoutManager?.replaceTextStorage(storage)
            }
            (scrollView.verticalRulerView as? LineNumberRuler)?.textStorageChanged()
        }
        textView.isEditable = buffer != nil
        codeView.buffer = buffer
    }

    /// Code being edited: the buffer's own storage, caret and undo.
    private func showBuffer(_ buffer: EditBuffer) {
        isProse = false
        isCode = true
        headings = []
        headingOffsets = []
        scrollView.isHidden = false
        imageArea.isHidden = true
        textView.textContainer?.lineFragmentPadding = 0
        updateInsets()
        use(buffer.storage, buffer: buffer)
        let length = buffer.storage.length
        let location = min(buffer.selection.location, length)
        textView.setSelectedRange(NSRange(location: location, length: min(buffer.selection.length, length - location)))
        scrollView.rulersVisible = true
        scrollView.verticalRulerView?.needsDisplay = true
        view.needsLayout = true
    }

    /// Colours that arrived after the code was shown plain: put in place, keeping the scroll and the selection.
    /// Only attributes change, and the place is kept by character, not by height: the layout below the screen is an
    /// estimate, so the same height can be a different line once the text is laid out again.
    func applyColours(_ coloured: NSAttributedString) {
        // An edited file colours itself (`EditBuffer`).
        guard isCode, !isMarkdown, !scrollView.isHidden, buffer == nil, let storage = textView.textStorage,
              storage.length == coloured.length, storage.string == coloured.string
        else { return }
        let top = topCharacter
        let selection = textView.selectedRanges
        storage.beginEditing()
        coloured.enumerateAttributes(in: NSRange(location: 0, length: coloured.length)) { attributes, range, _ in
            storage.setAttributes(attributes, range: range)
        }
        storage.endEditing()
        textView.selectedRanges = selection
        if top > 0 { scroll(toCharacter: top, placement: .top, mark: false, select: false) }
        if let current { self.current = current.coloured(coloured) }
    }

    /// Code lines run on with a horizontal scroller unless View ▸ Word Wrap is on; everything else wraps.
    private func applyWrap(keepingPlace: Bool) {
        guard !scrollView.isHidden else { return }
        let line = keepingPlace && isCode ? topLine : nil
        CodeLayout.setWraps(followsWrapSetting ? CodeLayout.wrapsCode : true, textView: textView, in: scrollView)
        if let line { scroll(toLine: line, placement: .top) }
        sideways.refresh()
    }

    /// Preview | Source for a markdown file: shows the other view at the same heading, and remembers the choice.
    /// `rendered` is the Preview of the edited text, when it has unsaved edits (the reader renders it).
    func setMarkdownMode(_ mode: MarkdownMode, rendered: ReaderDocument? = nil) {
        guard isMarkdown, let current, mode != MarkdownMode.current else { return }
        let atTop = topCharacter
        let heading = MarkdownOutline.path(at: atTop, headings: headings, offsets: headingOffsets).last
        MarkdownMode.current = mode
        if let buffer { buffer.selection = textView.selectedRange() }
        show(rendered ?? current, topLine: 1, buffer: fileBuffer)
        // The same heading by title: after edits its place in the other view is found again.
        if let heading, atTop > 0, let index = headings.firstIndex(where: { $0.title == heading.title }) { scroll(toHeading: index, mark: false) }
    }

    private var openAction: EmptyState.Action {
        EmptyState.Action(title: "Open in Default App") { [weak self] in self?.onOpenExternally?() }
    }

    private func showText(_ text: NSAttributedString, prose: Bool, code: Bool) {
        isProse = prose
        isCode = code
        headings = []
        headingOffsets = []
        scrollView.isHidden = false
        imageArea.isHidden = true
        textView.textContainer?.lineFragmentPadding = 0
        updateInsets()
        use(readOnlyStorage, buffer: nil)
        textView.textStorage?.setAttributedString(text)
        textView.setSelectedRange(NSRange(location: 0, length: 0))
        scrollView.rulersVisible = code
        scrollView.verticalRulerView?.needsDisplay = true
        view.needsLayout = true
    }

    private func showImage(_ image: NSImage) {
        isProse = false
        isCode = false
        current = nil
        headings = []
        headingOffsets = []
        use(readOnlyStorage, buffer: nil)
        textView.textStorage?.setAttributedString(NSAttributedString())
        imageView.image = image
        imageView.setAccessibilityLabel("Image")
        scrollView.isHidden = true
        imageArea.isHidden = false
    }

    private func showMessage(_ state: EmptyState) {
        let host = NSHostingView(rootView: state)
        host.sizingOptions = []
        current = nil
        showHosted(host)
    }

    /// A view of its own in place of the text: a message, or a pull request's details.
    private func showHosted(_ host: NSView) {
        isProse = false
        isCode = false
        headings = []
        headingOffsets = []
        use(readOnlyStorage, buffer: nil)
        textView.textStorage?.setAttributedString(NSAttributedString())
        scrollView.isHidden = true
        imageArea.isHidden = true
        host.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(host)
        NSLayoutConstraint.activate([
            host.topAnchor.constraint(equalTo: view.topAnchor),
            host.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            host.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            host.trailingAnchor.constraint(equalTo: view.trailingAnchor),
        ])
        message = host
    }

    // MARK: Diffs

    private var ruler: LineNumberRuler? { scrollView.verticalRulerView as? LineNumberRuler }

    /// A diff: its rows as text, their numbers in the gutter, the folds as quiet links.
    private func showDiff(_ document: DiffDocument) {
        diff = document
        followsWrapSetting = true
        showText(document.text, prose: false, code: false)
        ruler?.diff = document.layout
        scrollView.rulersVisible = document.layout != nil
        textView.linkTextAttributes = [.foregroundColor: Theme.muted, .cursor: NSCursor.pointingHand]
        updateInsets()
        applyWrap(keepingPlace: false)
    }

    /// The diff again after a fold opened or closed, where the reader was, at the same change.
    private func replaceDiff(_ next: DiffDocument) {
        let change = diffRow.flatMap { diff?.layout?.changeIndex(at: $0) }
        let y = scrollView.contentView.bounds.origin.y
        // The line at the top, by its numbers: rows above it may open or close, so its place in the text moves.
        let top = topLine - 1
        let numbers = diff?.layout?.rows.indices.contains(top) == true ? diff?.layout?.rows[top].numbers : nil
        current = .diff(next)
        diff = next
        textView.textStorage?.setAttributedString(next.text)
        ruler?.diff = next.layout
        diffRow = change.flatMap { next.layout?.changes.indices.contains($0) == true ? next.layout?.changes[$0] : nil }
        if let diffRow {
            scroll(toLine: diffRow + 1, placement: .third, select: false)
        } else if let numbers, numbers.old != nil || numbers.new != nil,
                  let row = next.layout?.rows.firstIndex(where: { $0.numbers.old == numbers.old && $0.numbers.new == numbers.new }) {
            scroll(toLine: row + 1, placement: .top, select: false)
        } else {
            scrollTo(y: y)
        }
        onDiffChanged?()
    }

    /// Opens one fold (a click on it) or all of them.
    func unfold(_ id: Int) {
        guard let diff else { return }
        replaceDiff(diff.unfolding(id))
    }

    func unfoldAll(_ all: Bool) {
        guard let diff, diff.layout != nil else { return }
        replaceDiff(diff.unfoldingAll(all))
    }

    /// Whether there is a change to move to, down (F7) or up (⇧F7).
    func canMoveToChange(forward: Bool) -> Bool {
        guard let layout = diff?.layout else { return false }
        return (forward ? layout.nextChange(after: diffRow) : layout.previousChange(before: diffRow)) != nil
    }

    /// The next or previous change, a third of the way down the view, with the caret on its first line.
    func moveToChange(forward: Bool) {
        guard let layout = diff?.layout,
              let row = forward ? layout.nextChange(after: diffRow) : layout.previousChange(before: diffRow) else { return }
        diffRow = row
        scroll(toLine: row + 1, placement: .third, select: false)
        if let text = textView.textStorage?.string as NSString? { textView.setSelectedRange(NSRange(location: Self.start(ofLine: row + 1, in: text), length: 0)) }
        onDiffChanged?()
    }

    /// "2 of 5 changes" once moved to one; "5 changes" before.
    var diffPosition: String? {
        guard let layout = diff?.layout else { return nil }
        guard let row = diffRow, let index = layout.changeIndex(at: row) else { return layout.changeSummary }
        return "\(index + 1) of \(layout.changeSummary)"
    }

    // MARK: Where we are

    /// The line (as shown, 1-based) at the top of the view.
    var topLine: Int {
        guard !scrollView.isHidden, let text = textView.textStorage?.string as NSString?, text.length > 0 else { return 1 }
        return TextSelection(in: text, location: topCharacter, length: 0).line
    }

    /// The first character at the top of the view.
    var topCharacter: Int {
        guard let manager = textView.layoutManager, let container = textView.textContainer, textView.textStorage?.length ?? 0 > 0 else { return 0 }
        let origin = textView.textContainerOrigin
        let point = NSPoint(x: 0, y: max(0, scrollView.contentView.bounds.minY - origin.y + 1))
        let glyph = manager.glyphIndex(for: point, in: container)
        return manager.characterIndexForGlyph(at: glyph)
    }

    /// The selected lines of code, for "About `path:4-7`".
    var selectedLines: ClosedRange<Int>? {
        guard isCode, let text = textView.textStorage?.string as NSString? else { return nil }
        let range = textView.selectedRange()
        guard range.length > 0 else { return nil }
        let selection = TextSelection(in: text, location: range.location, length: range.length)
        return selection.line...selection.endLine
    }

    /// True while the document's text has keyboard focus.
    var hasFocus: Bool { view.window?.firstResponder === textView }

    // MARK: Scrolling

    enum Placement { case top, third }

    func scroll(toLine line: Int, placement: Placement, mark: Bool = false, select: Bool = true) {
        guard let text = textView.textStorage?.string as NSString? else { return }
        scroll(toCharacter: Self.start(ofLine: line, in: text), placement: placement, mark: mark, select: select)
    }

    func scroll(toHeading index: Int, mark: Bool) {
        guard headingOffsets.indices.contains(index), let offset = headingOffsets[index] else { return }
        scroll(toCharacter: offset, placement: .top, mark: mark)
    }

    /// `select`: in code, put the caret there too.
    func scroll(toCharacter character: Int, placement: Placement, mark: Bool, select: Bool = true) {
        guard let manager = textView.layoutManager, let storage = textView.textStorage, storage.length > 0 else { return }
        let index = min(max(0, character), storage.length - 1)
        // Going to a line inside a fold opens it first, so the scroll is to the line, not to the fold's first line.
        if select || mark { folding.reveal(index) }
        let glyph = manager.glyphIndexForCharacter(at: index)
        manager.ensureLayout(forGlyphRange: NSRange(location: 0, length: glyph + 1))
        let rect = manager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
        var y = rect.minY + textView.textContainerOrigin.y
        if character == 0 { y = 0 }
        if placement == .third { y -= scrollView.contentSize.height / 3 }
        scrollTo(y: y)
        if isCode, select { textView.setSelectedRange(NSRange(location: index, length: 0)) }
        if mark { self.mark((storage.string as NSString).paragraphRange(for: NSRange(location: index, length: 0))) }
    }

    /// Scrolls to a height in the text, kept inside what can be scrolled. The line numbers sit over the left of
    /// the clip view (its left content inset), so the resting x is minus that inset, not zero.
    private func scrollTo(y: CGFloat) {
        let clip = scrollView.contentView
        let wanted = NSRect(origin: NSPoint(x: -clip.contentInsets.left, y: y), size: clip.bounds.size)
        clip.scroll(to: clip.constrainBoundsRect(wanted).origin)
        scrollView.reflectScrolledClipView(clip)
    }

    /// Marks a line for a moment, so the eye finds where a jump landed. It goes without fading.
    private func mark(_ range: NSRange) {
        guard let storage = textView.textStorage else { return }
        storage.addAttribute(.lineBand, value: Theme.selection, range: range)
        markToken += 1
        let token = markToken
        DispatchQueue.main.asyncAfter(deadline: .now() + Motion.lineMark) { [weak self] in
            guard let self, self.markToken == token, let storage = self.textView.textStorage, NSMaxRange(range) <= storage.length else { return }
            storage.removeAttribute(.lineBand, range: range)
        }
    }

    /// UTF-16 offset where a 1-based line starts.
    static func start(ofLine line: Int, in text: NSString) -> Int {
        var index = 0, current = 1
        while current < line, index < text.length {
            let found = text.range(of: "\n", options: .literal, range: NSRange(location: index, length: text.length - index))
            guard found.location != NSNotFound else { break }
            index = found.location + 1
            current += 1
        }
        return min(index, text.length)
    }

    // MARK: Text view

    func textViewDidChangeSelection(_ notification: Notification) {
        reportSelection()
    }

    /// Each edited file has its own undo history; everything else uses the window's.
    func undoManager(for view: NSTextView) -> UndoManager? {
        buffer?.undo ?? view.window?.undoManager
    }

    func textDidChange(_ notification: Notification) {
        buffer?.finishEdit()
        // Unwrapped, a line typed longer than the view widens it, so the scroller reaches its end.
        CodeLayout.widen(textView, in: scrollView, line: textView.selectedRange())
    }

    /// Return keeps the line's indentation; Tab and ⇧Tab indent with the file's own (`IndentStyle`).
    func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if inlineEditCommand(selector) || onCommand?(selector) == true { return true }
        guard let buffer, textView.isEditable else { return false }
        let text = textView.string as NSString
        let selection = textView.selectedRange()
        let lineStart = text.lineRange(for: NSRange(location: selection.location, length: 0)).location
        let beforeCaret = text.substring(with: NSRange(location: lineStart, length: selection.location - lineStart))
        switch selector {
        case #selector(NSResponder.insertNewline(_:)):
            textView.insertText(IndentStyle.newline(beforeCaret: beforeCaret, lineEnding: buffer.format.lineEnding.rawValue), replacementRange: selection)
        case #selector(NSResponder.insertTab(_:)):
            let lines = text.lineRange(for: selection)
            if selection.length > 0, text.substring(with: selection).contains(where: \.isNewline) || selection == lines {
                shiftLines(in: true, buffer.indent)
            } else {
                textView.insertText(buffer.indent.tabInsertion(beforeCaret: beforeCaret), replacementRange: selection)
            }
        case #selector(NSResponder.insertBacktab(_:)):
            shiftLines(in: false, buffer.indent)
        default:
            return false
        }
        textView.scrollRangeToVisible(textView.selectedRange())
        return true
    }

    /// Indents or outdents every line the selection touches by one level, as one undo step, and selects them.
    private func shiftLines(in inward: Bool, _ style: IndentStyle) {
        let text = textView.string as NSString
        let lines = text.lineRange(for: textView.selectedRange())
        var shifted = ""
        text.enumerateSubstrings(in: lines, options: [.byLines, .substringNotRequired]) { _, line, enclosing, _ in
            let content = text.substring(with: line)
            let ending = text.substring(with: NSRange(location: NSMaxRange(line), length: NSMaxRange(enclosing) - NSMaxRange(line)))
            shifted += (inward ? style.indented(content) : style.outdented(content)) + ending
        }
        guard shifted != text.substring(with: lines), textView.shouldChangeText(in: lines, replacementString: shifted) else { return }
        textView.textStorage?.replaceCharacters(in: lines, with: shifted)
        textView.didChangeText()
        let length = (shifted as NSString).length
        let trailing = shifted.hasSuffix("\r\n") ? 2 : shifted.hasSuffix("\n") || shifted.hasSuffix("\r") ? 1 : 0
        textView.setSelectedRange(NSRange(location: lines.location, length: length - trailing))
    }

    private func reportSelection() {
        guard isCode, !scrollView.isHidden, let text = textView.textStorage?.string as NSString? else {
            onSelection?(nil)
            return
        }
        let range = textView.selectedRange()
        // The gutter's line index, when current, makes this a binary search rather than a count from the top.
        if let lines = (scrollView.verticalRulerView as? LineNumberRuler)?.currentLines {
            onSelection?(TextSelection(in: text, lines: lines, location: range.location, length: range.length))
        } else {
            onSelection?(TextSelection(in: text, location: range.location, length: range.length))
        }
    }

    func textView(_ textView: NSTextView, clickedOnLink link: Any, at charIndex: Int) -> Bool {
        let url = (link as? URL) ?? (link as? String).flatMap { URL(string: $0) }
        guard let url else { return false }
        if let fold = DiffDocument.fold(from: url) {
            unfold(fold)
            return true
        }
        // Copy on a code block's caption: the code rides on the link's own text.
        if TranscriptLink(url) == .copy {
            guard let storage = textView.textStorage, charIndex < storage.length,
                  let code = storage.attribute(.transcriptCopy, at: charIndex, effectiveRange: nil) as? String
            else { return true }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(code, forType: .string)
            return true
        }
        return onLink?(url) ?? false
    }

    // MARK: Review and changes

    func textView(_ view: NSTextView, menu: NSMenu, for event: NSEvent, at charIndex: Int) -> NSMenu? {
        onMenu?(menu) ?? menu
    }

    /// The diff lines of the review that the selection covers (the caret's line when nothing is selected).
    var selectedReviewLines: [ReviewLine] {
        guard let storage = textView.textStorage, storage.length > 0 else { return [] }
        var range = textView.selectedRange()
        if range.length == 0 { range = (storage.string as NSString).paragraphRange(for: NSRange(location: min(range.location, storage.length - 1), length: 0)) }
        var lines: [ReviewLine] = []
        storage.enumerateAttribute(.reviewLine, in: range) { value, _, _ in
            if let line = value as? ReviewLine, !lines.contains(where: { $0 === line }) { lines.append(line) }
        }
        return lines
    }

    /// Selects the review line for `path:number`, as a selection by hand would (for launch actions).
    func selectReviewLine(path: String, number: Int) -> Bool {
        guard let storage = textView.textStorage else { return false }
        // The line as it is now, else the removed line with that old number.
        var found: NSRange?
        storage.enumerateAttribute(.reviewLine, in: NSRange(location: 0, length: storage.length)) { value, range, stop in
            guard let line = value as? ReviewLine, line.path == path, line.number == number else { return }
            found = range
            if !line.oldSide { stop.pointee = true }
        }
        guard let found else { return false }
        textView.setSelectedRange(found)
        textView.scrollRangeToVisible(found)
        return true
    }

    /// The changed lines of the file in front, drawn in the gutter; nil clears them.
    func setGutterMarks(_ marks: GutterMarks?) {
        (scrollView.verticalRulerView as? LineNumberRuler)?.marks = marks
    }
}
