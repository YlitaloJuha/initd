import AppKit

/// What the reader shows for one tab. Reading, decoding and colouring happen off the main thread; only markdown
/// is rendered on it, because the renderer uses the shared font manager.
enum ReaderDocument {
    /// Code or rendered markdown. `headings` and `offsets` are empty for code.
    case text(NSAttributedString, prose: Bool, lines: Int, headings: [MarkdownHeading], offsets: [Int?])
    case diff(NSAttributedString)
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
        case .text(_, _, let lines, _, _): return StatusText.lines(lines)
        case .image(_, let pixels, let bytes): return StatusText.image(width: Int(pixels.width), height: Int(pixels.height), bytes: bytes)
        case .tooLarge(let bytes): return StatusText.bytes(bytes)
        case .diff, .notText, .missing: return nil
        }
    }

    var isMissing: Bool {
        if case .missing = self { return true }
        return false
    }

    // MARK: Loading

    @MainActor
    static func load(_ tab: ReaderTab, root: URL?) async -> ReaderDocument {
        switch tab.kind {
        case .diff:
            return await diff(tab.path, root: root)
        case .file:
            let url = URL(fileURLWithPath: tab.path)
            let attributes = codeAttributes
            let read = await Task.detached(priority: .userInitiated) { readFile(url, attributes: attributes) }.value
            switch read {
            case .markdown(let source):
                let rendered = ChatStyle.markdown(source)
                let headings = MarkdownOutline.headings(in: source)
                return .text(rendered, prose: true, lines: lineCount(source), headings: headings, offsets: MarkdownOutline.locate(headings, in: rendered.string))
            case .done(let document):
                return document
            }
        }
    }

    private enum Read {
        case markdown(String)
        case done(ReaderDocument)
    }

    /// Runs off the main thread.
    private static func readFile(_ url: URL, attributes: [NSAttributedString.Key: Any]) -> Read {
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
        if kind == .markdown { return .markdown(text) }
        let code = NSMutableAttributedString(string: text, attributes: attributes)
        Highlighter.highlight(code, fileName: url.lastPathComponent)
        return .done(.text(code, prose: false, lines: lineCount(text), headings: [], offsets: []))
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

    @MainActor
    private static func render(diff: String) -> NSAttributedString {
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
        if out.length == 0 { return NSAttributedString(string: "No changes since the last commit.", attributes: Theme.attributes(TextStyle.body, color: Theme.muted)) }
        return out
    }
}

/// How strongly an added or removed line is tinted.
private enum DiffBand {
    static let alpha: CGFloat = 0.13
}
