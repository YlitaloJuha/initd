import Foundation

/// A place in a file the user has been: what ⇧⌘E (Recent Locations, as in JetBrains IDEs) lists.
struct RecentPlace: Codable, Equatable, Sendable {
    /// Absolute.
    var path: String
    /// 1-based.
    var line: Int
    /// Text was typed there.
    var edited: Bool
    var at: Date
}

/// The places visited in one repo, most recent first. A caret that moves a little stays the same place (it moves
/// to the front and follows the caret); a jump farther than `nearby` lines, or to another file, is a new place.
struct RecentPlaces: Codable, Equatable, Sendable {
    private(set) var places: [RecentPlace] = []

    static let limit = 40
    /// Lines within which two caret positions are one place.
    static let nearby = 8
    /// A place in the same file left sooner than this, with nothing typed, was only passed through (a file opens at
    /// its top, then the caret goes to the line asked for): it moves rather than stays.
    static let passThrough: TimeInterval = 1

    /// The caret rests at `line` of `path`. `edited`: the text there was just changed.
    mutating func note(path: String, line: Int, edited: Bool, at time: Date = Date()) {
        if let last = places.first, last.path == path, !last.edited, abs(last.line - line) > Self.nearby,
           time.timeIntervalSince(last.at) < Self.passThrough {
            places.removeFirst()
        }
        if let index = places.firstIndex(where: { $0.path == path && abs($0.line - line) <= Self.nearby }) {
            var place = places.remove(at: index)
            place.line = line
            place.edited = place.edited || edited
            place.at = time
            places.insert(place, at: 0)
        } else {
            places.insert(RecentPlace(path: path, line: line, edited: edited, at: time), at: 0)
            if places.count > Self.limit { places.removeLast(places.count - Self.limit) }
        }
    }

    /// Files that are gone are dropped.
    mutating func removeMissing(_ exists: (String) -> Bool) {
        places.removeAll { !exists($0.path) }
    }

    /// The list as shown: the place the caret is at now is left out (it is where you are, not where you were).
    func list(editedOnly: Bool = false, excluding current: (path: String, line: Int)? = nil) -> [RecentPlace] {
        places.filter { place in
            if editedOnly, !place.edited { return false }
            if let current, place.path == current.path, abs(place.line - current.line) <= Self.nearby { return false }
            return true
        }
    }
}

/// The recently opened files of one repo, for ⌘E: from the palette's recent list (ids `file:/abs/path`, most recent
/// first), the files of this repo that still exist, then any open tab not among them.
enum RecentFiles {
    static func paths(recent ids: [String], root: String, openTabs: [String], exists: (String) -> Bool, limit: Int = 30) -> [String] {
        let base = root.hasSuffix("/") ? root : root + "/"
        var seen = Set<String>()
        var paths: [String] = []
        for id in ids where id.hasPrefix("file:") {
            let path = String(id.dropFirst(5))
            guard path.hasPrefix(base), !seen.contains(path), exists(path) else { continue }
            seen.insert(path)
            paths.append(path)
        }
        for path in openTabs where path.hasPrefix(base) && !seen.contains(path) {
            seen.insert(path)
            paths.append(path)
        }
        return Array(paths.prefix(limit))
    }

    /// Which row ⌘E selects: the second when the first is the file in front, so ⌘E Return goes back to the
    /// previous file, as in JetBrains IDEs.
    static func initialSelection(_ paths: [String], front: String?) -> Int? {
        guard !paths.isEmpty else { return nil }
        return paths.count > 1 && paths[0] == front ? 1 : 0
    }
}
