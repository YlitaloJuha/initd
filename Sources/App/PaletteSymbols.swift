import AppKit

/// The project's symbols in ⌘K, from the symbol index (Core/SymbolIndex.swift): under `@name` after the open file's
/// own (⌥⌘O opens the palette that way), and as their own section when searching everything, as JetBrains' Search
/// Everywhere lists symbols beside files.
enum ProjectSymbols {
    static let section = PaletteSection(id: "symbols", title: "Symbols", order: 70)

    /// Rows searched for at most; the palette shows a mode's section in full.
    static let shown = 60

    /// `@name`: the repo's declarations matching `filter`, without those in `excluding` (the open file, already
    /// listed above them).
    static func groups(_ filter: String, in repo: Repo, context: PaletteContext, excluding: String?) async -> [PaletteGroup<PaletteRow>] {
        let index = await SymbolIndexStore.shared.index(for: repo.url, skipping: context.skipping, maxAge: FileSource.maxAge)
        guard !Task.isCancelled else { return [] }
        let matches = index.search(filter, limit: shown + 20) { Task.isCancelled }.filter { $0.hit.path != excluding }
        let section = PaletteSection(id: "symbols", title: "Symbols", order: PaletteSection.outline.order + 1)
        let detail = "in " + repo.name
        guard !matches.isEmpty else { return [] }
        let rows = matches.prefix(shown).map { PaletteRow(item: item($0.hit, in: repo, section: section), titleMarks: $0.match.positions) }
        return [PaletteGroup(section: section, rows: Array(rows), detail: detail)]
    }

    static func item(_ hit: SymbolHit, in repo: Repo, section: PaletteSection = ProjectSymbols.section) -> PaletteItem {
        let url = repo.url.appendingPathComponent(hit.path)
        let place = "\(hit.path):\(hit.symbol.line)"
        let subtitle = hit.symbol.container.map { "\($0) · \(place)" } ?? place
        return PaletteItem(id: "symbol:\(url.path):\(hit.symbol.line):\(hit.symbol.name)", section: section, title: hit.symbol.name,
                           subtitle: subtitle, icon: .symbol(symbol(for: hit.symbol.kind)), monoSubtitle: true) {
            NotificationCenter.default.post(name: .openFile, object: url, userInfo: [
                "keep": true, PaletteOpen.lineKey: hit.symbol.line,
                NavigationKeys.column: hit.symbol.column, NavigationKeys.length: (hit.symbol.name as NSString).length,
            ])
        }
    }

    /// The icon of a kind of declaration: JetBrains' lettered squares where SF Symbols has them.
    static func symbol(for kind: CodeSymbol.Kind) -> String {
        switch kind {
        case .type: return "cube"
        case .function, .method: return "function"
        case .property, .field: return "p.square"
        case .variable: return "v.square"
        case .constant: return "c.square"
        case .enumCase: return "e.square"
        case .module: return "shippingbox"
        case .other: return "list.bullet"
        }
    }
}

/// The keys `.openFile` may carry for navigation: the caret lands on the name (column and length in UTF-16) once
/// the file has loaded. The window controller's navigation picks them up (MainWindowController+Navigation.swift).
enum NavigationKeys {
    static let column = "column"
    static let length = "length"
}

/// Symbols when searching everything: the best few, as their own section.
struct SymbolSource: PaletteSource {
    func items(for text: String, in context: PaletteContext) async -> [PaletteItem] {
        guard let repo = context.repo, text.count >= 2 else { return [] }
        // Only an index already built: a first build is started, but search everything never waits for it.
        guard let index = await SymbolIndexStore.shared.cached(for: repo.url, skipping: context.skipping) else {
            await SymbolIndexStore.shared.refresh(repo.url, context.skipping)
            return []
        }
        guard !Task.isCancelled else { return [] }
        return index.search(text, limit: PaletteRanking.limit(for: ProjectSymbols.section)) { Task.isCancelled }
            .map { ProjectSymbols.item($0.hit, in: repo) }
    }
}
