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
/// The tab strip and the breadcrumb above it belong to `ReaderViewController`; this view only shows and scrolls.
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

    private let scrollView = NSTextView.scrollableTextView()
    private var textView: NSTextView { scrollView.documentView as! NSTextView }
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

        textView.textContainer?.replaceLayoutManager(BlockLayoutManager()) // full-width diff bands, markdown blocks and rules
        textView.layoutManager?.allowsNonContiguousLayout = true
        textView.isEditable = false
        textView.isSelectable = true
        textView.isRichText = true
        textView.usesFindBar = true
        textView.isIncrementalSearchingEnabled = true
        textView.drawsBackground = true
        textView.backgroundColor = Theme.background
        textView.delegate = self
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
        scrollView.verticalRulerView = ruler
        scrollView.hasVerticalRuler = true
        scrollView.rulersVisible = false
        scrollView.clipsToBounds = true
        scrollView.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: scrollView.contentView, queue: .main) { [weak self] _ in
            guard let self else { return }
            self.scrollView.verticalRulerView?.needsDisplay = true
            self.onScroll?()
        }
        // New text, or the same text wrapping differently: the numbers must follow.
        textView.postsFrameChangedNotifications = true
        NotificationCenter.default.addObserver(forName: NSView.frameDidChangeNotification, object: textView, queue: .main) { [weak self] _ in
            self?.scrollView.verticalRulerView?.needsDisplay = true
        }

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
    }

    private func updateInsets() {
        let width: CGFloat
        if isProse {
            width = max(Space.x3, floor((scrollView.contentSize.width - Metric.readingWidth) / 2))
        } else if isCode {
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
    func show(_ document: ReaderDocument, topLine: Int?) {
        loadViewIfNeeded()
        let keepY = topLine == nil ? scrollView.contentView.bounds.origin.y : nil
        let keepLine = topLine == nil && isCode ? self.topLine : nil
        message?.removeFromSuperview()
        message = nil
        markToken += 1
        current = document
        setGutterMarks(nil) // the reader works them out again for the new text
        isMarkdown = false
        followsWrapSetting = false

        switch document {
        case .text(let text, let prose, _, let headings, let offsets, let source):
            if prose, let source, MarkdownMode.current == .source {
                showText(source, prose: false, code: true)
                self.headings = headings
                let raw = source.string as NSString
                headingOffsets = headings.map { Self.start(ofLine: $0.line, in: raw) }
            } else {
                followsWrapSetting = !prose
                showText(text, prose: prose, code: !prose)
                self.headings = headings
                headingOffsets = offsets
            }
            isMarkdown = prose && source != nil
            applyWrap(keepingPlace: false)
        case .diff(let text), .review(let text, _):
            followsWrapSetting = true
            showText(text, prose: false, code: false)
            applyWrap(keepingPlace: false)
        case .image(let image, _, _):
            showImage(image)
        case .tooLarge(let bytes):
            showMessage(EmptyState(symbol: "doc", title: "This file is too large to show here", detail: StatusText.bytes(bytes), action: openAction))
        case .notText:
            showMessage(EmptyState(symbol: "doc.questionmark", title: "No preview", detail: "This file is not text, so there is nothing to show here.", action: openAction))
        case .missing:
            showMessage(EmptyState(symbol: "trash", title: "This file was deleted", detail: "It is no longer on disk."))
        }

        guard !scrollView.isHidden else { return }
        if let topLine {
            scroll(toLine: topLine, placement: .top)
        } else if let keepLine {
            scroll(toLine: keepLine, placement: .top)
        } else if let keepY {
            scrollTo(y: keepY)
        }
        reportSelection()
    }

    /// Colours that arrived after the code was shown plain: put in place, keeping the scroll and the selection.
    /// Only attributes change, and the place is kept by character, not by height: the layout below the screen is an
    /// estimate, so the same height can be a different line once the text is laid out again.
    func applyColours(_ coloured: NSAttributedString) {
        guard isCode, !isMarkdown, !scrollView.isHidden, let storage = textView.textStorage,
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
    }

    /// Preview | Source for a markdown file: shows the other view at the same heading, and remembers the choice.
    func setMarkdownMode(_ mode: MarkdownMode) {
        guard isMarkdown, let current, mode != MarkdownMode.current else { return }
        let atTop = topCharacter
        let heading = MarkdownOutline.path(at: atTop, headings: headings, offsets: headingOffsets).last.flatMap { headings.firstIndex(of: $0) }
        MarkdownMode.current = mode
        show(current, topLine: 1)
        if let heading, atTop > 0 { scroll(toHeading: heading, mark: false) }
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
        textView.textStorage?.setAttributedString(NSAttributedString())
        imageView.image = image
        imageView.setAccessibilityLabel("Image")
        scrollView.isHidden = true
        imageArea.isHidden = false
    }

    private func showMessage(_ state: EmptyState) {
        isProse = false
        isCode = false
        current = nil
        headings = []
        headingOffsets = []
        textView.textStorage?.setAttributedString(NSAttributedString())
        scrollView.isHidden = true
        imageArea.isHidden = true
        let host = NSHostingView(rootView: state)
        host.sizingOptions = []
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

    func scroll(toLine line: Int, placement: Placement, mark: Bool = false) {
        guard let text = textView.textStorage?.string as NSString? else { return }
        scroll(toCharacter: Self.start(ofLine: line, in: text), placement: placement, mark: mark)
    }

    func scroll(toHeading index: Int, mark: Bool) {
        guard headingOffsets.indices.contains(index), let offset = headingOffsets[index] else { return }
        scroll(toCharacter: offset, placement: .top, mark: mark)
    }

    /// `select`: in code, put the caret there too.
    func scroll(toCharacter character: Int, placement: Placement, mark: Bool, select: Bool = true) {
        guard let manager = textView.layoutManager, let storage = textView.textStorage, storage.length > 0 else { return }
        let index = min(max(0, character), storage.length - 1)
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

    private func reportSelection() {
        guard isCode, !scrollView.isHidden, let text = textView.textStorage?.string as NSString? else {
            onSelection?(nil)
            return
        }
        let range = textView.selectedRange()
        onSelection?(TextSelection(in: text, location: range.location, length: range.length))
    }

    func textView(_ textView: NSTextView, clickedOnLink link: Any, at charIndex: Int) -> Bool {
        let url = (link as? URL) ?? (link as? String).flatMap { URL(string: $0) }
        guard let url else { return false }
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
