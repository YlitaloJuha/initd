import AppKit
import os

// What ⌘K can find, and the one protocol a new kind of result implements.
//
// ADDING A SOURCE (glossary terms, repo health, pull requests with facts, …)
//
//   1. Write one type that conforms to `PaletteSource`, in your area's own file:
//
//        struct GlossarySource: PaletteSource {
//            let terms: [Term]   // a snapshot, taken on the main thread when the palette opens
//            static let section = PaletteSection(id: "glossary", title: "Glossary", order: 80)
//
//            func items(for text: String, in context: PaletteContext) async -> [PaletteItem] {
//                terms.map { term in
//                    PaletteItem(id: "term:" + term.name, section: Self.section, title: term.name,
//                                subtitle: String(term.definition.prefix(60)), icon: .symbol("book.closed")) {
//                        NotificationCenter.default.post(name: .showTerm, object: term.name)
//                    }
//                }
//            }
//        }
//
//   2. Register it: add `GlossarySource(terms: glossary.terms)` to `paletteSources()` in
//      MainWindowController+Palette.swift (asked each time the palette opens), or call `palette.register(_:)` once.
//
// A source returns every row that might match, or prefilters a large list with `FuzzyMatch`; the palette then ranks
// all rows from all sources with the same rules (Core/PaletteRanking.swift), so a source never sorts its own rows.
// Sources run concurrently, off the main thread, and are cancelled when the text changes. Rows that arrive after the
// list is first shown (a slow source) are added below without moving anything.

/// One row in ⌘K.
struct PaletteItem {
    enum Style { case plain, mono, code }

    /// Stable across queries and launches: it keeps the selection while rows stream in and keys "recently used".
    let id: String
    let section: PaletteSection
    let title: String
    var subtitle = ""
    /// For files: the path relative to the repo. The name (the title) is matched first, then the folders.
    var path: String?
    var icon: PaletteIcon = .none
    /// The keys of its shortcut, drawn as keycaps: ["⇧", "⌘", "P"].
    var keys: [String] = []
    /// `mono` for branches and paths, `code` for lines of code.
    var style: Style = .plain
    /// The subtitle is a path or a branch name, not prose.
    var monoSubtitle = false
    /// Outline nesting, in `Metric.indent` steps.
    var indent = 0
    /// False for notes ("Type a line number") and commands that cannot run now: shown, never run.
    var enabled = true
    /// Counted as recently used when run.
    var remember = true
    let run: () -> Void

    init(id: String, section: PaletteSection, title: String, subtitle: String = "", path: String? = nil, icon: PaletteIcon = .none,
         keys: [String] = [], style: Style = .plain, monoSubtitle: Bool = false, indent: Int = 0, enabled: Bool = true, remember: Bool = true,
         run: @escaping () -> Void) {
        self.id = id
        self.section = section
        self.title = title
        self.subtitle = subtitle
        self.path = path
        self.icon = icon
        self.keys = keys
        self.style = style
        self.monoSubtitle = monoSubtitle
        self.indent = indent
        self.enabled = enabled
        self.remember = remember
        self.run = run
    }

    var candidate: PaletteCandidate { PaletteCandidate(id: id, section: section, title: title, path: path) }

    /// A line that says something about the search ("Searching…", "No matches"): never selected, never run.
    static func note(_ text: String, detail: String = "", section: PaletteSection) -> PaletteItem {
        PaletteItem(id: "note:" + section.id + ":" + text, section: section, title: text, subtitle: detail, icon: .symbol("info.circle"), enabled: false, remember: false) {}
    }
}

enum PaletteIcon {
    case none
    case symbol(String)
    /// A file, by its path: drawn by `PaletteIcons.file(_:)`.
    case file(String)
    /// The accent sparkle: asking Claude.
    case claude
}

/// What the palette knows about the window it opened over.
struct PaletteContext {
    /// The repo ⌘K searches and asks in.
    var repo: Repo?
    /// The file open in the reader, relative to the repo, for `:42` and `@`.
    var openFile: String?
    /// Folder and file names left out of searches (empty when the user shows skipped folders).
    var skipping: Set<String> = SkippedFolders.names
    /// Ids of recently used rows, most recent first.
    var recent: [String] = []

    /// Recently opened files of this repo, with their recency boosts.
    var recentFileBoosts: [String: Int] {
        guard let repo else { return [:] }
        var boosts: [String: Int] = [:]
        for (rank, id) in recent.enumerated() {
            guard let path = PaletteItems.repoPath(ofFileID: id, in: repo) else { continue }
            boosts[path] = PaletteRanking.boost(recency: rank)
        }
        return boosts
    }
}

/// One kind of thing ⌘K can find. See the guide at the top of this file.
protocol PaletteSource {
    /// Rows for this text (never empty: an empty query shows recent rows instead). Called off the main thread.
    func items(for text: String, in context: PaletteContext) async -> [PaletteItem]
}

/// The window controller the palette opens over.
protocol PaletteHost: AnyObject {
    var paletteContext: PaletteContext { get }
    /// The rows that are always there (screens, repos, branches, commands). Asked on the main thread at each open.
    func paletteItems() -> [PaletteItem]
    /// Sources searched as you type. Asked on the main thread at each open: take snapshots of main-thread state.
    func paletteSources() -> [PaletteSource]
    /// ⌘Return: send the typed text to Claude in the active repo.
    func paletteAsk(_ text: String)
}

/// The folders and files the file tree skips; ⌘K leaves them out of file and text searches too.
enum SkippedFolders {
    static let names: Set<String> = [".git", "node_modules", ".venv", "venv", "__pycache__", "build", "dist", "DerivedData", ".DS_Store", ".next", "target"]
}

// MARK: - Built-in sources

/// Files of the active repo, by fuzzy name and path, from the shared file index.
struct FileSource: PaletteSource {
    static let shown = PaletteRanking.limit(for: .files)

    func items(for text: String, in context: PaletteContext) async -> [PaletteItem] {
        guard let repo = context.repo else { return [] }
        let list = await FileIndexStore.shared.list(for: repo.url, skipping: context.skipping, maxAge: FileSource.maxAge)
        guard !Task.isCancelled else { return [] }
        return list.search(text, limit: Self.shown, boosts: context.recentFileBoosts) { Task.isCancelled }
            .map { PaletteItems.file($0.path, in: repo) }
    }

    /// An index older than this is rebuilt in the background when the palette opens; the old one serves meanwhile.
    static let maxAge: TimeInterval = 10
}

/// The rows the window controller lists at open (screens, repos, branches, commands).
struct FixedSource: PaletteSource {
    let rows: [PaletteItem]

    func items(for text: String, in context: PaletteContext) async -> [PaletteItem] { rows }
}

/// Open pull requests the Pull Requests tool window has already read (⌘K never calls GitHub itself). Return shows
/// one's details there.
struct PullRequestSource: PaletteSource {
    let requests: [PullRequest]
    let open: (PullRequest) -> Void

    func items(for text: String, in context: PaletteContext) async -> [PaletteItem] {
        requests.map { request in
            PaletteItem(id: "pr:" + request.id, section: .pullRequests, title: "#\(request.number) \(request.title)",
                        subtitle: "\(request.repoName) · \(request.author)", icon: .symbol("arrow.triangle.pull")) { open(request) }
        }
    }
}

// MARK: - Rows that several modes make

enum PaletteItems {
    /// A file row. Return opens it in the reader, at a line or a markdown heading when given.
    static func file(_ path: String, in repo: Repo, line: Int? = nil, anchor: String? = nil, title: String? = nil, subtitle: String? = nil,
                     section: PaletteSection = .files, id: String? = nil) -> PaletteItem {
        let url = repo.url.appendingPathComponent(path)
        let folder = (path as NSString).deletingLastPathComponent
        return PaletteItem(id: id ?? fileID(url), section: section, title: title ?? (path as NSString).lastPathComponent,
                           subtitle: subtitle ?? folder, path: title == nil ? path : nil, icon: .file(path), monoSubtitle: true) {
            open(url, line: line, anchor: anchor)
        }
    }

    static func fileID(_ url: URL) -> String { "file:" + url.standardizedFileURL.path }

    /// The path inside `repo` of a recent-file id, or nil when the file is elsewhere.
    static func repoPath(ofFileID id: String, in repo: Repo) -> String? {
        guard id.hasPrefix("file:") else { return nil }
        let absolute = String(id.dropFirst(5)), root = repo.url.standardizedFileURL.path + "/"
        return absolute.hasPrefix(root) ? String(absolute.dropFirst(root.count)) : nil
    }

    /// Posts `.openFile` with the agreed keys: `line` (1-based) or `anchor` (a markdown heading).
    static func open(_ url: URL, line: Int? = nil, anchor: String? = nil) {
        let info = PaletteOpen.userInfo(line: line, anchor: anchor)
        #if DEBUG
        // Readable with: log show --predicate 'subsystem == "dev.initd.palette"'
        let detail = (info ?? [:]).map { "\($0.key)=\($0.value)" }.sorted().joined(separator: " ")
        Logger(subsystem: "dev.initd.palette", category: "open").notice("openFile \(url.path, privacy: .public) \(detail, privacy: .public)")
        #endif
        NotificationCenter.default.post(name: .openFile, object: url, userInfo: info)
    }
}
