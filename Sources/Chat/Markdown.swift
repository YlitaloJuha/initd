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
    /// The empty line a waiting permission's row keeps for its buttons, which the row's cell puts there as views.
    static let transcriptButtons = NSAttributedString.Key("initd.transcriptButtons")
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
        let out = NSMutableAttributedString(attributedString: ReaderMarkdown.render(source, style: style, folder: folder))
        linkPaths(out, root: root)
        return out
    }

    /// Relative links, and code spans naming a file in the repo (`src/api.ts`, `src/api.ts:12`), become file links;
    /// so do places as compilers and stack traces print them (`src/cart.ts:12:5`, `File "x.py", line 3`), in prose
    /// or in code blocks, when the file exists.
    static func linkPaths(_ text: NSMutableAttributedString, root: URL?) {
        guard let root else { return }
        let whole = NSRange(location: 0, length: text.length)
        text.enumerateAttribute(.link, in: whole) { value, range, _ in
            guard let url = value as? URL ?? (value as? String).flatMap(URL.init(string:)), url.scheme == nil else { return }
            if let file = TranscriptLink.file(url.relativeString, root: root) { text.addAttribute(.link, value: file, range: range) }
        }
        linkCodeSpans(text, root: root)
        OutputLinks.link(text, bases: [root.path], placedOnly: true)
    }

    /// Code spans naming a file in the repo become links to it. Used by the chat and by the reader's markdown, where
    /// relative links already resolve against the document's own folder.
    static func linkCodeSpans(_ text: NSMutableAttributedString, root: URL) {
        text.enumerateAttribute(.inlinePresentationIntent, in: NSRange(location: 0, length: text.length)) { value, range, _ in
            guard let number = value as? NSNumber, InlinePresentationIntent(rawValue: number.uintValue).contains(.code),
                  text.attribute(.link, at: range.location, effectiveRange: nil) == nil,
                  let file = TranscriptLink.file(text.mutableString.substring(with: range), root: root)
            else { return }
            text.addAttributes([.link: file, .foregroundColor: Theme.link], range: range)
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
    /// One file on a turn's changed-files card: the entry's index and the file's position.
    case diff(Int, Int)
    /// "Full transcript": the whole conversation with every step's input and output, as a page in the reader.
    case full
    /// An answered permission's line: opens it back to its preview, or folds it again (the entry's index).
    case ask(Int)
    /// An option in a waiting question's row: the entry's index, the question's and the option's position.
    case choose(Int, Int, Int)

    static let scheme = "initd-transcript"

    var url: URL {
        switch self {
        case .steps(let entry): URL(string: "\(Self.scheme)://steps/\(entry)")!
        case .step(let entry, let step): URL(string: "\(Self.scheme)://step/\(entry)/\(step)")!
        case .copy: URL(string: "\(Self.scheme)://copy")!
        case .review(let entry): URL(string: "\(Self.scheme)://review/\(entry)")!
        case .undo(let entry): URL(string: "\(Self.scheme)://undo/\(entry)")!
        case .diff(let entry, let file): URL(string: "\(Self.scheme)://diff/\(entry)/\(file)")!
        case .full: URL(string: "\(Self.scheme)://full")!
        case .ask(let entry): URL(string: "\(Self.scheme)://ask/\(entry)")!
        case .choose(let entry, let question, let option): URL(string: "\(Self.scheme)://choose/\(entry)/\(question)/\(option)")!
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
        case "diff" where numbers.count == 2: self = .diff(numbers[0], numbers[1])
        case "full": self = .full
        case "ask" where numbers.count == 1: self = .ask(numbers[0])
        case "choose" where numbers.count == 3: self = .choose(numbers[0], numbers[1], numbers[2])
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
