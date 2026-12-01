import AppKit

/// A row as shown: the item and which characters of its title and subtitle matched.
struct PaletteRow {
    let item: PaletteItem
    var titleMarks: [Int] = []
    var subtitleMarks: [Int] = []
}

/// What a search sends to the list: the first frame replaces what was there; later ones only add below it.
enum PaletteUpdate {
    case replace([PaletteGroup<PaletteRow>])
    case append([PaletteGroup<PaletteRow>])
}

/// Runs one query, off the main thread, and reports what it finds through `publish`. One run per keystroke; the
/// palette cancels the previous run when the text changes.
struct PaletteSearch {
    let text: String
    let query: PaletteQuery
    let context: PaletteContext
    let fixed: [PaletteItem]
    let sources: [PaletteSource]
    let publish: (PaletteUpdate) async -> Void

    /// How long the first frame waits for slow sources before it shows what it has.
    static let firstFrameWait: UInt64 = 120_000_000
    /// How long `#text` waits for typing to pause before it starts git.
    static let textSearchPause: UInt64 = 150_000_000

    func run() async {
        switch query {
        case .search(let words) where words.isEmpty: await publish(.replace(browse()))
        case .search(let words): await searchEverything(words)
        case .commands(let words): await publish(.replace(commands(words)))
        case .line(let file, let line): await publish(.replace(await self.line(file: file, line: line)))
        case .symbols(let file, let filter): await publish(.replace(await symbols(file: file, filter: filter)))
        case .text(let words): await searchText(words)
        }
    }

    // MARK: Nothing typed

    private func browse() -> [PaletteGroup<PaletteRow>] {
        var items = fixed
        // Recently opened files of this repo that still exist.
        if let repo = context.repo {
            for id in context.recent.prefix(PaletteRanking.recentKept) {
                guard let path = PaletteItems.repoPath(ofFileID: id, in: repo),
                      FileManager.default.fileExists(atPath: repo.url.appendingPathComponent(path).path) else { continue }
                items.append(PaletteItems.file(path, in: repo))
            }
        }
        let groups = PaletteRanking.browse(items.map(\.candidate), recent: context.recent) { section in
            section == .branches || section == .pullRequests ? 6 : Int.max
        }
        return groups.map { group in
            PaletteGroup(section: group.section, rows: group.rows.map { PaletteRow(item: items[$0]) })
        }
    }

    // MARK: Everything

    /// Asks every source at once. Whatever has answered after `firstFrameWait` (or when all have) is ranked together
    /// and shown; a source that answers later is ranked on its own and added below.
    private func searchEverything(_ words: String) async {
        let all: [PaletteSource] = [FixedSource(rows: fixed)] + sources
        await withTaskGroup(of: [PaletteItem]?.self) { group in
            for source in all {
                group.addTask { await source.items(for: words, in: context) }
            }
            group.addTask {
                try? await Task.sleep(nanoseconds: Self.firstFrameWait)
                return nil
            }
            var waiting = all.count
            var collected: [PaletteItem] = []
            var shown = false
            for await answer in group {
                guard !Task.isCancelled else { group.cancelAll(); return }
                if let items = answer {
                    waiting -= 1
                    if shown {
                        let late = rank(items, words, filesNote: await filesNote())
                        if !late.isEmpty { await publish(.append(late)) }
                    } else {
                        collected += items
                    }
                }
                if !shown, answer == nil || waiting == 0 {
                    shown = true
                    await publish(.replace(rank(collected, words, filesNote: await filesNote())))
                }
                if waiting == 0 {
                    group.cancelAll()
                    break
                }
            }
        }
    }

    private func rank(_ items: [PaletteItem], _ words: String, filesNote: String? = nil,
                      limit: @escaping (PaletteSection) -> Int = PaletteRanking.limit) -> [PaletteGroup<PaletteRow>] {
        let candidates = items.map(\.candidate)
        return PaletteRanking.rank(candidates, query: words, recent: context.recent, limit: limit).map { group in
            PaletteGroup(section: group.section, rows: group.rows.map { Self.row(items[$0.index], $0.match.positions) },
                         detail: group.section == .files ? filesNote : nil)
        }
    }

    /// Said beside the Files label when a giant repo has more files than the index keeps.
    private func filesNote() async -> String? {
        guard let repo = context.repo, let list = await FileIndexStore.shared.cached(for: repo.url, skipping: context.skipping),
              list.truncated else { return nil }
        return "first \(list.count.formatted()) of \(list.total.formatted()) files"
    }

    /// Splits match positions between the title and, for files matched in their folders, the subtitle (the folder).
    static func row(_ item: PaletteItem, _ positions: [Int]) -> PaletteRow {
        guard let path = item.path else { return PaletteRow(item: item, titleMarks: positions) }
        let nameStart = path.utf8.count - item.title.utf8.count
        return PaletteRow(item: item,
                          titleMarks: positions.filter { $0 >= nameStart }.map { $0 - nameStart },
                          subtitleMarks: positions.filter { $0 < nameStart - 1 })
    }

    // MARK: >commands

    private func commands(_ words: String) -> [PaletteGroup<PaletteRow>] {
        let items = fixed.filter { $0.section == .commands || $0.section == .screens }
        guard !words.isEmpty else {
            return PaletteRanking.browse(items.map(\.candidate), recent: []).map { group in
                PaletteGroup(section: group.section, rows: group.rows.map { PaletteRow(item: items[$0]) })
            }
        }
        return rank(items, words, limit: { _ in Int.max })
    }

    // MARK: :line

    private func line(file: String?, line: Int?) async -> [PaletteGroup<PaletteRow>] {
        let section = PaletteSection.lines
        guard let repo = context.repo else { return [note("Open a repo first", section)] }
        // "cart:42": the files matching the name, each opening at the line.
        if let file, !file.isEmpty {
            let list = await FileIndexStore.shared.list(for: repo.url, skipping: context.skipping, maxAge: FileSource.maxAge)
            let hits = list.search(file, limit: 8, boosts: context.recentFileBoosts) { Task.isCancelled }
            guard !hits.isEmpty else { return [note("No file matches “\(file)”", .files)] }
            let rows = hits.map { hit -> PaletteRow in
                let folder = (hit.path as NSString).deletingLastPathComponent
                let detail = [folder, line.map { "line \($0)" }].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
                let item = PaletteItems.file(hit.path, in: repo, line: line, subtitle: detail)
                return Self.row(item, hit.match.positions)
            }
            return [PaletteGroup(section: .files, rows: rows)]
        }
        guard let open = context.openFile else {
            return [note("Open a file first, or type its name before the colon, as in cart:12", section)]
        }
        let name = (open as NSString).lastPathComponent
        let url = repo.url.appendingPathComponent(open)
        let count = Self.lineCount(of: url)
        guard let line else {
            return [note("Type a line number", detail: count.map { "\(name) has \($0) lines" } ?? name, section)]
        }
        if let count, line > count {
            return [note("Line \(line) is past the end (\(count) lines)", detail: name, section)]
        }
        let item = PaletteItem(id: "line:\(url.path):\(line)", section: section, title: "Go to line \(line)", subtitle: name,
                               icon: .symbol("arrow.right.to.line"), remember: false) {
            PaletteItems.open(url, line: line)
        }
        return [PaletteGroup(section: section, rows: [PaletteRow(item: item)])]
    }

    static func lineCount(of url: URL) -> Int? {
        guard let data = try? Data(contentsOf: url, options: .mappedIfSafe) else { return nil }
        var lines = data.reduce(0) { $0 + ($1 == 10 ? 1 : 0) }
        if let last = data.last, last != 10 { lines += 1 }
        return lines
    }

    // MARK: @symbols

    /// Files larger than this are not outlined.
    static let outlineLimit = 2_000_000

    /// `@name` with no file named searches the open file and then the whole repo (PaletteSymbols.swift); `cart@name`
    /// searches that file only.
    private func symbols(file: String?, filter: String) async -> [PaletteGroup<PaletteRow>] {
        guard let repo = context.repo else { return [note("Open a repo first", .outline)] }
        guard file == nil, !filter.isEmpty || context.openFile == nil else { return await fileSymbols(file: file, filter: filter) }
        guard !filter.isEmpty else { return [note("Type a name to find it in \(repo.name)", .outline)] }
        // The open file's matches (not its "nothing matches" note), then the repo's.
        let here = context.openFile == nil ? [] : await fileSymbols(file: nil, filter: filter).filter { $0.rows.contains { $0.item.enabled } }
        let project = await ProjectSymbols.groups(filter, in: repo, context: context, excluding: here.isEmpty ? nil : context.openFile)
        if here.isEmpty, project.isEmpty { return [note("No symbol matches “\(filter)” in \(repo.name)", .outline)] }
        return here + project
    }

    private func fileSymbols(file: String?, filter: String) async -> [PaletteGroup<PaletteRow>] {
        guard let repo = context.repo else { return [note("Open a repo first", .outline)] }
        var path = context.openFile
        if let file, !file.isEmpty {
            let list = await FileIndexStore.shared.list(for: repo.url, skipping: context.skipping, maxAge: FileSource.maxAge)
            guard let best = list.search(file, limit: 1, boosts: context.recentFileBoosts).first else {
                return [note("No file matches “\(file)”", .outline)]
            }
            path = best.path
        }
        guard let path else { return [note("Open a file first, or type its name before the @, as in readme@", .outline)] }
        let url = repo.url.appendingPathComponent(path)
        let name = (path as NSString).lastPathComponent
        let markdown = Outline.isMarkdown(name)
        // The file's name goes in the label's note: the label itself is set in capitals.
        let section = PaletteSection(id: "outline", title: markdown ? "Headings" : "Symbols", order: PaletteSection.outline.order)
        func noted(_ group: PaletteGroup<PaletteRow>) -> PaletteGroup<PaletteRow> {
            var group = group
            group.detail = path
            return group
        }
        guard let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= Self.outlineLimit,
              let text = try? String(contentsOf: url, encoding: .utf8) else {
            return [noted(note("\(name) cannot be outlined", section))]
        }
        let outline = Outline.items(in: text, fileName: name)
        guard !outline.isEmpty else { return [noted(note(markdown ? "No headings in \(name)" : "No symbols found in \(name)", section))] }

        func item(_ entry: OutlineItem, indent: Int) -> PaletteItem {
            PaletteItem(id: "symbol:\(url.path):\(entry.line)", section: section, title: entry.title, subtitle: "line \(entry.line)",
                        icon: .symbol(Self.symbol(for: entry.kind)), indent: indent, remember: false) {
                markdown ? PaletteItems.open(url, anchor: entry.anchor) : PaletteItems.open(url, line: entry.line)
            }
        }
        guard !filter.isEmpty else {
            let top = outline.map(\.level).min() ?? 1
            return [PaletteGroup(section: section, rows: outline.map { PaletteRow(item: item($0, indent: min($0.level - top, 3))) }, detail: path)]
        }
        let pattern = FuzzyMatch.Pattern(filter)
        let matched = outline.compactMap { entry in FuzzyMatch.match(pattern, entry.title).map { (entry, $0) } }
            .sorted { a, b in
                if a.1.tier != b.1.tier { return a.1.tier > b.1.tier }
                if a.1.score != b.1.score { return a.1.score > b.1.score }
                return a.0.line < b.0.line
            }
        guard !matched.isEmpty else { return [noted(note("Nothing in \(name) matches “\(filter)”", section))] }
        return [PaletteGroup(section: section, rows: matched.map { PaletteRow(item: item($0.0, indent: 0), titleMarks: $0.1.positions) }, detail: path)]
    }

    static func symbol(for kind: OutlineItem.Kind) -> String {
        switch kind {
        case .heading: return "number"
        case .function: return "function"
        case .type: return "cube"
        case .other: return "list.bullet"
        }
    }

    // MARK: #text

    private func searchText(_ words: String) async {
        guard let repo = context.repo else {
            await publish(.replace([note("Open a repo first", .text)]))
            return
        }
        let section = PaletteSection(id: "text", title: "Text", order: PaletteSection.text.order)
        func found(_ count: Int) -> String {
            (count == 0 ? "no matches" : count == 1 ? "1 match" : "\(count) matches") + " in " + repo.name
        }
        guard words.count >= GitGrep.minimumLength else {
            await publish(.replace([note("Type at least two characters to search the text of \(repo.name)", section)]))
            return
        }
        await publish(.replace([PaletteGroup(section: section, rows: [], detail: "searching " + repo.name + "…")]))
        try? await Task.sleep(nanoseconds: Self.textSearchPause)
        guard !Task.isCancelled else { return }
        var count = 0
        var ending: PaletteItem?
        for await event in GitGrep.search(words, in: repo.url, skipping: context.skipping) {
            guard !Task.isCancelled else { return }
            switch event {
            case .hits(let hits):
                count += hits.count
                let rows = hits.map { hit -> PaletteRow in
                    let shown = GitGrep.excerpt(hit.text, matching: words)
                    let item = PaletteItems.file(hit.path, in: repo, line: hit.line, title: shown.text, subtitle: "\(hit.path):\(hit.line)",
                                                 section: section, id: "text:\(hit.path):\(hit.line)")
                    var styled = item
                    styled.style = .code
                    styled.remember = false
                    return PaletteRow(item: styled, titleMarks: shown.positions)
                }
                await publish(.append([PaletteGroup(section: section, rows: rows, detail: found(count))]))
            case .limitReached:
                ending = PaletteItem.note("Showing the first \(GitGrep.limit) matches", section: section)
            case .failed:
                ending = PaletteItem.note("Could not search \(repo.name)", section: section)
            }
        }
        guard !Task.isCancelled else { return }
        if count == 0, ending == nil { ending = PaletteItem.note("No matches for “\(words)” in \(repo.name)", section: section) }
        await publish(.append([PaletteGroup(section: section, rows: ending.map { [PaletteRow(item: $0)] } ?? [], detail: found(count))]))
    }

    private func note(_ text: String, detail: String = "", _ section: PaletteSection) -> PaletteGroup<PaletteRow> {
        PaletteGroup(section: section, rows: [PaletteRow(item: .note(text, detail: detail, section: section))])
    }
}
