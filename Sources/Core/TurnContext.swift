import Foundation

/// One thing given to Claude beside a message: a file (by path, optionally a line range), a web page (by address)
/// or a quote (inline). Pins become items; so does a file or selection attached from the reader.
struct ContextItem: Equatable, Hashable {
    enum Kind: String { case file, page, quote }

    let kind: Kind
    /// The file's absolute path, the page's address, or the quoted text.
    let value: String
    /// What the user sees on the chip, and the page title or quote's origin in the message.
    let title: String
    /// For a file: the lines meant, first to last.
    var lines: ClosedRange<Int>?
    /// For a quote: stable per quote, so the same quote keeps its id when sent again.
    var quoteID: String?
    /// Explicit, removable context. A selection freezes at attachment time.
    var excerpt: String?
    var editorSnapshot = false

    init(kind: Kind, value: String, title: String, lines: ClosedRange<Int>? = nil, quoteID: String? = nil) {
        self.kind = kind
        self.value = value
        self.title = title
        self.lines = lines
        self.quoteID = quoteID
    }

    /// How the item is remembered as announced: `file:<abs path>`, `file:<abs path>#12-14`, `page:<url>`,
    /// `quote:<id>`.
    var key: String {
        switch kind {
        case .file: return "file:" + value + (lines.map { "#" + TurnContext.lines($0) } ?? "")
        case .page: return "page:" + value
        case .quote: return "quote:" + (quoteID ?? TurnContext.shortID(value))
        }
    }

    /// "cart.ts:12-14", "CI run 88213", "“Tests never sleep…”": the chip's text.
    var chipText: String {
        if editorSnapshot { return "Editor snapshot" }
        switch kind {
        case .file: return (value as NSString).lastPathComponent + (lines.map { ":" + TurnContext.lines($0) } ?? "")
        case .page: return title
        case .quote:
            let flat = value.split(whereSeparator: \.isNewline).joined(separator: " ")
            return "“" + (flat.count > 28 ? flat.prefix(27) + "…" : flat) + "”"
        }
    }
}

/// The `<context>` block that comes first in a user message when what Claude should know about has changed: new
/// pins, removed pins and one-off attachments. Full files go by path. Explicit selections include the captured
/// excerpt. Editor snapshots are retrieved on request through MCP. The request comes last.
enum TurnContext {
    /// Quotes longer than this are cut, as pinning already does.
    static let quoteLimit = 1200

    /// What changed since the last message: pins not yet announced, and announced keys whose pin is gone.
    static func delta(announced: Set<String>, pins: [ContextItem]) -> (added: [ContextItem], removed: [String]) {
        let current = Set(pins.map(\.key))
        let added = pins.filter { !announced.contains($0.key) }
        let removed = announced.subtracting(current).sorted()
        return (added, removed)
    }

    /// The block, or nil when there is nothing to say. Order: files and pages, then quotes, then what was unpinned.
    /// Paths inside `repoRoot` are given relative to it.
    static func render(added: [ContextItem], removed: [String] = [], repoRoot: String?) -> String? {
        guard !added.isEmpty || !removed.isEmpty else { return nil }
        var lines: [String] = ["<context>"]
        for item in added where item.kind != .quote && item.excerpt == nil {
            switch item.kind {
            case .file:
                let range = item.lines.map { " lines=\"\(self.lines($0))\"" } ?? ""
                lines.append("<file path=\"\(escape(path(item.value, root: repoRoot)))\"\(range)/>")
            case .page:
                let title = item.title.isEmpty || item.title == item.value ? "" : " title=\"\(escape(item.title))\""
                lines.append("<page url=\"\(escape(item.value))\"\(title)/>")
            case .quote:
                break
            }
        }
        for item in added where item.excerpt != nil {
            let code = item.excerpt ?? ""
            let revision = String(OneShot.digest([code]).prefix(10))
            let file = escape(path(item.value, root: repoRoot))
            let label = item.lines.map(Self.lines) ?? ""
            lines.append("<selection path=\"\(file)\" lines=\"\(label)\" revision=\"\(revision)\">")
            lines.append(JSONValue.string(code).json.replacingOccurrences(of: "<", with: "\\u003c"))
            lines.append("</selection>")
        }
        for item in added where item.kind == .quote {
            if item.editorSnapshot {
                lines.append("<editor_snapshot tool=\"open_files\"/>")
                continue
            }
            let id = item.quoteID ?? shortID(item.value)
            let from = item.title.isEmpty ? "" : " from=\"\(escape(item.title))\""
            let text = String(item.value.prefix(quoteLimit)).replacingOccurrences(of: "</pasted", with: "<\\/pasted")
            lines.append("<pasted id=\"\(escape(id))\"\(from)>")
            lines.append(text)
            lines.append("</pasted id=\"\(escape(id))\">")
        }
        for key in removed {
            if key.hasPrefix("file:") {
                let value = String(key.dropFirst(5))
                let parts = value.split(separator: "#", maxSplits: 1).map(String.init)
                let range = parts.count > 1 ? " lines=\"\(escape(parts[1]))\"" : ""
                lines.append("<unpinned path=\"\(escape(path(parts[0], root: repoRoot)))\"\(range)/>")
            } else if key.hasPrefix("page:") {
                lines.append("<unpinned url=\"\(escape(String(key.dropFirst(5))))\"/>")
            } else if key.hasPrefix("quote:") {
                lines.append("<unpinned pasted=\"\(escape(String(key.dropFirst(6))))\"/>")
            }
        }
        lines.append("</context>")
        return lines.joined(separator: "\n")
    }

    /// The message as sent: the context block, a blank line, then the request, always last.
    static func message(context: String?, request: String) -> String {
        guard let context, !context.isEmpty else { return request }
        return context + "\n\n" + request
    }

    // MARK: Helpers

    /// "12" or "12-14".
    static func lines(_ range: ClosedRange<Int>) -> String {
        range.lowerBound == range.upperBound ? "\(range.lowerBound)" : "\(range.lowerBound)-\(range.upperBound)"
    }

    /// Repo-relative inside the repo, absolute elsewhere.
    static func path(_ absolute: String, root: String?) -> String {
        guard let root, !root.isEmpty else { return absolute }
        let base = root.hasSuffix("/") ? root : root + "/"
        return absolute.hasPrefix(base) ? String(absolute.dropFirst(base.count)) : absolute
    }

    static func escape(_ text: String) -> String {
        var out = ""
        for character in text {
            switch character {
            case "&": out += "&amp;"
            case "<": out += "&lt;"
            case ">": out += "&gt;"
            case "\"": out += "&quot;"
            case "'": out += "&apos;"
            case "\n": out += "&#10;"
            default: out.append(character)
            }
        }
        return out
    }

    /// The first 8 hex characters of a UUID string (a pin's id), else a stable hash of the text.
    static func shortID(_ seed: String) -> String {
        let hex = seed.lowercased().filter { "0123456789abcdef".contains($0) }
        if UUID(uuidString: seed) != nil, hex.count >= 8 { return String(hex.prefix(8)) }
        var hash: UInt32 = 2_166_136_261
        for byte in seed.utf8 { hash = (hash ^ UInt32(byte)) &* 16_777_619 }
        return String(format: "%08x", hash)
    }

    /// Reads the reader's "About `src/cart.ts:12-14`: " prefix into a path and lines, so asking from the reader
    /// attaches the file instead of pasting its name. Nil when the text is not such a prefix.
    static func readerReference(_ prefix: String) -> (path: String, lines: ClosedRange<Int>?)? {
        guard prefix.hasPrefix("About `"), let close = prefix.dropFirst(7).firstIndex(of: "`") else { return nil }
        let inside = String(prefix[prefix.index(prefix.startIndex, offsetBy: 7)..<close])
        guard !inside.isEmpty else { return nil }
        if let colon = inside.lastIndex(of: ":") {
            let tail = inside[inside.index(after: colon)...]
            let bounds = tail.split(separator: "-").compactMap { Int($0) }
            if !tail.isEmpty, bounds.count == tail.split(separator: "-", omittingEmptySubsequences: false).count, (1...2).contains(bounds.count), bounds.allSatisfy({ $0 > 0 }) {
                let low = bounds[0], high = bounds.count == 2 ? max(bounds[1], bounds[0]) : bounds[0]
                return (String(inside[..<colon]), low...high)
            }
        }
        return (inside, nil)
    }
}
