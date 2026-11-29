import CryptoKit
import Foundation

/// A picture in the conversation: something a tool returned, an image file Claude wrote, or an image in its reply.
/// Shown as a card under the turn, never inline in the reply, so each picture is in one place.
struct TranscriptImage: Codable, Equatable {
    enum Origin: String, Codable { case tool, written, reply }

    var origin: Origin
    /// The file, when the picture is one: what Read looked at, what Write made, what the reply pointed to.
    var path: String?
    var mediaType: String?
    /// The bytes, when there is no file to read them from again (a screenshot tool). In memory while the turn is
    /// live; saved into the session's folder as `file`.
    var data: Data?
    /// The kept copy of `data` in the session's folder (`PictureFile.name`), once the conversation was saved.
    var file: String?
    /// The file name, the reply's alt text, or the tool that returned it.
    var caption: String

    init(origin: Origin, path: String? = nil, mediaType: String? = nil, data: Data? = nil, file: String? = nil, caption: String) {
        self.origin = origin
        self.path = path
        self.mediaType = mediaType
        self.data = data
        self.file = file
        self.caption = caption
    }

    /// The same file, or the same bytes. Paths are compared standardised: one may say /private/tmp, the other /tmp.
    func isSamePicture(as other: TranscriptImage) -> Bool {
        if let path, let otherPath = other.path { return (path as NSString).standardizingPath == (otherPath as NSString).standardizingPath }
        if let data, let otherData = other.data { return data == otherData }
        if let file, let otherFile = other.file { return file == otherFile }
        return false
    }
}

/// Picture bytes kept as files in a session's folder, named by their content: the same picture is one file however
/// often it is saved, and a name says nothing about the conversation.
enum PictureFile {
    /// "<sha256 hex>.<extension>", the extension from the media type ("png" when it says nothing known).
    static func name(for data: Data, mediaType: String?) -> String {
        let hash = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
        return "\(hash).\(fileExtension(mediaType))"
    }

    static func fileExtension(_ mediaType: String?) -> String {
        switch mediaType?.lowercased() {
        case "image/jpeg", "image/jpg": "jpg"
        case "image/gif": "gif"
        case "image/webp": "webp"
        case "image/tiff": "tiff"
        case "image/bmp": "bmp"
        case "image/heic": "heic"
        default: "png"
        }
    }

    /// Only names this app makes: a saved transcript is read from disk, and a name must not reach outside the folder.
    static func isPlain(_ name: String) -> Bool {
        let parts = name.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 2, parts[0].count == 64, !parts[1].isEmpty, parts[1].count <= 5 else { return false }
        return parts[0].allSatisfy(\.isHexDigit) && parts[1].allSatisfy { $0.isLetter && $0.isASCII }
    }
}

/// Where a turn's pictures come from. Foundation only, so what counts as a picture is tested.
enum ProducedImages {
    /// Larger pictures are not kept inside the saved transcript; a file is read again from disk instead.
    static let maxKeptBytes = 4_000_000

    static let extensions: Set<String> = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "svg"]

    static func isImage(path: String) -> Bool {
        extensions.contains((path as NSString).pathExtension.lowercased())
    }

    /// The pictures in a tool result. `path` is the file the call read, when it read one. The bytes are kept only
    /// when there is no file or they are small, so the saved transcript stays small.
    static func fromTool(_ images: [ToolImage], tool: String, path: String?) -> [TranscriptImage] {
        images.enumerated().map { position, image in
            let file = path.flatMap { isImage(path: $0) ? $0 : nil }
            let caption = file.map { ($0 as NSString).lastPathComponent } ?? (images.count == 1 ? tool : "\(tool) \(position + 1)")
            let keep = file == nil || image.data.count <= maxKeptBytes / 8
            return TranscriptImage(origin: .tool, path: file, mediaType: image.mediaType, data: keep ? image.data : nil, caption: caption)
        }
    }

    /// The image file a tool call wrote, if it wrote one: Write, Edit or NotebookEdit on a picture's path.
    static func written(tool: String, input: [String: JSONValue]) -> TranscriptImage? {
        guard ["Write", "Edit", "MultiEdit"].contains(tool), let path = input["file_path"]?.string, isImage(path: path) else { return nil }
        return TranscriptImage(origin: .written, path: path, caption: (path as NSString).lastPathComponent)
    }

    /// Images written as `![alt](source)` in a reply, outside code, local ones only (nothing is ever fetched).
    /// Relative sources are resolved against `root`.
    static func inReply(_ markdown: String, root: String?) -> [TranscriptImage] {
        imageMatches(markdown).compactMap { match in
            let source = match.source
            guard !source.contains("://") || source.hasPrefix("file://") else { return nil }
            var path = source.hasPrefix("file://") ? (URL(string: source)?.path ?? source) : (source.removingPercentEncoding ?? source)
            if !path.hasPrefix("/"), let root { path = (root as NSString).appendingPathComponent(path) }
            guard path.hasPrefix("/") else { return nil }
            let caption = match.alt.isEmpty ? (path as NSString).lastPathComponent : match.alt
            return TranscriptImage(origin: .reply, path: (path as NSString).standardizingPath, caption: caption)
        }
    }

    /// The reply with each image written as a plain link to it, so the picture shows once, in the turn's card.
    static func imagesAsLinks(_ markdown: String) -> String {
        let matches = imageMatches(markdown)
        guard !matches.isEmpty else { return markdown }
        let text = NSMutableString(string: markdown)
        for match in matches.reversed() {
            // Drop the "!" only: "[alt](source)" is a link, which the chat turns into a link to the file.
            text.replaceCharacters(in: NSRange(location: match.range.location, length: 1), with: "")
            if match.alt.isEmpty {
                let name = (match.source as NSString).lastPathComponent
                text.insert(name, at: match.range.location + 1)
            }
        }
        return text as String
    }

    private struct Match {
        var range: NSRange
        var alt: String
        var source: String
    }

    private static let pattern = try! NSRegularExpression(pattern: #"!\[([^\]\n]*)\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)"#)

    /// Image syntax outside fenced code blocks and code spans.
    private static func imageMatches(_ markdown: String) -> [Match] {
        let text = markdown as NSString
        var matches: [Match] = []
        var fence: String?
        var lineStart = 0
        while lineStart < text.length {
            let lineRange = text.lineRange(for: NSRange(location: lineStart, length: 0))
            let line = text.substring(with: lineRange)
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if let open = fence {
                if trimmed.hasPrefix(open) { fence = nil }
            } else if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                fence = String(trimmed.prefix(3))
            } else {
                let spans = codeSpans(line)
                for result in pattern.matches(in: markdown, range: lineRange) {
                    let offset = result.range.location - lineRange.location
                    guard !spans.contains(where: { NSLocationInRange(offset, $0) }) else { continue }
                    matches.append(Match(range: result.range, alt: text.substring(with: result.range(at: 1)), source: text.substring(with: result.range(at: 2))))
                }
            }
            lineStart = NSMaxRange(lineRange)
        }
        return matches
    }

    /// Ranges of `code spans` within one line, in UTF-16 offsets from the line's start.
    private static func codeSpans(_ line: String) -> [NSRange] {
        let text = line as NSString
        var spans: [NSRange] = []
        var open: Int?
        for position in 0..<text.length where text.character(at: position) == 0x60 {
            if let start = open {
                spans.append(NSRange(location: start, length: position - start + 1))
                open = nil
            } else {
                open = position
            }
        }
        return spans
    }
}

/// The whole conversation as one markdown page, every step with what went in and what came out: the raw view
/// behind the compact one, opened on demand ("Full transcript").
enum TranscriptExport {
    static func markdown(title: String, entries: [TranscriptEntry], time: (Date) -> String) -> String {
        var out = "# \(title)\n\n"
        for entry in entries {
            switch entry {
            case .prompt(let text, let date):
                out += "---\n\n## You · \(time(date))\n\n\(text)\n\n"
            case .reply(let markdown), .command(let markdown):
                out += markdown.trimmingCharacters(in: .whitespacesAndNewlines) + "\n\n"
            case .steps(let group):
                out += "**\(TranscriptText.foldedLine(group))**\n\n"
                for step in group.steps {
                    let mark = !step.finished ? "…" : step.failed ? "✗" : "✓"
                    out += "- \(mark) \(step.title)\n"
                    if !step.input.isEmpty { out += fenced(step.input, indent: "  ") }
                    if let output = step.output, !output.isEmpty { out += fenced(StepDetail.lines(output, prefix: "", limit: 60), indent: "  ") }
                }
                out += "\n"
            case .note(_, let text):
                out += "> \(text)\n\n"
            case .output(let text):
                out += fenced(text, indent: "") + "\n"
            case .error(let text):
                out += "> **Error:** \(text)\n\n"
            case .turnEnd(let footer):
                out += "*\(TranscriptText.footer(time: time(footer.ended), footer))*\n\n"
            case .review(let record):
                let files = record.files.map { "- \($0.letter) `\($0.path)`" + ($0.added.map { " +\($0)" } ?? "") + ($0.removed.map { " −\($0)" } ?? "") }
                let count = record.files.count + record.moreFiles
                if count > 0 { out += "**This turn changed \(count == 1 ? "1 file" : "\(count) files")**\n\n" + files.joined(separator: "\n") + "\n\n" }
                for command in record.commands { out += "- `\(command.command)` \(command.failed ? "✗" : "✓")\n" }
                if !record.commands.isEmpty { out += "\n" }
            case .images(let images):
                for image in images {
                    if let path = image.path { out += "![\(image.caption)](\(URL(fileURLWithPath: path).absoluteString))\n\n" } else { out += "*Picture: \(image.caption)*\n\n" }
                }
            case .ask(let ask):
                out += "**\(ask.isAnswered ? ask.foldedLine : ask.title)**\n\n"
                if !ask.preview.lines.isEmpty { out += fenced(AskText.previewText(ask.preview), indent: "") + "\n" }
            case .query(let query):
                out += "**\(query.title)**\n\n"
                for question in query.questions {
                    out += "\(question.question)\n\n" + question.options.map { "- \($0.label)" + ($0.description.isEmpty ? "" : ": \($0.description)") }.joined(separator: "\n") + "\n\n"
                }
                if case .plan(let markdown?) = query.kind { out += markdown + "\n\n" }
                if query.isAnswered { out += "*\(query.foldedLine)*\n\n" }
            case .legacy:
                out += "*(Saved by an earlier version as rich text.)*\n\n"
            }
        }
        return out
    }

    private static func fenced(_ text: String, indent: String) -> String {
        // A fence longer than any run of backticks inside, so output with its own fences stays inside this one.
        var longest = 0, run = 0
        for character in text {
            run = character == "`" ? run + 1 : 0
            longest = max(longest, run)
        }
        let fence = String(repeating: "`", count: max(3, longest + 1))
        let body = text.trimmingCharacters(in: .newlines).components(separatedBy: "\n").map { indent + $0 }.joined(separator: "\n")
        return "\(indent)\(fence)\n\(body)\n\(indent)\(fence)\n"
    }
}
