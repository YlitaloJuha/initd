import AppKit

extension NSAttributedString.Key {
    /// What a piece of text appended with a `ChatStyle` stands for in the transcript ("prompt", "note", …), so code
    /// that appends styled text still adds the right kind of entry.
    static let transcriptKind = NSAttributedString.Key("initd.transcriptKind")
    /// The markdown source of text made by `ChatStyle.markdown`.
    static let transcriptSource = NSAttributedString.Key("initd.transcriptSource")
    /// An `Int`: which transcript entry this text renders. Every character of an entry carries it.
    static let transcriptEntry = NSAttributedString.Key("initd.transcriptEntry")
    /// A `String`: the code a code block's Copy action puts on the pasteboard.
    static let transcriptCopy = NSAttributedString.Key("initd.transcriptCopy")
}

/// Text styles for the conversation, and the markdown renderer for Claude's replies.
///
/// Replies use the reader's block parser and inline renderer (`MarkdownBlocks`, `ReaderMarkdown`) with the chat's
/// own sizes, so there is one way markdown is read in the app. Code blocks get a Copy action, and paths that exist
/// in the repo become links that open in the reader.
enum ChatStyle {
    /// The reading face for replies: the system font, or the system serif when the user prefers it.
    static var readingSpec: TextSpec {
        UserDefaults.standard.bool(forKey: Settings.serifReplies) ? TextStyle.readingSerif : TextStyle.reading
    }

    static var readingFont: NSFont {
        let system = Theme.font(readingSpec)
        guard UserDefaults.standard.bool(forKey: Settings.serifReplies),
              let serif = system.fontDescriptor.withDesign(.serif), let font = NSFont(descriptor: serif, size: readingSpec.size)
        else { return system }
        return font
    }

    /// Code: the chosen fixed-width family, or the system monospaced font.
    static var codeFont: NSFont { Theme.codeFont() }

    static var reading: [NSAttributedString.Key: Any] {
        Theme.attributes(readingSpec, font: readingFont)
    }

    // Attributes for text appended from elsewhere in the app; the transcript turns each into its kind of entry.

    static var prompt: [NSAttributedString.Key: Any] { tagged(Theme.attributes(TextStyle.prompt, color: Theme.strong), "prompt") }
    static var body: [NSAttributedString.Key: Any] { tagged(reading, "reply") }
    static var step: [NSAttributedString.Key: Any] { tagged(Theme.attributes(TextStyle.mono, color: Theme.muted), "output") }
    static var note: [NSAttributedString.Key: Any] { tagged(Theme.attributes(TextStyle.callout, color: Theme.muted), "note") }
    static var error: [NSAttributedString.Key: Any] { tagged(Theme.attributes(readingSpec, color: Theme.removed, font: readingFont), "error") }

    private static func tagged(_ attributes: [NSAttributedString.Key: Any], _ kind: String) -> [NSAttributedString.Key: Any] {
        var attributes = attributes
        attributes[.transcriptKind] = kind
        return attributes
    }

    /// Markdown appended from elsewhere (a plan): rendered, and tagged with its source so the transcript keeps it.
    @MainActor
    static func markdown(_ raw: String) -> NSAttributedString {
        let out = NSMutableAttributedString(attributedString: render(raw, root: nil))
        if out.length == 0 { out.append(NSAttributedString(string: " ", attributes: reading)) }
        out.addAttributes([.transcriptKind: "markdown", .transcriptSource: raw], range: NSRange(location: 0, length: out.length))
        return out
    }

    // MARK: Rendering

    /// Fence info given to code blocks that name no language, so every block has a caption line for its Copy action.
    private static let plainFence = "initd-plain"

    /// The style for replies: the reader's, with headings sized for a conversation rather than a document.
    @MainActor
    static var markdownStyle: ReaderMarkdownStyle {
        let codeFont = Theme.codeFont()
        let headings = [TextStyle.title2, TextStyle.title3, TextStyle.reading.weight(.semibold), TextStyle.body.weight(.semibold), TextStyle.body.weight(.semibold), TextStyle.body.weight(.semibold)]
        return ReaderMarkdownStyle(
            body: reading,
            quote: Theme.attributes(readingSpec, color: Theme.muted, font: readingFont),
            headings: headings.map { Theme.attributes($0, color: Theme.strong) },
            code: Theme.attributes(TextStyle.code, font: codeFont),
            frontMatter: Theme.attributes(TextStyle.mono, color: Theme.muted),
            label: Theme.attributes(TextStyle.caption, color: Theme.muted),
            note: Theme.attributes(TextStyle.callout, color: Theme.muted),
            cell: Theme.attributes(TextStyle.body),
            headerCell: Theme.attributes(TextStyle.body.weight(.semibold), color: Theme.strong),
            number: Theme.attributes(readingSpec, color: Theme.muted, tabular: true),
            codeFont: codeFont
        )
    }

    /// A reply rendered as markdown. `root` is the repo: relative links and code spans naming a file in it become
    /// links to that file.
    @MainActor
    static func render(_ source: String, root: URL?) -> NSAttributedString {
        let style = markdownStyle
        let folder = root ?? FileManager.default.homeDirectoryForCurrentUser
        let out = NSMutableAttributedString(attributedString: ReaderMarkdown.render(labelFences(source), style: style, folder: folder))
        addCopyActions(out, style: style)
        linkPaths(out, root: root)
        return out
    }

    /// Gives every opening fence without a language the placeholder info, so the reader draws a caption line.
    static func labelFences(_ source: String) -> String {
        var open: String?
        let lines = source.components(separatedBy: "\n").map { line -> String in
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if let fence = open {
                if trimmed.hasPrefix(fence), trimmed.allSatisfy({ $0 == fence.first }) { open = nil }
                return line
            }
            for fence in ["```", "~~~"] where trimmed.hasPrefix(fence) {
                open = String(trimmed.prefix { $0 == fence.first })
                if trimmed.count == open?.count { return line + plainFence }
            }
            return line
        }
        return lines.joined(separator: "\n")
    }

    /// Replaces each code block's caption line with its language and a Copy action.
    private static func addCopyActions(_ text: NSMutableAttributedString, style: ReaderMarkdownStyle) {
        var blocks: [NSRange] = []
        text.enumerateAttribute(.block, in: NSRange(location: 0, length: text.length)) { value, range, _ in
            guard value is BlockStyle else { return }
            if let last = blocks.last, NSMaxRange(last) == range.location { blocks[blocks.count - 1].length += range.length } else { blocks.append(range) }
        }
        let string = text.mutableString
        for block in blocks.reversed() {
            let caption = string.lineRange(for: NSRange(location: block.location, length: 0))
            guard NSMaxRange(caption) < NSMaxRange(block) else { continue }
            let codeRange = NSRange(location: NSMaxRange(caption), length: NSMaxRange(block) - NSMaxRange(caption))
            let code = string.substring(with: codeRange).trimmingCharacters(in: .newlines)
            let label = string.substring(with: caption).trimmingCharacters(in: .whitespacesAndNewlines)
            var attributes = text.attributes(at: caption.location, effectiveRange: nil)
            let line = NSMutableAttributedString()
            if label != plainFence, !label.isEmpty {
                line.append(NSAttributedString(string: label + "  ·  ", attributes: attributes))
            }
            attributes[.link] = TranscriptLink.copy.url
            attributes[.transcriptCopy] = code
            attributes[.cursor] = NSCursor.pointingHand
            attributes[.foregroundColor] = Theme.link
            line.append(NSAttributedString(string: "Copy", attributes: attributes))
            text.replaceCharacters(in: NSRange(location: caption.location, length: caption.length - 1), with: line)
        }
    }

    /// Relative links, and code spans naming a file in the repo (`src/api.ts`, `src/api.ts:12`), become file links.
    @MainActor
    private static func linkPaths(_ text: NSMutableAttributedString, root: URL?) {
        guard let root else { return }
        let whole = NSRange(location: 0, length: text.length)
        text.enumerateAttribute(.link, in: whole) { value, range, _ in
            guard let url = value as? URL ?? (value as? String).flatMap(URL.init(string:)), url.scheme == nil else { return }
            if let file = TranscriptLink.file(url.relativeString, root: root) { text.addAttribute(.link, value: file, range: range) }
        }
        text.enumerateAttribute(.inlinePresentationIntent, in: whole) { value, range, _ in
            guard let number = value as? NSNumber, InlinePresentationIntent(rawValue: number.uintValue).contains(.code),
                  text.attribute(.link, at: range.location, effectiveRange: nil) == nil,
                  let file = TranscriptLink.file(text.mutableString.substring(with: range), root: root)
            else { return }
            text.addAttributes([.link: file, .foregroundColor: Theme.link, .cursor: NSCursor.pointingHand], range: range)
        }
    }
}

/// The links the transcript puts in its own text: open a steps group, open one step, copy a code block.
enum TranscriptLink: Equatable {
    case steps(Int)
    case step(Int, Int)
    case copy
    /// "Review changes" and "Undo turn" on a turn's review block (the entry's index).
    case review(Int)
    case undo(Int)

    static let scheme = "initd-transcript"

    var url: URL {
        switch self {
        case .steps(let entry): URL(string: "\(Self.scheme)://steps/\(entry)")!
        case .step(let entry, let step): URL(string: "\(Self.scheme)://step/\(entry)/\(step)")!
        case .copy: URL(string: "\(Self.scheme)://copy")!
        case .review(let entry): URL(string: "\(Self.scheme)://review/\(entry)")!
        case .undo(let entry): URL(string: "\(Self.scheme)://undo/\(entry)")!
        }
    }

    init?(_ url: URL) {
        guard url.scheme == Self.scheme else { return nil }
        let numbers = url.pathComponents.dropFirst().compactMap { Int($0) }
        switch url.host {
        case "steps" where numbers.count == 1: self = .steps(numbers[0])
        case "step" where numbers.count == 2: self = .step(numbers[0], numbers[1])
        case "review" where numbers.count == 1: self = .review(numbers[0])
        case "undo" where numbers.count == 1: self = .undo(numbers[0])
        case "copy": self = .copy
        default: return nil
        }
    }

    /// A file URL for a path written in a reply, when the file exists in the repo: "src/api.ts", "./src/api.ts:12",
    /// or an absolute path inside the repo. A line number goes in the fragment as "L12".
    static func file(_ written: String, root: URL) -> URL? {
        guard let reference = ReplyPath.parse(written) else { return nil }
        let rootPath = root.standardizedFileURL.path
        let path = reference.path.hasPrefix("/") ? reference.path : (rootPath as NSString).appendingPathComponent(reference.path)
        let standard = (path as NSString).standardizingPath
        guard standard == rootPath || standard.hasPrefix(rootPath + "/") else { return nil }
        var isFolder: ObjCBool = false
        guard FileManager.default.fileExists(atPath: standard, isDirectory: &isFolder), !isFolder.boolValue else { return nil }
        var components = URLComponents(url: URL(fileURLWithPath: standard), resolvingAgainstBaseURL: false)
        if let line = reference.line { components?.fragment = "L\(line)" }
        return components?.url
    }
}
