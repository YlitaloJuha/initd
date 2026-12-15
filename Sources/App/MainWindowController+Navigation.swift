import AppKit

/// Code navigation without a language server, as JetBrains IDEs and Sublime Text do it from an index: go to
/// declaration (⌘B, F12, ⌘-click), find usages (⌥F7, the Usages tool window) and show usages (⌥⌘F7, a list at the
/// caret), go to symbol (⌥⌘O, ⌘K's `@`), recent files (⌘E) and recent locations (⇧⌘E). The rules are in Core:
/// `CodeSymbols` reads declarations, `SymbolIndex` keeps them per repo, `DefinitionRanking` chooses, `Usages` searches,
/// `RecentPlaces` remembers. Back (⌘[) returns from every jump.
///
/// Launch actions (each waits for the one before it, and for the file and the index where it needs them):
///   gotodef[:<path>:]<line>:<col>  the caret there, then ⌘B (`gotodef` alone: ⌘B where the caret is)
///   hoverlink:<line>:<col>     the ⌘-hover underline on the name there, as holding ⌘ over it shows
///   usages[:<word>]            ⌥F7 on the name at the caret, or on a word; `usagesreport:<file>` the list as text
///   usagenext[:<n>], usageprev ⌥⌘↓ and ⌥⌘↑
///   showusages                 ⌥⌘F7 at the caret
///   symbols:<text>             ⌥⌘O with the text typed
///   recent, recentlocations, recentchanged   ⌘E, ⇧⌘E, and ⇧⌘E pressed twice
///   quicklist:<file>           the list showing, as text; quicktype:<text>, quickdown[:<n>], quickreturn, quickclose
///   quicksnap:<file.png>, navsnap:<file.png>   the list, or the window, drawn into a file (while the display sleeps)
///   navopen:<path>:<line>      opens a file at a line, in turn; navtype:<text> types at the caret, in turn
///   navwait:<seconds>          the next step waits
///   navreport:<file>           the index of the repo in front: files, symbols, build and lookup times, and (once it has
///                              settled and been saved) whether it came from disk, time to the first index, the first
///                              refresh and the save. `-symbolIndexCold YES` never reads the saved index (a first launch)
///   indexbench:<folder>|<file> builds an index of any folder, saves and reads it back, and writes the timings (for big repos)
extension MainWindowController {
    // MARK: Wiring

    func wireNavigation() {
        let links = reader.document.links
        links.canFollow = { [weak self] name in self?.hasDefinition(name) ?? false }
        links.onFollow = { [weak self] range in self?.goToDefinition(at: range) }

        // Every caret move is a place you have been (merged with the places near it).
        let status = reader.onStatus
        reader.onStatus = { [weak self] selection, language in
            status?(selection, language)
            self?.notePlace(selection)
        }
        // A tab shown, a repo changed: the index catches up in the background, reading only what changed.
        let change = reader.onChange
        reader.onChange = { [weak self] in
            change?()
            self?.refreshSymbolIndex(maxAge: 10)
        }
        usages.open = { [weak self] hit in self?.openUsage(hit) }
        usages.rerun = { [weak self] in
            guard let self, let word = self.usages.report?.word else { return }
            self.findUsages(of: word)
        }
        // A symbol row from ⌘K lands the caret on the name once the file is shown.
        NotificationCenter.default.addObserver(forName: .openFile, object: nil, queue: .main) { [weak self] note in
            guard let self, let url = note.object as? URL, let column = note.userInfo?[NavigationKeys.column] as? Int,
                  let line = note.userInfo?[PaletteOpen.lineKey] as? Int else { return }
            let length = note.userInfo?[NavigationKeys.length] as? Int ?? 0
            self.selectWhenShown(path: ReaderPaths.normal(url.path), line: line, column: column, length: length)
        }
        // Claude's edits: those files are read again at once.
        NotificationCenter.default.addObserver(forName: .claudeChangedFiles, object: nil, queue: .main) { [weak self] note in
            guard let self, let urls = note.object as? [URL], let root = self.store.activeWorkingCopy?.url else { return }
            let skipping = self.navigationSkipping
            Task { @MainActor in
                await SymbolIndexStore.shared.update(root: root, skipping: skipping, files: urls.map { $0.standardizedFileURL.path })
                if let index = await SymbolIndexStore.shared.cached(for: root, skipping: skipping) { self.adopt(index, root) }
            }
        }
    }

    private var navigationSkipping: Set<String> { paletteContext.skipping }

    // MARK: The index

    /// Brings the index of the repo in front up to date in the background, at most once in `maxAge` seconds. The
    /// index in hand serves meanwhile. Each refresh lists the repo's files with git (untracked ones too), so not often.
    func refreshSymbolIndex(maxAge: TimeInterval = 5) {
        guard let root = store.activeWorkingCopy?.url else { return }
        if let index = navigation.index, !Self.same(index.root, root) { navigation.index = nil }
        guard !navigation.refreshing, navigation.index == nil || Date().timeIntervalSince(navigation.refreshedAt) > maxAge else { return }
        navigation.refreshing = true
        navigation.refreshedAt = Date()
        let skipping = navigationSkipping
        Task { @MainActor in
            // The index in memory, or the one saved at the last launch: usable at once while the refresh checks it.
            if let first = await SymbolIndexStore.shared.available(for: root, skipping: skipping) { self.adopt(first, root) }
            let fresh = await SymbolIndexStore.shared.refresh(root, skipping).value
            self.adopt(fresh, root)
            self.navigation.refreshing = false
        }
    }

    private func adopt(_ index: SymbolIndex, _ root: URL) {
        guard let current = store.activeWorkingCopy?.url, Self.same(current, root) else { return }
        navigation.index = index
    }

    private static func same(_ a: URL, _ b: URL) -> Bool { a.standardizedFileURL.path == b.standardizedFileURL.path }

    /// The index for a command: the one in hand (refreshed behind it), or the first build, waited for.
    func symbolIndex() async -> SymbolIndex? {
        guard let root = store.activeWorkingCopy?.url else { return nil }
        if let index = navigation.index, Self.same(index.root, root) {
            refreshSymbolIndex()
            return index
        }
        let index = await SymbolIndexStore.shared.index(for: root, skipping: navigationSkipping, maxAge: 10)
        adopt(index, root)
        return index
    }

    /// For ⌘-hover: a name declared in the repo or in the file in front (as it is now). A dictionary lookup.
    func hasDefinition(_ name: String) -> Bool {
        if navigation.index?.hasDefinition(name) == true { return true }
        return currentFileNames().contains(name)
    }

    private func currentFileNames() -> Set<String> {
        guard let tab = reader.active, tab.kind == .file, CodeLanguage.of(fileName: tab.name) != nil else { return [] }
        let text = reader.document.textView.string
        let key = "\(tab.path):\((text as NSString).length)"
        if let cached = navigation.fileNames, cached.key == key { return cached.names }
        let names = Set(CodeSymbols.symbols(in: text, fileName: tab.name, locals: true).map(\.name))
        navigation.fileNames = (key, names)
        return names
    }

    // MARK: Go to declaration

    /// Navigate ▸ Go to Declaration (⌘B, F12): the name at the caret.
    @objc func goToDeclaration(_ sender: Any?) {
        guard let (name, range) = reader.document.nameAtCaret else { return NSSound.beep() }
        goToDefinition(name: name, range: range)
    }

    /// ⌘-click on a name.
    func goToDefinition(at range: NSRange) {
        let text = reader.document.textView.string as NSString
        guard NSMaxRange(range) <= text.length else { return }
        reader.document.textView.setSelectedRange(NSRange(location: range.location, length: 0))
        goToDefinition(name: text.substring(with: range), range: range)
    }

    /// A declaration in the file itself wins (its text as it is now, locals too, the nearest above first); else the
    /// index's, in the file's own language and nearest folder first. One jumps; several offer a choice at the name;
    /// on the declaration itself, its usages show instead, as in JetBrains IDEs.
    func goToDefinition(name: String, range: NSRange) {
        guard let repo = store.activeWorkingCopy, let tab = reader.active, tab.kind == .file else { return }
        let text = reader.document.textView.string as NSString
        let path = ReaderPaths.relative(tab.path, to: ReaderPaths.normal(repo.url.path)) ?? tab.path
        let line = reader.document.line(of: range.location)
        let column = range.location - FileViewController.start(ofLine: line, in: text)
        let language = CodeLanguage.of(fileName: tab.name)
        let own = language == nil ? [] : CodeSymbols.symbols(in: text as String, fileName: tab.name, locals: true)
        if own.contains(where: { $0.name == name && $0.line == line && $0.column == column }) {
            showUsages(name: name, range: range)
            return
        }
        if let language, let nearest = DefinitionRanking.local(name, in: own, path: path, language: language, before: line).first {
            jump(to: nearest, in: repo, keep: true)
            return
        }
        Task { @MainActor in
            let index = await self.symbolIndex()
            let found = DefinitionRanking.rank((index?.definitions(of: name) ?? []).filter { $0.path != path }, from: path)
            switch found.count {
            case 0: self.say("No declaration of \(name) in \(repo.name)", title: "Go to declaration", at: range)
            case 1: self.jump(to: found[0], in: repo, keep: true)
            default: self.chooseDefinition(name, among: found, in: repo, at: range)
            }
        }
    }

    /// Opens a declaration with the caret on its name. A jump within the file in front is a step Back undoes too.
    func jump(to hit: SymbolHit, in repo: Repo, keep: Bool) {
        let path = ReaderPaths.normal(repo.url.appendingPathComponent(hit.path).path)
        if reader.active?.path == path { reader.mutate { $0.remember() } }
        open(path, keep: keep, line: hit.symbol.line)
        selectWhenShown(path: path, line: hit.symbol.line, column: hit.symbol.column, length: (hit.symbol.name as NSString).length)
    }

    /// Puts the caret on a name once its file is the one shown (it may still be loading), and gives the editor the keys.
    func selectWhenShown(path: String, line: Int, column: Int, length: Int, waited: TimeInterval = 0) {
        let id = ReaderTab.id(.file, path)
        if reader.loaded?.id == id, reader.active?.id == id, reader.document.showsCode {
            reader.document.selectName(line: line, column: column, length: length)
            window?.makeFirstResponder(reader.document.textView)
            return
        }
        guard waited < 5 else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in
            self?.selectWhenShown(path: path, line: line, column: column, length: length, waited: waited + 0.05)
        }
    }

    /// Several declarations: a list under the name, each with its line of code, best first.
    private func chooseDefinition(_ name: String, among hits: [SymbolHit], in repo: Repo, at range: NSRange) {
        let anchor = reader.document.screenRect(of: range)
        Task { @MainActor [weak self] in
            guard let self else { return }
            let lines = await self.lineTexts(hits.map { (ReaderPaths.normal(repo.url.appendingPathComponent($0.path).path), $0.symbol.line) })
            let rows = zip(hits, lines).map { hit, line -> PaletteRow in
                let text = line ?? hit.symbol.name
                let item = PaletteItem(id: "declaration:\(hit.path):\(hit.symbol.line)", section: ProjectSymbols.section, title: text,
                                       subtitle: "\(hit.path):\(hit.symbol.line)", icon: .symbol(ProjectSymbols.symbol(for: hit.symbol.kind)),
                                       style: .code, monoSubtitle: true, remember: false) { [weak self] in self?.jump(to: hit, in: repo, keep: true) }
                return PaletteRow(item: item, titleMarks: Self.marks(of: name, in: text))
            }
            QuickList.shared.show("declarations", title: "Choose the declaration of \(name)", symbol: "arrow.turn.down.right",
                                  groups: [QuickList.Group(title: "", detail: nil, rows: rows)], placement: self.placement(anchor))
        }
    }

    /// A short message at the name, in the same list (Escape or any click closes it).
    private func say(_ message: String, title: String, at range: NSRange?) {
        let anchor = range.flatMap { reader.document.screenRect(of: $0) }
        QuickList.shared.show("message", title: title, symbol: "info.circle",
                              groups: [QuickList.Group(title: "", detail: nil, rows: [PaletteRow(item: .note(message, section: ProjectSymbols.section))])],
                              placement: placement(anchor))
    }

    private func placement(_ anchor: NSRect?) -> QuickList.Placement {
        anchor.map { .below($0, window) } ?? .centred(window)
    }

    /// The UTF-8 offsets of the first whole-word `name` in `text`, for marking it in a row.
    static func marks(of name: String, in text: String) -> [Int] {
        guard let column = Usages.columns(of: name, in: text).first else { return [] }
        let start = (text as NSString).substring(to: column).utf8.count
        return Array(start..<start + name.utf8.count)
    }

    /// Lines of files, trimmed (unsaved edits of open files included), read off the main thread.
    func lineTexts(_ places: [(path: String, line: Int)]) async -> [String?] {
        var open: [String: String] = [:]
        for place in places where open[place.path] == nil {
            if let text = reader.openText(place.path)?.text { open[place.path] = text }
        }
        let known = open
        return await Task.detached(priority: .userInitiated) {
            var files: [String: [Substring]] = [:]
            var texts: [String: String] = known
            return places.map { place -> String? in
                if files[place.path] == nil {
                    if texts[place.path] == nil { texts[place.path] = (try? String(contentsOfFile: place.path, encoding: .utf8)) ?? "" }
                    files[place.path] = texts[place.path]!.split(separator: "\n", omittingEmptySubsequences: false)
                }
                guard let lines = files[place.path], place.line >= 1, place.line <= lines.count else { return nil }
                let line = lines[place.line - 1].trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "\r"))
                return line.isEmpty ? nil : String(line.prefix(200))
            }
        }.value
    }

    // MARK: Usages

    /// Navigate ▸ Find Usages (⌥F7): the name at the caret, in the Usages tool window.
    @objc func findUsages(_ sender: Any?) {
        guard let (name, _) = reader.document.nameAtCaret else { return NSSound.beep() }
        findUsages(of: name)
    }

    func findUsages(of name: String) {
        guard let repo = store.activeWorkingCopy else { return }
        // The window shows a rename's preview while one is open: a new search takes its place.
        if rename.showsPreview { rename.close() }
        usages.begin(name)
        showTool(.usages)
        Task { @MainActor in
            let report = await self.searchUsages(name, in: repo)
            guard self.usages.searching == name else { return } // a newer search took over
            self.usages.finish(report)
        }
    }

    /// Navigate ▸ Show Usages (⌥⌘F7): the same search as a list at the caret.
    @objc func showUsagesPopup(_ sender: Any?) {
        guard let (name, range) = reader.document.nameAtCaret else { return NSSound.beep() }
        showUsages(name: name, range: range)
    }

    func showUsages(name: String, range: NSRange?) {
        guard let repo = store.activeWorkingCopy else { return }
        let anchor = range.flatMap { reader.document.screenRect(of: $0) }
        Task { @MainActor [weak self] in
            guard let self else { return }
            let report = await self.searchUsages(name, in: repo)
            // One list, in the Usages window's order (declarations first); each line says its file, as JetBrains' popup does.
            let rows = report.hits.map { hit -> PaletteRow in
                let text = hit.text.trimmingCharacters(in: .whitespaces)
                let item = PaletteItem(id: "usage:\(hit.path):\(hit.line)", section: ProjectSymbols.section, title: text,
                                       subtitle: "\(hit.path):\(hit.line)" + (hit.isDefinition ? " · declaration" : ""),
                                       style: .code, monoSubtitle: true, remember: false) { [weak self] in self?.openUsage(hit, word: name) }
                return PaletteRow(item: item, titleMarks: Self.marks(of: name, in: text))
            }
            let groups = rows.isEmpty ? [] : [QuickList.Group(title: "", detail: nil, rows: rows)]
            let title = report.count == 0 ? "Usages of \(name)" : "Usages of \(name): \(UsagesPanel.counted(report))"
            if groups.isEmpty {
                self.say(report.failed ? "Could not search \(repo.name)" : "No usages of \(name) in \(repo.name)", title: title, at: range)
            } else {
                QuickList.shared.show("usages", title: title, symbol: "text.magnifyingglass", groups: groups, placement: self.placement(anchor),
                                      note: "⌥F7 keeps them in the Usages window")
            }
        }
    }

    func searchUsages(_ name: String, in repo: Repo) async -> UsageReport {
        let index = await symbolIndex()
        let definitions = index?.definitions(of: name) ?? []
        let current = reader.active.flatMap { ReaderPaths.relative($0.path, to: ReaderPaths.normal(repo.url.path)) }
        let skipping = navigationSkipping
        let root = repo.url
        return await Task.detached(priority: .userInitiated) {
            Usages.search(name, in: root, skipping: skipping, definitions: definitions, current: current)
        }.value
    }

    /// A line from the usages: its file in the preview tab (clicking through usages does not pile up tabs), the
    /// caret on the name.
    func openUsage(_ hit: UsageHit, word: String? = nil) {
        guard let repo = store.activeWorkingCopy else { return }
        let path = ReaderPaths.normal(repo.url.appendingPathComponent(hit.path).path)
        if reader.active?.path == path { reader.mutate { $0.remember() } }
        open(path, keep: false, line: hit.line)
        let length = ((word ?? usages.report?.word ?? "") as NSString).length
        selectWhenShown(path: path, line: hit.line, column: hit.column, length: length)
    }

    @objc func nextUsage(_ sender: Any?) { if !usages.step(1) { NSSound.beep() } }
    @objc func previousUsage(_ sender: Any?) { if !usages.step(-1) { NSSound.beep() } }

    // MARK: Go to symbol

    /// Navigate ▸ Go to Symbol (⌥⌘O): ⌘K's `@`, which lists the open file's symbols, then the repo's as you type.
    @objc func goToSymbol(_ sender: Any?) {
        refreshSymbolIndex()
        palette.show(over: window, query: "@")
    }

    // MARK: Recent files and places

    /// The palette's list of recently used rows (its files are what ⌘E lists).
    private static let paletteRecentKey = "paletteRecent"

    /// Navigate ▸ Recent Files (⌘E): the files opened lately, the one before this selected, so ⌘E Return goes back.
    @objc func showRecentFiles(_ sender: Any?) {
        guard let repo = store.activeWorkingCopy else { return }
        let root = ReaderPaths.normal(repo.url.path)
        let paths = RecentFiles.paths(recent: UserDefaults.standard.stringArray(forKey: Self.paletteRecentKey) ?? [], root: root,
                                      openTabs: reader.state.tabs.filter { $0.kind == .file }.map(\.path),
                                      exists: { FileManager.default.fileExists(atPath: $0) })
        let rows = paths.compactMap { absolute -> PaletteRow? in
            guard let relative = ReaderPaths.relative(absolute, to: root) else { return nil }
            let folder = (relative as NSString).deletingLastPathComponent
            let unsaved = reader.openText(absolute)?.unsaved == true
            let item = PaletteItem(id: PaletteItems.fileID(URL(fileURLWithPath: absolute)), section: .recent, title: (relative as NSString).lastPathComponent,
                                   subtitle: unsaved ? (folder.isEmpty ? "unsaved" : folder + " · unsaved") : folder, path: relative,
                                   icon: .file(relative), monoSubtitle: true, remember: false) {
                NotificationCenter.default.post(name: .openFile, object: URL(fileURLWithPath: absolute), userInfo: ["keep": true])
            }
            return PaletteRow(item: item)
        }
        QuickList.shared.show("recent", title: "Recent files", symbol: "clock", groups: [QuickList.Group(title: "", detail: nil, rows: rows)],
                              placement: .centred(window), select: RecentFiles.initialSelection(paths, front: reader.active?.path))
    }

    /// Navigate ▸ Recent Locations (⇧⌘E): the places the caret has been, each with its line of code. Pressed again
    /// while it shows, only the places where text was changed.
    @objc func showRecentLocations(_ sender: Any?) {
        guard let repo = store.activeWorkingCopy else { return }
        if QuickList.shared.isVisible, QuickList.shared.name == "locations" { navigation.changedOnly.toggle() } else { navigation.changedOnly = false }
        var places = recentPlaces(repo)
        places.removeMissing { FileManager.default.fileExists(atPath: $0) }
        navigation.places[repo.url.path] = places
        var here: (path: String, line: Int)?
        if let tab = reader.active, tab.kind == .file, reader.document.showsCode {
            here = (tab.path, reader.document.line(of: reader.document.textView.selectedRange().location))
        }
        let list = places.list(editedOnly: navigation.changedOnly, excluding: here)
        let changedOnly = navigation.changedOnly
        let root = ReaderPaths.normal(repo.url.path)
        Task { @MainActor [weak self] in
            guard let self else { return }
            let lines = await self.lineTexts(list.map { ($0.path, $0.line) })
            let rows = zip(list, lines).map { place, line -> PaletteRow in
                let relative = ReaderPaths.relative(place.path, to: root) ?? place.path
                let where_ = "\((place.path as NSString).lastPathComponent):\(place.line)" + (place.edited ? " · changed" : "")
                let item = PaletteItem(id: "place:\(place.path):\(place.line)", section: .recent, title: line ?? "(blank line)", subtitle: where_,
                                       path: nil, icon: .file(relative), style: .code, monoSubtitle: true, remember: false) { [weak self] in
                    self?.openPlace(place)
                }
                return PaletteRow(item: item)
            }
            QuickList.shared.show("locations", title: changedOnly ? "Recently changed locations" : "Recent locations",
                                  symbol: "clock.arrow.circlepath", groups: [QuickList.Group(title: "", detail: nil, rows: rows)], placement: .centred(self.window),
                                  note: changedOnly ? "⇧⌘E again for every place" : "⇧⌘E again for changed places only")
        }
    }

    private func openPlace(_ place: RecentPlace) {
        if reader.active?.path == place.path { reader.mutate { $0.remember() } }
        open(place.path, keep: true, line: place.line)
    }

    /// Opens a file at a line the way every other open does (`.openFile`), so it counts as a recent file for ⌘E and ⌘K.
    private func open(_ path: String, keep: Bool, line: Int) {
        NotificationCenter.default.post(name: .openFile, object: URL(fileURLWithPath: path), userInfo: ["keep": keep, PaletteOpen.lineKey: line])
    }

    private static func placesKey(_ repo: Repo) -> String { "recentPlaces:" + repo.url.standardizedFileURL.path }

    private func recentPlaces(_ repo: Repo) -> RecentPlaces {
        if let places = navigation.places[repo.url.path] { return places }
        let saved = UserDefaults.standard.data(forKey: Self.placesKey(repo)).flatMap { try? JSONDecoder().decode(RecentPlaces.self, from: $0) } ?? RecentPlaces()
        navigation.places[repo.url.path] = saved
        return saved
    }

    /// The caret rests somewhere in code: a place you have been. Typing there (the text's length changed since the
    /// caret last moved in that file) marks it changed.
    private func notePlace(_ selection: TextSelection?) {
        guard let selection, let tab = reader.active, tab.kind == .file, reader.document.showsCode, let repo = store.activeWorkingCopy else { return }
        let length = reader.document.textView.textStorage?.length ?? 0
        let edited = navigation.lastLength[tab.path].map { $0 != length } ?? false
        navigation.lastLength[tab.path] = length
        var places = recentPlaces(repo)
        places.note(path: tab.path, line: selection.line, edited: edited)
        navigation.places[repo.url.path] = places
        // Saved once the caret settles, not at every move.
        navigation.saveWork?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let places = self?.navigation.places[repo.url.path], let data = try? JSONEncoder().encode(places) else { return }
            UserDefaults.standard.set(data, forKey: Self.placesKey(repo))
        }
        navigation.saveWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 1, execute: work)
    }

    // MARK: Menu enabling

    /// Navigation's part of `validateMenuItem`; nil for items that are not navigation's.
    func validateNavigationMenuItem(_ item: NSMenuItem) -> Bool? {
        switch item.action {
        case #selector(goToDeclaration(_:)), #selector(findUsages(_:)), #selector(showUsagesPopup(_:)):
            return main.overlay == nil && store.editorFolder != nil && main.visible.reader && reader.document.nameAtCaret != nil
        case #selector(nextUsage(_:)), #selector(previousUsage(_:)):
            return usages.canStep
        case #selector(goToSymbol(_:)), #selector(showRecentFiles(_:)), #selector(showRecentLocations(_:)):
            return store.activeWorkingCopy != nil
        default:
            return nil
        }
    }

    // MARK: Launch actions

    /// Runs after the step before it has finished.
    private func queueNavigationStep(_ step: @escaping @MainActor () async -> Void) {
        let previous = navigation.steps
        navigation.steps = Task { @MainActor in
            await previous?.value
            await step()
        }
    }

    /// Waits (up to ten seconds) until code is shown in the editor, loaded.
    @MainActor private func codeShown() async {
        for _ in 0..<100 {
            if let tab = reader.active, reader.loaded?.id == tab.id, reader.document.showsCode { return }
            try? await Task.sleep(nanoseconds: 100_000_000)
        }
    }

    /// The caret at a line and column (1-based) of the file in front.
    private func placeCaret(line: Int, column: Int) {
        let text = reader.document.textView.string as NSString
        let start = FileViewController.start(ofLine: line, in: text)
        reader.document.textView.setSelectedRange(NSRange(location: min(start + max(0, column - 1), text.length), length: 0))
        reader.document.textView.scrollRangeToVisible(reader.document.textView.selectedRange())
        window?.makeFirstResponder(reader.document.textView)
    }

    func navigationLaunchAction(_ name: String, _ argument: String) -> Bool {
        let numbers = argument.split(separator: ":").compactMap { Int($0) }
        switch name {
        case "gotodef":
            // "gotodef:src/a.ts:4:18", "gotodef:4:18" or "gotodef".
            let parts = argument.split(separator: ":").map(String.init)
            if parts.count == 3, let repo = store.activeWorkingCopy {
                NotificationCenter.default.post(name: .openFile, object: repo.url.appendingPathComponent(parts[0]), userInfo: ["keep": true])
            }
            let place = parts.count >= 2 ? (Int(parts[parts.count - 2]), Int(parts[parts.count - 1])) : (nil, nil)
            queueNavigationStep {
                await self.codeShown()
                if let line = place.0, let column = place.1 { self.placeCaret(line: line, column: column) }
                _ = await self.symbolIndex()
                self.goToDeclaration(nil)
                // The jump, or the list of declarations, lands a moment later (the lines are read off the main thread).
                try? await Task.sleep(nanoseconds: 1_500_000_000)
            }
        case "hoverlink":
            queueNavigationStep {
                await self.codeShown()
                _ = await self.symbolIndex()
                guard numbers.count == 2 else { return }
                self.placeCaret(line: numbers[0], column: numbers[1])
                if let (name, range) = self.reader.document.nameAtCaret, self.hasDefinition(name) {
                    self.reader.document.textView.setSelectedRange(NSRange(location: range.location, length: 0))
                    self.reader.document.links.show(range)
                }
            }
        case "usages":
            queueNavigationStep {
                if argument.isEmpty {
                    await self.codeShown()
                    self.findUsages(nil)
                } else {
                    self.findUsages(of: argument)
                }
                for _ in 0..<100 where self.usages.searching != nil { try? await Task.sleep(nanoseconds: 100_000_000) }
            }
        case "usagenext", "usageprev":
            queueNavigationStep {
                for _ in 0..<max(1, Int(argument) ?? 1) { self.usages.step(name == "usagenext" ? 1 : -1) }
                try? await Task.sleep(nanoseconds: 500_000_000)
            }
        case "usagesreport":
            queueNavigationStep { try? self.usages.reportText().write(toFile: argument, atomically: true, encoding: .utf8) }
        case "showusages":
            queueNavigationStep {
                await self.codeShown()
                self.showUsagesPopup(nil)
                try? await Task.sleep(nanoseconds: 800_000_000)
            }
        case "symbols":
            queueNavigationStep {
                _ = await self.symbolIndex()
                self.palette.show(over: self.window, query: "@" + argument)
            }
        case "recent":
            queueNavigationStep { self.showRecentFiles(nil) }
        case "recentlocations", "recentchanged":
            // "recentchanged" is ⇧⌘E pressed again: once more if the list shows already, twice if not.
            queueNavigationStep {
                let showing = QuickList.shared.isVisible && QuickList.shared.name == "locations"
                if name == "recentlocations" || !showing {
                    self.showRecentLocations(nil)
                    try? await Task.sleep(nanoseconds: 400_000_000)
                }
                if name == "recentchanged" { self.showRecentLocations(nil) }
                try? await Task.sleep(nanoseconds: 400_000_000)
            }
        case "quicklist":
            queueNavigationStep { try? QuickList.shared.report().write(toFile: argument, atomically: true, encoding: .utf8) }
        case "quicksnap":
            queueNavigationStep { QuickList.shared.snapshot(to: argument) }
        case "navsnap":
            // "navsnap:<file.png>": the window drawn into a file, in turn (the `snapshot` action, without its own delay).
            queueNavigationStep {
                guard let frame = self.window?.contentView?.superview, let rep = frame.bitmapImageRepForCachingDisplay(in: frame.bounds) else { return }
                frame.cacheDisplay(in: frame.bounds, to: rep)
                try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: argument))
            }
        case "quicktype":
            queueNavigationStep { QuickList.shared.type(argument) }
        case "quickdown":
            queueNavigationStep { for _ in 0..<max(1, Int(argument) ?? 1) { QuickList.shared.perform(.down) } }
        case "quickreturn":
            queueNavigationStep {
                QuickList.shared.perform(.open)
                try? await Task.sleep(nanoseconds: 800_000_000)
            }
        case "quickclose":
            queueNavigationStep { QuickList.shared.close() }
        case "navopen":
            // "navopen:<path>:<line>": opens a file at a line, in turn, and waits until it shows.
            guard let colon = argument.lastIndex(of: ":"), let line = Int(argument[argument.index(after: colon)...]),
                  let repo = store.activeWorkingCopy else { return true }
            let path = ReaderPaths.normal(repo.url.appendingPathComponent(String(argument[..<colon])).path)
            queueNavigationStep {
                self.open(path, keep: true, line: line)
                await self.codeShown()
                try? await Task.sleep(nanoseconds: 300_000_000)
                self.placeCaret(line: line, column: 1)
            }
        case "navtype":
            // "navtype:<text>": types at the caret of the file in front, in turn (a changed place for ⇧⌘E).
            queueNavigationStep {
                await self.codeShown()
                let text = self.reader.document.textView
                text.insertText(argument, replacementRange: text.selectedRange())
                try? await Task.sleep(nanoseconds: 300_000_000)
            }
        case "navwait":
            queueNavigationStep { try? await Task.sleep(nanoseconds: UInt64((Double(argument) ?? 1) * 1_000_000_000)) }
        case "navreport":
            queueNavigationStep { await self.writeNavigationReport(to: argument) }
        case "indexbench":
            let bits = argument.split(separator: "|", maxSplits: 1).map(String.init)
            guard bits.count == 2 else { return true }
            queueNavigationStep { await Self.benchmarkIndex(of: URL(fileURLWithPath: bits[0]), to: bits[1]) }
        default:
            return false
        }
        return true
    }

    /// The index of the repo in front, and how fast it answers; then where it came from at launch (the saved index or
    /// a build), how long until one was in hand, its first refresh and its save. Waits (up to two minutes) for the
    /// index to settle and be saved first, so the numbers are whole.
    @MainActor private func writeNavigationReport(to path: String) async {
        guard let root = store.activeWorkingCopy?.url, await symbolIndex() != nil else { return }
        let skipping = navigationSkipping
        for _ in 0..<1_200 {
            let report = await SymbolIndexStore.shared.report(for: root, skipping: skipping)
            if let report, !report.busy, !report.unsaved, report.firstRefresh != nil { break }
            try? await Task.sleep(nanoseconds: 100_000_000)
        }
        guard let index = await SymbolIndexStore.shared.cached(for: root, skipping: skipping) else { return }
        let persisted = await SymbolIndexStore.shared.report(for: root, skipping: skipping)
        let names = ["lineTotal", "Cart", "batchTotal7", "nothingNamedThis"]
        let started = Date()
        for _ in 0..<1_000 { for name in names { _ = index.definitions(of: name) } }
        let lookup = Date().timeIntervalSince(started) / 4_000
        let searchStart = Date()
        let found = index.search("bt7", limit: 50)
        let search = Date().timeIntervalSince(searchStart)
        let lines = [
            "root: \(index.root.lastPathComponent)",
            "files indexed: \(index.files.count), read in the last build: \(index.filesRead), symbols: \(index.symbolCount)",
            String(format: "last build: %.0f ms", index.buildSeconds * 1000),
            String(format: "definitions(of:) lookup: %.4f ms", lookup * 1000),
            String(format: "fuzzy search “bt7”: %.2f ms, %d results, first %@", search * 1000, found.count, found.first?.hit.symbol.name ?? "-"),
            "lineTotal: " + DefinitionRanking.rank(index.definitions(of: "lineTotal"), from: "src/components/Cart.tsx").map { "\($0.path):\($0.symbol.line)" }.joined(separator: ", "),
        ] + (persisted.map(Self.persistenceLines) ?? [])
        try? (lines.joined(separator: "\n") + "\n").write(toFile: path, atomically: true, encoding: .utf8)
    }

    /// The saved index's part of the report.
    private static func persistenceLines(_ report: SymbolIndexStore.Report) -> [String] {
        func ms(_ seconds: Double) -> String { String(format: "%.0f ms", seconds * 1000) }
        func mb(_ bytes: Int) -> String { String(format: "%.1f MB", Double(bytes) / 1_048_576) }
        var lines: [String] = []
        if let load = report.load {
            if let rejection = load.rejection {
                lines.append("saved index: not used, \(rejection.rawValue)" + (load.bytes > 0 ? " (\(mb(load.bytes)), deleted)" : ""))
            } else {
                let age = load.savedAt.map { " saved " + RelativeDateTimeFormatter().localizedString(for: $0, relativeTo: Date()) } ?? ""
                lines.append("saved index: read from disk\(age): \(mb(load.bytes)) in \(ms(load.seconds)) (read \(ms(load.readSeconds)), decode \(ms(load.decodeSeconds)), name tables \(ms(load.tableSeconds)))")
            }
        } else {
            lines.append("saved index: not read (-symbolIndexCold, or no data folder)")
        }
        if let asked = report.askedAt, let ready = report.readyAt {
            var line = "first index in hand: \(ms(ready.timeIntervalSince(asked))) after it was asked for, " + (report.readyFromDisk ? "the saved one" : "built from nothing")
            if let launched = Self.processStart { line += "; \(ms(ready.timeIntervalSince(launched))) after launch" }
            lines.append(line)
        }
        if let refresh = report.firstRefresh {
            let c = refresh.changes
            lines.append("first refresh: \(ms(refresh.listSeconds + refresh.buildSeconds)) (git listing \(ms(refresh.listSeconds)), build \(ms(refresh.buildSeconds))): "
                + "read \(refresh.filesRead); kept \(c.reused), changed \(c.changed), new \(c.added), dropped \(c.dropped)")
        }
        if let save = report.lastSave {
            if let failure = save.failure {
                lines.append("saved: no, \(failure)")
            } else {
                lines.append("saved: \(mb(save.bytes)) in \(ms(save.seconds)) (encode \(ms(save.encodeSeconds)), write \(ms(save.writeSeconds))); saves since launch: \(report.saves)")
            }
        } else {
            lines.append("saved: nothing to save since launch")
        }
        return lines
    }

    /// When this process started, from the kernel.
    private static let processStart: Date? = {
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        var name: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        guard sysctl(&name, u_int(name.count), &info, &size, nil, 0) == 0 else { return nil }
        let start = info.kp_proc.p_un.__p_starttime
        return Date(timeIntervalSince1970: Double(start.tv_sec) + Double(start.tv_usec) / 1_000_000)
    }()

    /// Builds an index of any folder twice (from nothing, then again with nothing changed), saves it and reads it
    /// back as a launch would (into a scratch folder, not the app's saved indexes), and writes the timings.
    private static func benchmarkIndex(of root: URL, to path: String) async {
        let report: String = await Task.detached(priority: .userInitiated) {
            func ms(_ seconds: Double) -> String { String(format: "%.0f ms", seconds * 1000) }
            let skipping = SkippedFolders.names
            let listStart = Date()
            let list = FileList.load(root: root, skipping: skipping)
            let listing = Date().timeIntervalSince(listStart)
            let first = SymbolIndex.build(root: root, paths: list.paths)
            let second = SymbolIndex.build(root: root, paths: list.paths, previous: first)
            let lookupStart = Date()
            for _ in 0..<10_000 { _ = first.definitions(of: "init") }
            let lookup = Date().timeIntervalSince(lookupStart) / 10_000
            let searchStart = Date()
            let found = first.search("vwc", limit: 50)
            let search = Date().timeIntervalSince(searchStart)

            let disk = SymbolIndexDisk(folder: FileManager.default.temporaryDirectory.appendingPathComponent("initd-indexbench-\(UUID().uuidString)"))
            defer { try? FileManager.default.removeItem(at: disk.folder) }
            let saved = disk.save(first, skipping: skipping)
            let loaded = disk.load(root: root, skipping: skipping)
            let checked = loaded.index.map { SymbolIndex.build(root: root, paths: list.paths, previous: $0) }
            // What git's blob ids would cost instead of a size and date per file (and they name what is staged, not
            // what is on disk).
            let stagedStart = Date()
            let staged = Subprocess.run(["git", "ls-files", "-s", "-z"], in: root)
            let stagedSeconds = Date().timeIntervalSince(stagedStart)
            return [
                "folder: \(root.path)",
                "files listed: \(list.count) in \(Int(listing * 1000)) ms; code files indexed: \(first.files.count), read: \(first.filesRead)",
                "symbols: \(first.symbolCount)",
                String(format: "first build: %.0f ms; again with nothing changed: %.0f ms (read %d)", first.buildSeconds * 1000, second.buildSeconds * 1000, second.filesRead),
                String(format: "lookup by name: %.4f ms; fuzzy search “vwc”: %.1f ms (%d results)", lookup * 1000, search * 1000, found.count),
                String(format: "saved: %.1f MB in %@ (encode %@, write %@)%@", Double(saved.bytes) / 1_048_576, ms(saved.seconds), ms(saved.encodeSeconds),
                       ms(saved.writeSeconds), saved.failure.map { ", not saved: " + $0 } ?? ""),
                "loaded: \(ms(loaded.seconds)) (read \(ms(loaded.readSeconds)), decode \(ms(loaded.decodeSeconds)), name tables \(ms(loaded.tableSeconds)))"
                    + (loaded.rejection.map { ", not used: " + $0.rawValue } ?? ""),
                "checked against the disk after loading: \(checked.map { "\(ms($0.buildSeconds)), read \($0.filesRead)" } ?? "-")",
                "cold start: listing \(ms(listing)) + first build \(ms(first.buildSeconds)) = \(ms(listing + first.buildSeconds)) before go to definition can answer",
                "warm start: the saved index in hand after \(ms(loaded.seconds)); its check (listing + build) runs behind it",
                "git ls-files -s (staged blob ids): \(ms(stagedSeconds)), status \(staged.status)",
            ].joined(separator: "\n") + "\n"
        }.value
        try? report.write(toFile: path, atomically: true, encoding: .utf8)
    }
}

extension SymbolIndexStore {
    /// Every window's store: each repo's index saved between launches in the app's own data folder
    /// (`Application Support/initd/SymbolIndex`, the Debug build's in `initd-debug`). `-symbolIndexCold YES` never reads
    /// a saved index, so a launch can be timed from nothing (the index is still saved afterwards).
    static let shared = SymbolIndexStore(disk: SymbolIndexDisk(folder: AppSupport.folder.appendingPathComponent("SymbolIndex")),
                                         readsSaved: !UserDefaults.standard.bool(forKey: "symbolIndexCold"))
}

/// Code navigation's state for one window, on the main thread.
final class NavigationState {
    /// The symbol index of the repo in front, as last built: ⌘-hover asks it as the pointer moves.
    var index: SymbolIndex?
    var refreshedAt = Date.distantPast
    var refreshing = false
    /// The names declared in the file in front, from its text as it is now, keyed by its path and length.
    var fileNames: (key: String, names: Set<String>)?
    /// The places visited, by repo folder.
    var places: [String: RecentPlaces] = [:]
    /// Each file's length when the caret last moved in it: a change means the caret moved by typing.
    var lastLength: [String: Int] = [:]
    var saveWork: DispatchWorkItem?
    /// ⇧⌘E pressed again while Recent Locations shows: only the changed places.
    var changedOnly = false
    /// The launch actions' queue.
    var steps: Task<Void, Never>?
}
