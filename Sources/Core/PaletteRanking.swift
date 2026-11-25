import Foundation

// How ⌘K orders and groups what it finds. Pure: the palette's view and its sources live in Sources/App.
//
// One list, best match first. Every row is matched with the same `FuzzyMatch` rules whatever its source, so a file,
// a command and a branch compete fairly. Rows are grouped under small section labels; a section's place is decided
// by its best row, so the first row of the list is always the best match. Recently used rows get a boost inside
// their tier (never across tiers). Ties fall back to shorter titles, shorter paths, the section's order, then the
// alphabet and the row's id, so the order never changes between runs.

/// A labelled group of ⌘K rows.
struct PaletteSection: Hashable {
    let id: String
    let title: String
    /// Breaks ties between sections whose best rows match equally well, and orders sections when nothing is typed.
    let order: Int

    init(id: String, title: String, order: Int) {
        self.id = id
        self.title = title
        self.order = order
    }

    static let recent = PaletteSection(id: "recent", title: "Recent", order: 0)
    static let screens = PaletteSection(id: "screens", title: "Go to", order: 10)
    static let repos = PaletteSection(id: "repos", title: "Repos", order: 20)
    static let files = PaletteSection(id: "files", title: "Files", order: 30)
    static let branches = PaletteSection(id: "branches", title: "Branches", order: 40)
    static let pullRequests = PaletteSection(id: "pull-requests", title: "Pull requests", order: 50)
    static let commands = PaletteSection(id: "commands", title: "Commands", order: 60)
    // Sources added later take 70 and up.
    /// The modes: one file's outline, a line, text in the repo.
    static let outline = PaletteSection(id: "outline", title: "Outline", order: 5)
    static let lines = PaletteSection(id: "lines", title: "Line", order: 5)
    static let text = PaletteSection(id: "text", title: "Text", order: 5)
    /// "Ask Claude": never ranked, always last.
    static let ask = PaletteSection(id: "ask", title: "", order: 1000)
}

/// What the ranking needs to know about a row.
struct PaletteCandidate: Equatable {
    /// Stable across queries and launches: "file:/abs/path", "command:Toggle Browser", "repo:/abs/path".
    let id: String
    let section: PaletteSection
    let title: String
    /// For files: the path relative to the repo. The name (the title) is matched first, then the folders.
    var path: String?

    init(id: String, section: PaletteSection, title: String, path: String? = nil) {
        self.id = id
        self.section = section
        self.title = title
        self.path = path
    }
}

/// A matched row: which candidate, and how well.
struct PaletteHit: Equatable {
    let index: Int
    let match: FuzzyMatch.Match
    /// The recency boost already added to `match.score`.
    var boost = 0
}

/// Rows under one section label. `detail` is a short note at the label's right ("12 matches", "searching…").
struct PaletteGroup<Row> {
    var section: PaletteSection
    var rows: [Row]
    var detail: String?

    init(section: PaletteSection, rows: [Row], detail: String? = nil) {
        self.section = section
        self.rows = rows
        self.detail = detail
    }
}

extension PaletteGroup: Equatable where Row: Equatable {}

enum PaletteRanking {
    /// Rows shown under Recent when nothing is typed.
    static let recentShown = 8
    /// Ids remembered as recently used.
    static let recentKept = 50

    /// Rows per section while searching everything. A mode (`>`, `@`, `#`) shows its one section in full.
    static func limit(for section: PaletteSection) -> Int {
        switch section {
        case .files: return 20
        case .commands: return 12
        default: return 8
        }
    }

    /// The boost for the row used `rank` uses ago (0 = the last one). It reorders rows inside a tier only.
    static func boost(recency rank: Int?) -> Int {
        guard let rank, rank < 20 else { return 0 }
        return 40 - 2 * rank
    }

    // MARK: Searching

    /// Matches every candidate against the query and returns the matches grouped, best first.
    static func rank(_ candidates: [PaletteCandidate], query: String, recent: [String], limit: (PaletteSection) -> Int = PaletteRanking.limit) -> [PaletteGroup<PaletteHit>] {
        let pattern = FuzzyMatch.Pattern(query)
        guard !pattern.isEmpty else { return [] }
        let matcher = FuzzyMatch.Matcher(pattern)
        let recency = Dictionary(recent.enumerated().map { ($0.element, $0.offset) }, uniquingKeysWith: { first, _ in first })
        var hits: [PaletteHit] = []
        for (index, candidate) in candidates.enumerated() {
            var found: FuzzyMatch.Match?
            if let path = candidate.path {
                var path = path
                found = path.withUTF8 { matcher.matchFile($0, nameStart: FuzzyMatch.nameStart(of: $0), positions: true) }
            } else {
                var title = candidate.title
                found = title.withUTF8 { matcher.match($0, stem: nil, positions: true) }
            }
            guard var match = found else { continue }
            let boost = boost(recency: recency[candidate.id])
            match.score += boost
            hits.append(PaletteHit(index: index, match: match, boost: boost))
        }
        return group(hits, candidates, limit: limit)
    }

    /// Groups hits by section: rows best first inside a section, sections ordered by their best row.
    static func group(_ hits: [PaletteHit], _ candidates: [PaletteCandidate], limit: (PaletteSection) -> Int) -> [PaletteGroup<PaletteHit>] {
        let sorted = hits.sorted { precedes($0, $1, candidates) }
        var groups: [PaletteGroup<PaletteHit>] = []
        var position: [PaletteSection: Int] = [:]
        for hit in sorted {
            let section = candidates[hit.index].section
            if let at = position[section] {
                if groups[at].rows.count < limit(section) { groups[at].rows.append(hit) }
            } else {
                position[section] = groups.count
                groups.append(PaletteGroup(section: section, rows: [hit]))
            }
        }
        return groups
    }

    /// The one ordering of two matched rows. Total: no two different rows compare equal.
    static func precedes(_ a: PaletteHit, _ b: PaletteHit, _ candidates: [PaletteCandidate]) -> Bool {
        if a.match.tier != b.match.tier { return a.match.tier > b.match.tier }
        if a.match.score != b.match.score { return a.match.score > b.match.score }
        let ca = candidates[a.index], cb = candidates[b.index]
        return tieBreak(ca, cb)
    }

    /// Equal matches: the shorter title, the shorter path, the earlier section, the alphabet, the id.
    static func tieBreak(_ a: PaletteCandidate, _ b: PaletteCandidate) -> Bool {
        let at = a.title.utf8.count, bt = b.title.utf8.count
        if at != bt { return at < bt }
        let ap = a.path?.utf8.count ?? 0, bp = b.path?.utf8.count ?? 0
        if ap != bp { return ap < bp }
        if a.section.order != b.section.order { return a.section.order < b.section.order }
        if a.section.id != b.section.id { return a.section.id < b.section.id }
        let al = a.title.lowercased(), bl = b.title.lowercased()
        if al != bl { return al < bl }
        if a.title != b.title { return a.title < b.title }
        return a.id < b.id
    }

    // MARK: Browsing (nothing typed)

    /// Nothing typed: the recently used rows that still exist, then every section in its own order, each row once.
    static func browse(_ candidates: [PaletteCandidate], recent: [String], limit: (PaletteSection) -> Int = { _ in Int.max }) -> [PaletteGroup<Int>] {
        var firstIndex: [String: Int] = [:]
        for (index, candidate) in candidates.enumerated() where firstIndex[candidate.id] == nil { firstIndex[candidate.id] = index }
        var used = Set<String>()
        var recentRows: [Int] = []
        for id in recent where recentRows.count < recentShown {
            guard let index = firstIndex[id], !used.contains(id) else { continue }
            used.insert(id)
            recentRows.append(index)
        }
        var groups: [PaletteGroup<Int>] = recentRows.isEmpty ? [] : [PaletteGroup(section: .recent, rows: recentRows)]
        let sections = Set(candidates.map(\.section)).sorted { ($0.order, $0.id) < ($1.order, $1.id) }
        for section in sections {
            var rows: [Int] = []
            for (index, candidate) in candidates.enumerated() where candidate.section == section && !used.contains(candidate.id) {
                guard rows.count < limit(section) else { break }
                used.insert(candidate.id)
                rows.append(index)
            }
            if !rows.isEmpty { groups.append(PaletteGroup(section: section, rows: rows)) }
        }
        return groups
    }

    // MARK: Streaming

    /// Adds rows that arrived after the list was first shown, without moving any row already on screen: a section
    /// that is showing gets them at its end, a new section goes after the last one. Rows already shown are not repeated.
    static func appending<Row>(_ late: [PaletteGroup<Row>], to shown: [PaletteGroup<Row>], id: (Row) -> String) -> [PaletteGroup<Row>] {
        var result = shown
        var seen = Set(shown.flatMap { $0.rows.map(id) })
        for group in late {
            let fresh = group.rows.filter { seen.insert(id($0)).inserted }
            if let at = result.firstIndex(where: { $0.section == group.section }) {
                result[at].rows.append(contentsOf: fresh)
                if group.detail != nil { result[at].detail = group.detail }
            } else if !fresh.isEmpty || group.detail != nil {
                result.append(PaletteGroup(section: group.section, rows: fresh, detail: group.detail))
            }
        }
        return result
    }

    // MARK: Recently used

    /// The recent list after using `id`: it moves to the front, each id once, at most `recentKept`.
    static func recording(_ id: String, in recent: [String]) -> [String] {
        Array(([id] + recent.filter { $0 != id }).prefix(recentKept))
    }
}

// MARK: - Keys and selection

/// What a key does in the palette. The field editor reports keys as selector names; this maps them.
enum PaletteKey: Equatable {
    case up, down, pageUp, pageDown, first, last
    /// Return: run the selected row.
    case open
    /// ⌘Return: send the typed text to Claude in the active repo.
    case ask
    /// Escape: close.
    case close
}

enum PaletteNavigation {
    /// The key for a field-editor command (`doCommandBy`). `command`: ⌘ was held. Nil: let the field handle it.
    static func key(forSelector selector: String, command: Bool) -> PaletteKey? {
        switch selector {
        case "moveUp:", "moveBackward:": return .up
        case "moveDown:", "moveForward:": return .down
        case "scrollPageUp:", "pageUp:", "pageUpAndModifySelection:": return .pageUp
        case "scrollPageDown:", "pageDown:", "pageDownAndModifySelection:": return .pageDown
        case "scrollToBeginningOfDocument:", "moveToBeginningOfDocument:": return .first
        case "scrollToEndOfDocument:", "moveToEndOfDocument:": return .last
        case "insertNewline:", "insertNewlineIgnoringFieldEditor:", "insertLineBreak:": return command ? .ask : .open
        case "cancelOperation:", "cancel:": return .close
        case "noop:": return command ? .ask : nil // ⌘Return reaches a text field as noop: on some systems
        default: return nil
        }
    }

    /// The row selected after a movement key. Only selectable rows (results, not labels or notes) can be selected;
    /// movement stops at the ends rather than wrapping. Nil when nothing can be selected.
    static func move(from selected: Int?, _ key: PaletteKey, selectable: [Bool], page: Int = 8) -> Int? {
        let rows = selectable.indices.filter { selectable[$0] }
        guard let firstRow = rows.first, let lastRow = rows.last else { return nil }
        guard let selected, let at = rows.firstIndex(of: selected) else {
            switch key {
            case .up, .pageUp, .last: return key == .last ? lastRow : firstRow
            default: return firstRow
            }
        }
        switch key {
        case .up: return rows[max(at - 1, 0)]
        case .down: return rows[min(at + 1, rows.count - 1)]
        case .pageUp: return rows[max(at - page, 0)]
        case .pageDown: return rows[min(at + page, rows.count - 1)]
        case .first: return firstRow
        case .last: return lastRow
        default: return selected
        }
    }

    /// The row to select after the list changes. Until the user moves the selection it is the best match (the first
    /// selectable row), even as more rows arrive; once they have moved it, rows arriving for the same query keep
    /// the row they chose. A new query always starts again from the best match.
    static func reselect(previous id: String?, sameQuery: Bool, userMoved: Bool, ids: [String?]) -> Int? {
        if sameQuery, userMoved, let id, let kept = ids.firstIndex(where: { $0 == id }) { return kept }
        return ids.firstIndex { $0 != nil }
    }
}
