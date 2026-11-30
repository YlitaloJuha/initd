import AppKit
import Combine
import SwiftUI

/// Another app's session, read-only, as a tab in the editor: its transcript drawn by the conversation's own
/// renderer (`TranscriptRenderer`), with a quiet bar saying where it is open and that initd only watches it.
/// The file is read on a queue of its own and followed as it grows (a file watcher, at most every two seconds);
/// nothing here ever writes to it or to the session.
final class ObservedTranscriptView: NSView, NSTextViewDelegate {
    /// Huge transcripts are read from this far before their end; the start is left out, and a note says so.
    static let maxInitialBytes = 6_000_000
    /// At most this many entries at first, the latest.
    static let maxInitialEntries = 400
    /// The least time between two reads while the file grows.
    static let followInterval: TimeInterval = 2

    private let path: String
    private let root: URL?
    private weak var controller: MainWindowController?
    private let textView: NSTextView
    private let scrollView = NSScrollView()
    private let bar: NSHostingView<ObservedTranscriptBar>

    private let queue = DispatchQueue(label: "initd.observed-transcript", qos: .userInitiated)
    // On `queue`: the parser, how far the file has been read, and the watcher.
    private var parser = ObservedTranscript()
    private var offset: UInt64 = 0
    private var watcher: DispatchSourceFileSystemObject?
    private var readPending = false
    private var lastRead = Date.distantPast

    // On the main thread: what is shown, and where each entry is in the text.
    private var entries: [TranscriptEntry] = []
    /// The first entry shown is this one of the parser's (the rest were left out of a long transcript).
    private var first = 0
    private var ranges: [NSRange] = []
    private var expanded: Set<Int> = []
    private var openSteps: Set<String> = []
    private var cut = false
    private var following: AnyCancellable?

    init(path: String, model: ObservedSessionsModel, root: URL?, controller: MainWindowController?) {
        let session = model.session(forTranscript: path)
        self.path = path
        self.root = root
        self.controller = controller
        let storage = NSTextStorage()
        let layout = BlockLayoutManager() // prompt and code fills, as in the conversation
        layout.allowsNonContiguousLayout = true
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 100, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        container.lineFragmentPadding = 0
        layout.addTextContainer(container)
        textView = NSTextView(frame: .zero, textContainer: container)
        bar = NSHostingView(rootView: ObservedTranscriptBar(session: session))
        super.init(frame: .zero)

        textView.isEditable = false
        textView.isSelectable = true
        textView.isRichText = true
        textView.drawsBackground = true
        textView.backgroundColor = Theme.background
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = false
        textView.autoresizingMask = [.width]
        textView.minSize = NSSize(width: 0, height: 0)
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        Theme.style(textView)
        textView.linkTextAttributes = [.cursor: NSCursor.pointingHand] // links keep the colours the renderer gave them
        textView.delegate = self
        textView.setAccessibilityLabel("Transcript, read-only")

        scrollView.documentView = textView
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.drawsBackground = true
        scrollView.backgroundColor = Theme.background
        scrollView.borderType = .noBorder

        bar.sizingOptions = []
        for view in [bar, scrollView] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            bar.topAnchor.constraint(equalTo: topAnchor),
            bar.leadingAnchor.constraint(equalTo: leadingAnchor),
            bar.trailingAnchor.constraint(equalTo: trailingAnchor),
            bar.heightAnchor.constraint(equalToConstant: Metric.toolHeader),
            scrollView.topAnchor.constraint(equalTo: bar.bottomAnchor),
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        // The bar follows the session as the Agent Sessions tool window sees it: working, quiet, or ended.
        following = model.$sessions.receive(on: DispatchQueue.main).sink { [weak self] sessions in
            guard let self else { return }
            let now = sessions.first { $0.transcript == path }
            if now != self.bar.rootView.session { self.bar.rootView = ObservedTranscriptBar(session: now) }
        }
        load()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    deinit {
        let watcher = self.watcher
        queue.async { watcher?.cancel() }
    }

    override func layout() {
        super.layout()
        let width = scrollView.contentSize.width
        let inset = NSSize(width: TranscriptColumn.inset(for: width), height: Space.l)
        if textView.textContainerInset != inset { textView.textContainerInset = inset }
    }

    // MARK: Reading (on `queue`)

    private func load() {
        queue.async { [weak self] in
            guard let self, let handle = FileHandle(forReadingAtPath: self.path) else { return }
            defer { try? handle.close() }
            let size = (try? handle.seekToEnd()) ?? 0
            let start = size > UInt64(Self.maxInitialBytes) ? size - UInt64(Self.maxInitialBytes) : 0
            try? handle.seek(toOffset: start)
            let data = (try? handle.readToEnd()) ?? Data()
            self.parser.feed(data, fromMiddle: start > 0)
            self.offset = start + UInt64(data.count)
            self.lastRead = Date()
            let entries = self.parser.entries
            let first = max(0, entries.count - Self.maxInitialEntries)
            let cut = start > 0 || first > 0
            DispatchQueue.main.async {
                self.first = first
                self.cut = cut
                self.show(Array(entries[first...]), scrollToEnd: true)
            }
            self.watch()
        }
    }

    private func watch() {
        let descriptor = open(path, O_EVTONLY)
        guard descriptor >= 0 else { return }
        let source = DispatchSource.makeFileSystemObjectSource(fileDescriptor: descriptor, eventMask: [.extend, .write], queue: queue)
        source.setEventHandler { [weak self] in self?.grew() }
        source.setCancelHandler { close(descriptor) }
        source.resume()
        watcher = source
    }

    /// The file grew: read what was added, at most every `followInterval` seconds.
    private func grew() {
        guard !readPending else { return }
        readPending = true
        let wait = max(0, Self.followInterval - Date().timeIntervalSince(lastRead))
        queue.asyncAfter(deadline: .now() + wait) { [weak self] in
            guard let self else { return }
            self.readPending = false
            self.lastRead = Date()
            guard let handle = FileHandle(forReadingAtPath: self.path) else { return }
            defer { try? handle.close() }
            try? handle.seek(toOffset: self.offset)
            let data = (try? handle.readToEnd()) ?? Data()
            guard !data.isEmpty else { return }
            self.offset += UInt64(data.count)
            self.parser.feed(data)
            let entries = self.parser.entries
            DispatchQueue.main.async {
                guard entries.count > self.first else { return }
                self.show(Array(entries[self.first...]), scrollToEnd: false)
            }
        }
    }

    // MARK: Showing (main thread)

    /// Shows `fresh`, drawing again only from the first entry that changed.
    private func show(_ fresh: [TranscriptEntry], scrollToEnd: Bool) {
        guard let storage = textView.textStorage else { return }
        let pinned = scrollToEnd || isAtEnd
        var from = 0
        while from < min(fresh.count, entries.count), fresh[from] == entries[from] { from += 1 }
        guard from < fresh.count || fresh.count != entries.count else { return }
        let start = from < ranges.count ? ranges[from].location : storage.length
        let rendered = NSMutableAttributedString()
        var newRanges = Array(ranges.prefix(from))
        var location = start
        for index in from..<fresh.count {
            let text = render(fresh[index], at: index, previous: index > 0 ? fresh[index - 1].kind : nil)
            newRanges.append(NSRange(location: location, length: text.length))
            location += text.length
            rendered.append(text)
        }
        if cut && from == 0 {
            let note = TranscriptRenderer.render(.note(kind: .info, text: "Earlier messages are left out; this shows the latest of a long session."),
                                                 index: -1, previous: nil, context: .init(root: root))
            rendered.insert(note, at: 0)
            newRanges = newRanges.map { NSRange(location: $0.location + note.length, length: $0.length) }
        }
        storage.beginEditing()
        storage.replaceCharacters(in: NSRange(location: start, length: storage.length - start), with: rendered)
        storage.endEditing()
        entries = fresh
        ranges = newRanges
        if pinned { textView.scrollToEndOfDocument(nil) }
    }

    private func render(_ entry: TranscriptEntry, at index: Int, previous: TranscriptEntry.Kind?) -> NSAttributedString {
        let context = TranscriptRenderer.Context(root: root, expanded: expanded, openSteps: openSteps)
        return TranscriptRenderer.render(entry, index: index, previous: previous, context: context)
    }

    /// Draws one entry again in place (a steps line opened or closed).
    private func redraw(_ index: Int) {
        guard entries.indices.contains(index), ranges.indices.contains(index), let storage = textView.textStorage else { return }
        let text = render(entries[index], at: index, previous: index > 0 ? entries[index - 1].kind : nil)
        let old = ranges[index]
        storage.replaceCharacters(in: old, with: text)
        let delta = text.length - old.length
        ranges[index].length = text.length
        for later in (index + 1)..<ranges.count { ranges[later].location += delta }
    }

    private var isAtEnd: Bool {
        let clip = scrollView.contentView
        return clip.bounds.maxY >= textView.frame.height - 40
    }

    // MARK: Links

    func textView(_ textView: NSTextView, clickedOnLink link: Any, at charIndex: Int) -> Bool {
        guard let url = link as? URL ?? (link as? String).flatMap(URL.init(string:)) else { return false }
        if let action = TranscriptLink(url) {
            switch action {
            case .steps(let index):
                if expanded.remove(index) == nil { expanded.insert(index) }
                redraw(index)
            case .step(let index, let position):
                let key = "\(index)/\(position)"
                if openSteps.remove(key) == nil { openSteps.insert(key) }
                redraw(index)
            case .copy:
                if let storage = textView.textStorage, charIndex < storage.length,
                   let code = storage.attribute(.transcriptCopy, at: charIndex, effectiveRange: nil) as? String {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(code, forType: .string)
                }
            default:
                break // reviews, undo and questions belong to initd's own sessions
            }
            return true
        }
        if url.isFileURL {
            controller?.openInReader(.file, path: url.path, keep: false)
            return true
        }
        NSWorkspace.shared.open(url)
        return true
    }
}

/// The bar over an observed session's transcript: where it is open, where it works and that initd only watches it.
struct ObservedTranscriptBar: View {
    let session: ObservedSession?

    var body: some View {
        HStack(spacing: Space.s) {
            Icon(session?.origin.symbol ?? "eye").foregroundStyle(Color.themeMuted).accessibilityHidden(true)
            Text(words).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(1).truncationMode(.tail)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Space.l)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.themeBackground)
        .accessibilityElement(children: .combine)
        .tip(session.map { TipText.observedSession($0) } ?? TipDetail("Read-only"))
    }

    private var words: String {
        guard let session else { return "Read-only: this session is not open now" }
        var parts = [session.origin.title + ", read-only"]
        if let place = ObservedSessions.place(session) { parts.append(place) }
        parts.append(session.working ? "working" : SessionTree.age(session.lastActivity))
        return parts.joined(separator: " · ")
    }
}
