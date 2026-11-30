import AppKit
import Combine

/// The Claude Code sessions other apps have open in the workspace's repos, for the Agent Sessions tool window.
/// Looked for every few seconds on a queue of its own: the running `claude` processes, then the dates of the
/// transcripts in those repos' folders under `~/.claude/projects`. A transcript is read only when it changed, and
/// only its first and last few hundred kilobytes. The rules are `ObservedSessions` (Sources/Core).
///
/// `-observedFixture <folder>` reads made-up transcripts from a folder instead (scripts/fixtures/observed): each
/// belongs to the workspace repo its `/Users/dev/<name>` path names, open in the app it says, and its times are
/// moved so that the newest happened moments ago.
final class ObservedSessionsModel: ObservableObject {
    @Published private(set) var sessions: [ObservedSession] = []

    /// What the next look needs from the main thread: the repos (id and name) and the session ids initd runs itself.
    var source: (() -> (repos: [(id: String, name: String)], ignored: Set<String>))?

    private let queue = DispatchQueue(label: "initd.observed-sessions", qos: .utility)
    private var timer: Timer?
    private var repoChanges: AnyCancellable?
    private var looking = false
    /// Summaries by transcript path, with the size and date they were read at. Touched only on `queue`.
    private var summaries: [String: (size: Int, modified: Date, summary: TranscriptSummary)] = [:]

    private static var models: [ObjectIdentifier: ObservedSessionsModel] = [:]

    static func of(_ store: WorkspaceStore) -> ObservedSessionsModel {
        if let model = models[ObjectIdentifier(store)] { return model }
        let model = ObservedSessionsModel()
        models[ObjectIdentifier(store)] = model
        return model
    }

    static var fixtureFolder: String? {
        UserDefaults.standard.string(forKey: "observedFixture").flatMap { $0.isEmpty ? nil : $0 }
    }

    /// Starts looking: now, whenever `changes` says the repos changed, and every `ObservedSessions.refreshInterval`
    /// seconds.
    func start<Changes: Publisher>(lookingAgainOn changes: Changes) where Changes.Failure == Never {
        guard timer == nil else { return }
        repoChanges = changes.receive(on: DispatchQueue.main).sink { [weak self] _ in self?.refresh() }
        refresh()
        let timer = Timer(timeInterval: ObservedSessions.refreshInterval, repeats: true) { [weak self] _ in self?.refresh() }
        timer.tolerance = 1
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    /// The title of the session whose transcript this is, for its tab in the editor.
    func title(forTranscript path: String) -> String? {
        sessions.first { $0.transcript == path }?.title
    }

    func session(forTranscript path: String) -> ObservedSession? {
        sessions.first { $0.transcript == path }
    }

    /// Looks again, unless the last look has not finished.
    func refresh() {
        guard !looking, let input = source?() else { return }
        looking = true
        let fixture = Self.fixtureFolder
        queue.async { [weak self] in
            guard let self else { return }
            let found = fixture.map { self.fixtureSessions($0, repos: input.repos) } ?? self.look(repos: input.repos, ignored: input.ignored)
            DispatchQueue.main.async {
                self.looking = false
                if found != self.sessions { self.sessions = found }
            }
        }
    }

    // MARK: Looking (on `queue`)

    private func look(repos: [(id: String, name: String)], ignored: Set<String>) -> [ObservedSession] {
        guard !repos.isEmpty else { return [] }
        let projects = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".claude/projects")
        let names = (try? FileManager.default.contentsOfDirectory(atPath: projects.path)) ?? []
        guard !names.isEmpty else { return [] }
        let processes = ClaudeProcesses.list()
        var out: [ObservedSession] = []
        var seen = Set<String>()
        for repo in repos {
            // Claude Code names folders after the real path (`/private/var/…`, not `/var/…`).
            let real = URL(fileURLWithPath: repo.id).resolvingSymlinksInPath().path
            let here = processes.filter { ObservedSessions.belongs($0.cwd, to: real) }
            var folders = Set(ObservedSessions.projectFolders(for: real, among: names))
            for process in here where names.contains(ClaudeSessionFile.projectFolderName(for: process.cwd)) {
                folders.insert(ClaudeSessionFile.projectFolderName(for: process.cwd))
            }
            var transcripts: [String: [TranscriptFile]] = [:]
            for folder in folders { transcripts[folder] = Self.files(in: projects.appendingPathComponent(folder)) }
            for (file, process) in ObservedSessions.open(processes: here, transcripts: transcripts, ignored: ignored) {
                guard let summary = summary(of: file), seen.insert(file.id).inserted else { continue }
                var session = ObservedSessions.session(file: file, process: process, summary: summary, repo: real)
                session.repo = repo.id
                out.append(session)
            }
        }
        return out
    }

    private static func files(in folder: URL) -> [TranscriptFile] {
        let keys: [URLResourceKey] = [.fileSizeKey, .contentModificationDateKey, .isRegularFileKey]
        let urls = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: keys, options: [.skipsHiddenFiles])) ?? []
        return urls.compactMap { url in
            guard url.pathExtension == "jsonl", let values = try? url.resourceValues(forKeys: Set(keys)), values.isRegularFile == true,
                  let size = values.fileSize, let modified = values.contentModificationDate else { return nil }
            return TranscriptFile(path: url.path, size: size, modified: modified)
        }
    }

    /// The summary of a transcript, read again only when its size or date changed.
    private func summary(of file: TranscriptFile) -> TranscriptSummary? {
        if let known = summaries[file.path], known.size == file.size, known.modified == file.modified { return known.summary }
        guard let summary = Self.read(file.path, size: file.size) else { return nil }
        summaries[file.path] = (file.size, file.modified, summary)
        return summary
    }

    static let headBytes = 128 * 1024
    static let tailBytes = 256 * 1024

    static func read(_ path: String, size: Int) -> TranscriptSummary? {
        guard let handle = FileHandle(forReadingAtPath: path) else { return nil }
        defer { try? handle.close() }
        guard size > headBytes + tailBytes else {
            return (try? handle.readToEnd()).map { TranscriptSummary.read(head: $0, tail: nil) }
        }
        let head = (try? handle.read(upToCount: headBytes)) ?? Data()
        try? handle.seek(toOffset: UInt64(size - tailBytes))
        let tail = (try? handle.read(upToCount: tailBytes)) ?? Data()
        return TranscriptSummary.read(head: head, tail: tail)
    }

    // MARK: Fixture

    private func fixtureSessions(_ folder: String, repos: [(id: String, name: String)]) -> [ObservedSession] {
        let files = Self.files(in: URL(fileURLWithPath: folder))
        let read = files.compactMap { file -> (TranscriptFile, TranscriptSummary)? in Self.read(file.path, size: file.size).map { (file, $0) } }
        guard let newest = read.compactMap(\.1.lastActivity).max() else { return [] }
        let now = Date()
        let shift = now.addingTimeInterval(-5).timeIntervalSince(newest)
        return read.compactMap { file, summary in
            guard let cwd = summary.cwd, cwd.hasPrefix("/Users/dev/") else { return nil }
            let parts = cwd.dropFirst("/Users/dev/".count).split(separator: "/", maxSplits: 1)
            guard let name = parts.first, let repo = repos.first(where: { $0.name == name }) else { return nil }
            let place = repo.id + (parts.count > 1 ? "/" + parts[1] : "")
            var moved = summary
            moved.lastActivity = summary.lastActivity?.addingTimeInterval(shift)
            moved.started = summary.started?.addingTimeInterval(shift)
            moved.cwd = place
            let at = TranscriptFile(path: file.path, size: file.size, modified: moved.lastActivity ?? now)
            let process = ClaudeProcess(pid: 0, parent: 0, cwd: place, executable: "", arguments: [])
            return ObservedSessions.session(file: at, process: process, summary: moved, repo: repo.id, now: now)
        }
    }
}
