import AppKit

/// Places in files written in text (a run's output, a step's output, a reply) as links that open the editor at the
/// line and column. What counts as a place is `FileLocations` and `OutputScanner` (Core); this file only draws the
/// links and follows them. Links are `Theme.link`, the cyan-blue, never the accent.
enum OutputLinks {
    /// The attributes of a link to a place.
    static func attributes(for place: FileLocation) -> [NSAttributedString.Key: Any] {
        [.link: FileLocationLink.url(path: place.path, line: place.line, column: place.column), .foregroundColor: Theme.link, .cursor: NSCursor.pointingHand]
    }

    /// Puts links on places already found and resolved (`OutputScanner.Line.links`). `offset` is where the line
    /// they were found in starts in `text`. Text that is a link already keeps its own.
    static func apply(_ places: [FileLocation], to text: NSMutableAttributedString, offset: Int = 0) {
        for place in places {
            let range = NSRange(location: offset + place.range.location, length: place.range.length)
            guard NSMaxRange(range) <= text.length, range.length > 0,
                  text.attribute(.link, at: range.location, effectiveRange: nil) == nil else { continue }
            text.addAttributes(attributes(for: place), range: range)
        }
    }

    /// Finds and links the places in `text` whose file exists, tried against each of `bases` in turn. With
    /// `placedOnly`, only places with a line number (`path:12`, `path(12,5)`, `File "x", line 12`): in prose a bare
    /// word with a dot is more often not a file than it is.
    static func link(_ text: NSMutableAttributedString, bases: [String], placedOnly: Bool = false) {
        guard text.length > 0, text.length < 200_000 else { return }
        var known: [String: Bool] = [:]
        let resolver = PathResolver(bases: bases) { path in
            if let answer = known[path] { return answer }
            let answer = isFile(path)
            known[path] = answer
            return answer
        }
        let string = text.string as NSString
        string.enumerateSubstrings(in: NSRange(location: 0, length: string.length), options: [.byLines]) { line, range, _, _ in
            guard let line, line.contains(".") || line.contains("/") else { return }
            let places = FileLocations.find(in: line).compactMap { place -> FileLocation? in
                guard !placedOnly || place.line != nil, let path = resolver.resolve(place.path) else { return nil }
                var resolved = place
                resolved.path = path
                return resolved
            }
            apply(places, to: text, offset: range.location)
        }
    }

    /// True when there is a file, not a folder, at the path.
    static func isFile(_ path: String) -> Bool {
        var folder: ObjCBool = false
        return FileManager.default.fileExists(atPath: path, isDirectory: &folder) && !folder.boolValue
    }

    /// Opens a link to a place in the editor, at its line and column. False for a link that is not to a file.
    @discardableResult
    static func open(_ url: URL, keep: Bool = false) -> Bool {
        guard url.isFileURL else { return false }
        var info: [String: Any] = ["keep": keep]
        if let place = FileLocationLink.place(url.fragment) {
            info["line"] = place.line
            if let column = place.column { info["column"] = column }
        }
        NotificationCenter.default.post(name: .openFile, object: URL(fileURLWithPath: url.path), userInfo: info)
        return true
    }
}
