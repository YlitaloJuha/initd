import AppKit

/// What the reader shows for one tab. Reading, decoding, colouring and rendering markdown all happen off the main
/// thread.
enum ReaderDocument {
    /// Code or rendered markdown. `headings` and `offsets` are empty for code. `source` is a markdown file's own
    /// text, coloured, for the Source view; nil for code.
    case text(NSAttributedString, prose: Bool, lines: Int, headings: [MarkdownHeading], offsets: [Int?], source: NSAttributedString?)
    case diff(NSAttributedString)
    /// The turn review (`ReviewDocument`), with what it was built from.
    case review(NSAttributedString, ReviewModel)
    case image(NSImage, pixels: NSSize, bytes: Int)
    case tooLarge(bytes: Int)
    case notText
    case missing

    /// Larger text files are not shown: reading and colouring them would take seconds.
    static let maxBytes = 1_500_000
    /// Images are decoded whole, so the limit is higher but still there.
    static let maxImageBytes = 40_000_000

    /// "412 lines", "1280 × 800 · 240 KB": what the breadcrumb says about the document.
    var summary: String? {
        switch self {
        case .text(_, _, let lines, _, _, _): return StatusText.lines(lines)
        case .image(_, let pixels, let bytes): return StatusText.image(width: Int(pixels.width), height: Int(pixels.height), bytes: bytes)
        case .tooLarge(let bytes): return StatusText.bytes(bytes)
        case .review(_, let model): return model.summary
        case .diff, .notText, .missing: return nil
        }
    }

    var isMissing: Bool {
        if case .missing = self { return true }
        return false
    }

    var isCode: Bool {
        if case .text(_, let prose, _, _, _, _) = self { return !prose }
        return false
    }

    /// The same code document with its colours on (see `Loaded.colours`).
    func coloured(_ text: NSAttributedString) -> ReaderDocument {
        guard case .text(_, false, let lines, _, _, _) = self else { return self }
        return .text(text, prose: false, lines: lines, headings: [], offsets: [], source: nil)
    }

    // MARK: Loading

    /// A loaded document. Code whose colours were not ready in time comes plain, with `colours` still working: put
    /// its result into the view when it arrives (`FileViewController.applyColours`).
    struct Loaded {
        let document: ReaderDocument
        var colours: Task<NSAttributedString?, Never>?
    }

    /// How long a load waits for colours before showing plain text. Short enough not to feel like a pause; long
    /// enough that ordinary files arrive coloured, without a flash of plain text.
    private static let colourWait: UInt64 = 150_000_000

    @MainActor
    static func load(_ tab: ReaderTab, root: URL?) async -> Loaded {
        switch tab.kind {
        case .review:
            // The reader loads reviews itself: it holds the turn and the scope (`ReaderViewController.loadDocument`).
            return Loaded(document: .missing)
        case .diff:
            return Loaded(document: await diff(tab.path, root: root))
        case .compare:
            return Loaded(document: await compare(tab, root: root))
        case .file:
            let url = URL(fileURLWithPath: tab.path)
            let attributes = codeAttributes
            let style = ReaderMarkdownStyle.current
            let read = await Task.detached(priority: .userInitiated) { Unchecked(readFile(url, attributes: attributes, style: style, root: root)) }.value.value
            switch read {
            case .code(let text, let plain, let lines):
                let name = url.lastPathComponent
                let done = ReaderDocument.text(plain, prose: false, lines: lines, headings: [], offsets: [], source: nil)
                guard Highlighter.language(fileName: name, text: text) != nil else { return Loaded(document: done) }
                let colouring = Task { await Highlighter.highlighted(text, fileName: name, attributes: attributes) }
                if let coloured = await first(colouring, within: colourWait) { return Loaded(document: done.coloured(coloured)) }
                return Loaded(document: done, colours: colouring)
            case .done(let document):
                return Loaded(document: document)
            }
        }
    }

    /// The task's result if it arrives within `nanoseconds`; else nil, and the task carries on.
    private static func first(_ task: Task<NSAttributedString?, Never>, within nanoseconds: UInt64) async -> NSAttributedString? {
        await withTaskGroup(of: Unchecked<NSAttributedString?>.self) { group in
            group.addTask { Unchecked(await task.value) }
            group.addTask {
                try? await Task.sleep(nanoseconds: nanoseconds)
                return Unchecked(nil)
            }
            let winner = await group.next()?.value
            group.cancelAll()
            return winner
        }
    }

    private enum Read {
        /// Code: its text, and the same text plain in the code font.
        case code(String, NSAttributedString, lines: Int)
        case done(ReaderDocument)
    }

    /// Runs off the main thread.
    private static func readFile(_ url: URL, attributes: [NSAttributedString.Key: Any], style: ReaderMarkdownStyle, root: URL?) -> Read {
        guard let values = try? url.resourceValues(forKeys: [.fileSizeKey, .isDirectoryKey]), values.isDirectory != true else { return .done(.missing) }
        let bytes = values.fileSize ?? 0
        let kind = DocumentKind.of(url.lastPathComponent)
        if kind == .image {
            guard bytes <= maxImageBytes else { return .done(.tooLarge(bytes: bytes)) }
            guard let image = NSImage(contentsOf: url) else { return .done(.notText) }
            let rep = image.representations.first
            let pixels = rep.map { NSSize(width: $0.pixelsWide, height: $0.pixelsHigh) } ?? image.size
            return .done(.image(image, pixels: pixels.width > 0 ? pixels : image.size, bytes: bytes))
        }
        guard bytes <= maxBytes else { return .done(.tooLarge(bytes: bytes)) }
        guard let data = try? Data(contentsOf: url) else { return .done(.missing) }
        guard let text = String(data: data, encoding: .utf8), !data.contains(0) else { return .done(.notText) }
        if kind == .markdown { return .done(renderMarkdown(text, file: url, attributes: attributes, style: style, root: root)) }
        return .code(text, NSAttributedString(string: text, attributes: attributes), lines: lineCount(text))
    }

    /// A markdown file's text, rendered for the Preview and coloured for the Source. Runs off the main thread.
    private static func renderMarkdown(_ text: String, file url: URL, attributes: [NSAttributedString.Key: Any], style: ReaderMarkdownStyle, root: URL?) -> ReaderDocument {
        let rendered = NSMutableAttributedString(attributedString: ReaderMarkdown.render(text, style: style, folder: url.deletingLastPathComponent()))
        if let root { ChatStyle.linkCodeSpans(rendered, root: root) }
        let headings = MarkdownOutline.headings(in: text)
        let source = NSMutableAttributedString(string: text, attributes: attributes)
        Highlighter.apply(Tokenizer.tokens(in: source.mutableString, language: .markdown), to: source)
        return .text(rendered, prose: true, lines: lineCount(text), headings: headings, offsets: MarkdownOutline.locate(headings, in: rendered.string), source: source)
    }

    /// The Preview of a markdown file's text as edited, before it is saved.
    @MainActor
    static func markdown(_ text: String, file url: URL, root: URL?) async -> ReaderDocument {
        let attributes = codeAttributes
        let style = ReaderMarkdownStyle.current
        return await Task.detached(priority: .userInitiated) {
            Unchecked(renderMarkdown(text, file: url, attributes: attributes, style: style, root: root))
        }.value.value
    }

    /// Lines in the file as an editor counts them: a final newline does not start another line.
    private static func lineCount(_ text: String) -> Int {
        text.isEmpty ? 0 : text.components(separatedBy: "\n").count - (text.hasSuffix("\n") ? 1 : 0)
    }

    /// Code in the user's code font, on a fixed line height, with tab stops four spaces apart.
    @MainActor
    static var codeAttributes: [NSAttributedString.Key: Any] {
        let font = Theme.codeFont()
        var attributes = Theme.attributes(TextStyle.code, font: font)
        let paragraph = (attributes[.paragraphStyle] as? NSParagraphStyle)?.mutableCopy() as? NSMutableParagraphStyle ?? NSMutableParagraphStyle()
        let tab = (" " as NSString).size(withAttributes: [.font: font]).width * 4
        paragraph.tabStops = []
        paragraph.defaultTabInterval = tab
        attributes[.paragraphStyle] = paragraph
        return attributes
    }

    // MARK: Diffs

    /// What changed in one file since the last commit, as a unified diff with full-width bands.
    @MainActor
    private static func diff(_ path: String, root: URL?) async -> ReaderDocument {
        let folder = root ?? URL(fileURLWithPath: path).deletingLastPathComponent()
        let relative = ReaderPaths.relative(path, to: ReaderPaths.normal(folder.path)) ?? (path as NSString).lastPathComponent
        var result = await Shell.run("git", ["diff", "HEAD", "--", relative], in: folder)
        if result.output.isEmpty { // untracked: the whole file is new
            result = await Shell.run("git", ["diff", "--no-index", "--", "/dev/null", relative], in: folder)
        }
        return .diff(render(diff: result.output))
    }

    /// One file as a pull request changes it: `git diff base...head`, between the commits the tab names.
    @MainActor
    private static func compare(_ tab: ReaderTab, root: URL?) async -> ReaderDocument {
        guard let compare = tab.compare, let root else {
            return .diff(note("Open this file again from the Pull Requests tool window to see its changes."))
        }
        let relative = ReaderPaths.relative(tab.path, to: ReaderPaths.normal(root.path)) ?? tab.name
        let result = await Shell.run("git", PRGit.diff(base: compare.base, head: compare.head, path: relative), in: root)
        guard result.ok else { return .diff(note("git couldn't show this pull request's changes: \(result.error.trimmingCharacters(in: .whitespacesAndNewlines))")) }
        return .diff(render(diff: result.output, empty: "No changes to this file in the pull request."))
    }

    @MainActor
    private static func note(_ text: String) -> NSAttributedString {
        NSAttributedString(string: text, attributes: Theme.attributes(TextStyle.body, color: Theme.muted))
    }

    @MainActor
    private static func render(diff: String, empty: String = "No changes since the last commit.") -> NSAttributedString {
        let out = NSMutableAttributedString()
        let code = codeAttributes
        var inHunk = false
        for line in diff.components(separatedBy: "\n") {
            var attributes = code
            if line.hasPrefix("@@") {
                inHunk = true
                attributes[.foregroundColor] = Theme.muted
            } else if !inHunk {
                continue // file headers: the tab and breadcrumb already say which file this is
            } else if line.hasPrefix("+") {
                attributes[.foregroundColor] = Theme.added
                attributes[.lineBand] = Theme.added.withAlphaComponent(DiffBand.alpha)
            } else if line.hasPrefix("-") {
                attributes[.foregroundColor] = Theme.removed
                attributes[.lineBand] = Theme.removed.withAlphaComponent(DiffBand.alpha)
            }
            out.append(NSAttributedString(string: line + "\n", attributes: attributes))
        }
        if out.length == 0 { return note(empty) }
        return out
    }
}

/// How strongly an added or removed line is tinted.
private enum DiffBand {
    static let alpha: CGFloat = 0.13
}
