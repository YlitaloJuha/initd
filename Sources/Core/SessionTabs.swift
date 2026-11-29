import Foundation

/// The sessions of the repo in front, as tabs above the conversation (JetBrains Air style). Which sessions are tabs,
/// in what order, which one comes forward when a tab closes, and what each tab says are decided here, so they can be
/// tested; `SessionTabStrip` (Sources/Chat) only draws them and the window controller fills it in.
enum SessionTabs {
    /// One tab as the strip shows it.
    struct Tab: Equatable {
        let id: String
        let title: String
        /// The session's state, drawn in place of the tab's icon. Quiet sessions show the icon.
        let mark: Glim.State
        let kind: Kind
        /// The whole title, where the session works, its state's line, and how long it is.
        let tooltip: String
        /// What VoiceOver and `scripts/press.swift` call it: "Session: Fix the cart rounding, Asks: Which database?"
        let label: String
    }

    /// Where a session works, for the tab's icon while it is quiet.
    enum Kind: Equatable {
        /// In the repo's own folder.
        case plain
        /// On a branch of its own, in a worktree.
        case ownBranch
        /// Looking at someone else's branch, read-only.
        case readOnly
    }

    // MARK: Which sessions, in what order

    /// A repo's open sessions as tabs, left to right in the order they were started, each split-off session right
    /// after the one it came from (after the ones split off from it earlier). Sending a message never moves a tab,
    /// and a new session opens at the end. A session whose parent is put aside or gone takes its own place.
    /// A draft (nothing sent yet) is a tab only while it is in front; put-aside sessions are not tabs (`putAside`).
    static func open(_ records: [SessionRecord], repo: String, current: String? = nil) -> [SessionRecord] {
        let mine = records.filter { $0.repo == repo && !$0.archived && (!$0.isEmpty || $0.id == current) }
        let ids = Set(mine.map(\.id))
        let byParent = Dictionary(grouping: mine) { record in record.parentID.flatMap { ids.contains($0) ? $0 : nil } ?? "" }
        var out: [SessionRecord] = []
        var seen: Set<String> = []
        func add(_ parent: String) {
            for record in (byParent[parent] ?? []).sorted(by: startedFirst) where seen.insert(record.id).inserted {
                out.append(record)
                add(record.id)
            }
        }
        add("")
        return out
    }

    /// A repo's sessions put aside, most recently used first: the menu at the end of the strip, to reopen.
    static func putAside(_ records: [SessionRecord], repo: String) -> [SessionRecord] {
        SessionOrder.archived(records, repo: repo)
    }

    /// The tab that comes forward when the one in front is put aside: the one to its right, else the one to its
    /// left. Nil when it was the only tab (the repo then opens on a new session) or is not a tab at all.
    static func neighbour(of id: String, in tabs: [String]) -> String? {
        guard let index = tabs.firstIndex(of: id) else { return nil }
        if tabs.indices.contains(index + 1) { return tabs[index + 1] }
        return index > 0 ? tabs[index - 1] : nil
    }

    // MARK: Which tabs fit

    /// The tabs the strip shows, by index, and each one's width.
    struct Fit: Equatable {
        let shown: [Int]
        let widths: [Double]
    }

    /// Which tabs fit in `room` points, JetBrains style. Every tab at its natural width when they all fit; else they
    /// shrink together, the widest first, down to `minimum` (a tab narrower than that keeps its width), their titles
    /// cut; and when even that is too wide, tabs from the end go into the ⋯ menu, keeping their order, until the rest
    /// fit. The selected tab always shows, taking the last place when it would have gone. Widths are whole points.
    static func fit(natural: [Double], room: Double, minimum: Double, selected: Int?) -> Fit {
        let all = Array(natural.indices)
        guard !all.isEmpty else { return Fit(shown: [], widths: []) }
        let selected = selected.flatMap { natural.indices.contains($0) ? $0 : nil }
        func floors(_ shown: [Int]) -> Double { shown.reduce(0) { $0 + min(natural[$1], minimum) } }
        var shown = all
        var count = all.count
        while count > 1 {
            shown = Array(all.prefix(count))
            if let selected, !shown.contains(selected) { shown[shown.count - 1] = selected }
            if floors(shown) <= room { break }
            count -= 1
        }
        if count == 1 { shown = [selected ?? 0] }
        return Fit(shown: shown, widths: shrink(shown.map { natural[$0] }, room: room, minimum: minimum))
    }

    /// Widths that fit `room`: all natural when they fit, else every tab cut to one cap (never below its floor of
    /// `minimum` or its own width), the largest cap that fits.
    private static func shrink(_ natural: [Double], room: Double, minimum: Double) -> [Double] {
        let whole = natural.map { $0.rounded(.down) }
        guard whole.reduce(0, +) > room else { return whole }
        func widths(_ cap: Int) -> [Double] { whole.map { max(min($0, minimum.rounded(.down)), min($0, Double(cap))) } }
        // The largest whole cap that fits: the total grows with the cap.
        var low = 0
        var high = Int(whole.max() ?? 0)
        while low < high {
            let cap = (low + high + 1) / 2
            if widths(cap).reduce(0, +) <= room { low = cap } else { high = cap - 1 }
        }
        return widths(low)
    }

    static func startedFirst(_ a: SessionRecord, _ b: SessionRecord) -> Bool {
        (a.created, a.id) < (b.created, b.id)
    }

    // MARK: What a tab says

    /// The repo's tabs, each with its state from `states` (by session id; absent means idle).
    static func tabs(_ records: [SessionRecord], repo: String, current: String?, states: [String: NeedsYou.State],
                     now: Date = Date(), calendar: Calendar = .current) -> [Tab] {
        let titles = Dictionary(records.map { ($0.id, $0.displayTitle) }, uniquingKeysWith: { first, _ in first })
        return open(records, repo: repo, current: current).map { record in
            let state = states[record.id] ?? .idle
            return Tab(id: record.id, title: record.displayTitle, mark: mark(state), kind: kind(record),
                       tooltip: tooltip(record, state: state, parent: record.parentID.flatMap { titles[$0] }, now: now, calendar: calendar),
                       label: label(record, state: state))
        }
    }

    /// A tab's mark: working, needs you (the accent), ready or failed; quiet for idle and for a turn you stopped.
    static func mark(_ state: NeedsYou.State) -> Glim.State {
        Glim.state(state)
    }

    static func kind(_ record: SessionRecord) -> Kind {
        if record.isReadOnly { return .readOnly }
        return record.hasOwnWorkingCopy ? .ownBranch : .plain
    }

    /// One line each: the title; where it works when that is not the repo's folder; where it was split off from;
    /// what it is doing or waiting for; then when it was last used, how long it is and what it has cost.
    static func tooltip(_ record: SessionRecord, state: NeedsYou.State, parent: String? = nil, now: Date = Date(),
                        calendar: Calendar = .current) -> String {
        var lines = [record.displayTitle]
        if let ref = record.readOnlyRef {
            lines.append("Read-only: " + (record.author.map { "\($0)'s branch " } ?? "") + ref)
        } else if record.hasOwnWorkingCopy {
            lines.append("On its own branch" + (record.branch.map { " \($0)" } ?? "") + ", in a worktree")
        }
        if let parent { lines.append("Split off from “\(parent)”") }
        if !state.line.isEmpty { lines.append(state.line) }
        if record.turns > 0 {
            lines.append([record.detail(now: now, calendar: calendar), SessionCost.label(record.costUSD)].compactMap { $0 }.joined(separator: " · "))
        }
        return lines.joined(separator: "\n")
    }

    static func label(_ record: SessionRecord, state: NeedsYou.State) -> String {
        "Session: " + record.displayTitle + (state.line.isEmpty ? "" : ", " + state.line)
    }
}
