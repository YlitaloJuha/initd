import CryptoKit
import Foundation

/// One version of a file kept by local history, as JetBrains' Local History and VS Code's Timeline keep them: every
/// save from the editor, each change Claude makes, changes on disk from elsewhere, Replace in Files and reverts. They
/// fall between git commits, so a file can go back to how it was minutes ago, whatever made the change. Private to
/// this Mac: kept in the app's own data (`LocalHistoryStore`), never in the repo and never in git.
struct LocalVersion: Equatable, Identifiable {
    /// Who or what made the version.
    enum Kind: String, CaseIterable {
        /// Saved from initd's editor.
        case saved
        /// Claude changed it in a turn; `detail` is the session's title.
        case claude
        /// Changed on disk by something else (another editor, a command), seen by the editor's watcher.
        case outside
        /// Replace in Files; `detail` is what was replaced with what.
        case replace
        /// Refactor ▸ Rename; `detail` is the old name and the new.
        case rename
        /// Put back: a local version restored, a hunk reverted, a turn or a replace undone. `detail` says which.
        case revert
    }

    var id: String
    var date: Date
    /// The file inside its repo.
    var path: String
    var kind: Kind
    var detail: String?
    /// The SHA-256 of the content, which names its blob; nil when the file was not there (deleted).
    var blob: String?
    /// The content's size in bytes.
    var size: Int
    /// The file as it was just before a change (`kind` names the change), kept because no version had it yet. A
    /// save, a turn or a replace is the first thing local history hears of a file, so the content it replaced has to
    /// be kept then or never.
    var before = false

    init(date: Date, path: String, kind: Kind, detail: String? = nil, blob: String?, size: Int, before: Bool = false) {
        self.date = date
        self.path = path
        self.kind = kind
        self.detail = detail
        self.blob = blob
        self.size = size
        self.before = before
        id = LocalHistory.id(path: path, date: date, blob: blob, before: before)
    }
}

extension LocalVersion: Codable {
    /// Short keys: the log has a line per version, and there can be thousands.
    private enum CodingKeys: String, CodingKey {
        case id, date = "t", path = "p", kind = "k", detail = "d", blob = "b", size = "n", before = "pre"
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        date = Date(timeIntervalSince1970: try container.decode(Double.self, forKey: .date))
        path = try container.decode(String.self, forKey: .path)
        // A kind a later version of the app added reads as a change from outside, rather than losing the line.
        kind = Kind(rawValue: try container.decode(String.self, forKey: .kind)) ?? .outside
        detail = try container.decodeIfPresent(String.self, forKey: .detail)
        blob = try container.decodeIfPresent(String.self, forKey: .blob)
        size = try container.decodeIfPresent(Int.self, forKey: .size) ?? 0
        before = try container.decodeIfPresent(Bool.self, forKey: .before) ?? false
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(id, forKey: .id)
        try container.encode(date.timeIntervalSince1970, forKey: .date)
        try container.encode(path, forKey: .path)
        try container.encode(kind.rawValue, forKey: .kind)
        try container.encodeIfPresent(detail, forKey: .detail)
        try container.encodeIfPresent(blob, forKey: .blob)
        try container.encode(size, forKey: .size)
        if before { try container.encode(true, forKey: .before) }
    }
}

// MARK: - Words

extension LocalVersion {
    /// The row's words: what made the version.
    var title: String {
        let named = detail.map { ": " + $0 } ?? ""
        switch kind {
        case .saved: return before ? "Before saving" : "Saved"
        case .claude: return (before ? "Before Claude" : "Claude") + named
        case .outside: return before ? "Before a change outside initd" : "Changed outside initd"
        case .replace: return (before ? "Before Replace in Files" : "Replace in Files") + named
        case .rename: return (before ? "Before renaming" : "Rename") + named
        case .revert: return before ? "Before reverting" : detail ?? "Reverted"
        }
    }

    /// Who made it, where a commit names its author.
    var who: String {
        switch kind {
        case .saved, .replace, .rename, .revert: return "You"
        case .claude: return "Claude"
        case .outside: return "Outside"
        }
    }

    /// A quiet word after the title when the file was not there.
    var caption: String? { blob == nil ? "deleted" : nil }

    /// Whether the version can be put back: a deleted file has nothing to put back.
    var canRevert: Bool { blob != nil }
}

/// The rules of local history: when a change becomes a version, which versions are kept, the recent changes across a
/// repo, and the words. `LocalHistoryStore` keeps them on disk.
enum LocalHistory {
    /// Saves of one file closer together than this are one version, VS Code's merge window: ⌘S pressed twice in a
    /// row is one moment, not two.
    static let mergeWindow: TimeInterval = 10
    /// A change the watcher saw first, then whoever made it said so (Claude's edit tool reporting back, an undo):
    /// within this long, the version is theirs rather than "outside".
    static let relabelWindow: TimeInterval = 120
    /// Changes of one kind closer together than this make one entry of Recent changes.
    static let groupGap: TimeInterval = 30 * 60
    /// Recent changes lists this many entries.
    static let recentLimit = 50
    /// Git's own test for binary content: a NUL byte in the first 8,000 bytes.
    static let binaryProbe = 8000

    /// A version's id: stable, so a launch action or a saved tab can name it again.
    static func id(path: String, date: Date, blob: String?, before: Bool) -> String {
        let text = "\(path)\n\(date.timeIntervalSince1970)\n\(blob ?? "-")\n\(before)"
        return String(hash(Data(text.utf8)).prefix(12))
    }

    static func hash(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    /// Text the editor could show, and small enough to keep many versions of. Binary content (images, archives)
    /// and big files (generated code, data) are left to git: a few versions of them would eat the whole budget.
    static func isRecordable(_ data: Data, limit: Int) -> Bool {
        data.count <= limit && !data.prefix(binaryProbe).contains(0)
    }

    // MARK: Recording

    /// What happens to a change, given the newest version of the file.
    enum Step: Equatable {
        /// The newest version already has this content.
        case skip
        /// The newest version has this content, seen from outside a moment ago: it is this change's, so it takes this
        /// change's name.
        case relabel(String)
        /// The newest version is a save moments ago: this save takes its place (`mergeWindow`).
        case replace(String)
        case append
    }

    static func step(kind: LocalVersion.Kind, blob: String?, date: Date, latest: LocalVersion?) -> Step {
        guard let latest else { return .append }
        let since = date.timeIntervalSince(latest.date)
        if latest.blob == blob {
            if latest.kind == .outside, kind != .outside, !latest.before, since <= relabelWindow { return .relabel(latest.id) }
            return .skip
        }
        if kind == .saved, latest.kind == .saved, !latest.before, since >= 0, since < mergeWindow { return .replace(latest.id) }
        return .append
    }

    /// Whether the content a change replaced is kept as a version of its own, just before the change's: only when it
    /// is known, differs from the change's, is not the newest version already, and nothing was recorded for the file
    /// since it was so (`beforeDate`: a turn's start). Otherwise the history already moved past it.
    static func keepsBefore(blob: String?, beforeDate: Date, afterBlob: String?, latest: LocalVersion?) -> Bool {
        guard let blob, blob != afterBlob else { return false }
        guard let latest else { return true }
        return latest.blob != blob && latest.date < beforeDate
    }

    /// The newest version of one file in a list kept in the order recorded. Dates decide; a tie goes to the later line.
    static func latest(_ path: String, in versions: [LocalVersion]) -> LocalVersion? {
        var found: LocalVersion?
        for version in versions where version.path == path {
            if let current = found, current.date > version.date { continue }
            found = version
        }
        return found
    }

    /// One file's versions, newest first.
    static func versions(of path: String, in versions: [LocalVersion]) -> [LocalVersion] {
        ordered(versions.filter { $0.path == path }).reversed()
    }

    /// Oldest first by date; versions with the same date keep the order they were recorded in.
    static func ordered(_ versions: [LocalVersion]) -> [LocalVersion] {
        versions.enumerated().sorted { a, b in
            a.element.date == b.element.date ? a.offset < b.offset : a.element.date < b.element.date
        }.map(\.element)
    }

    /// A turn's end: what the watcher saw from outside while the turn ran, in files the turn changed, was Claude
    /// (a command it ran, an edit before its tool reported back). Returns the versions with those taking the turn's
    /// name, and how many did.
    static func attributed(_ versions: [LocalVersion], paths: Set<String>, from: Date, to: Date,
                           kind: LocalVersion.Kind, detail: String?) -> (versions: [LocalVersion], changed: Int) {
        var changed = 0
        let out = versions.map { version -> LocalVersion in
            guard version.kind == .outside, paths.contains(version.path), version.date >= from,
                  version.date <= to.addingTimeInterval(relabelWindow) else { return version }
            changed += 1
            var named = version
            named.kind = kind
            named.detail = detail
            return named
        }
        return (out, changed)
    }

    // MARK: Pruning

    /// The versions one repo keeps (in the order given): for each file, those from the last `days` days on which it
    /// changed, none older than `maxAge`, and at most `perFile` of the newest.
    static func kept(_ versions: [LocalVersion], now: Date, limits: LocalHistoryStore.Limits, calendar: Calendar = .current) -> [LocalVersion] {
        var keep = Set<String>()
        let byPath = Dictionary(grouping: versions, by: \.path)
        for (_, list) in byPath {
            let newest = ordered(list).reversed().filter { now.timeIntervalSince($0.date) <= limits.maxAge }
            var days: [Date] = []
            var count = 0
            for version in newest {
                let day = calendar.startOfDay(for: version.date)
                if !days.contains(day) {
                    if days.count == limits.days { break }
                    days.append(day)
                }
                guard count < limits.perFile else { break }
                keep.insert(version.id)
                count += 1
            }
        }
        return versions.filter { keep.contains($0.id) }
    }

    /// Every repo's versions within `budget` bytes of blobs, as stored: the oldest versions across all repos go first,
    /// and a blob counts as long as any version still names it.
    static func withinBudget(_ repos: [String: [LocalVersion]], sizes: [String: Int], budget: Int) -> [String: [LocalVersion]] {
        var uses: [String: Int] = [:]
        for version in repos.values.joined() { if let blob = version.blob { uses[blob, default: 0] += 1 } }
        var total = uses.keys.reduce(0) { $0 + (sizes[$1] ?? 0) }
        guard total > budget else { return repos }
        var dropped = Set<String>()
        let oldestFirst = repos.flatMap { root, list in list.map { (root, $0) } }.sorted { $0.1.date < $1.1.date }
        for (root, version) in oldestFirst where total > budget {
            dropped.insert(root + "\n" + version.id)
            guard let blob = version.blob else { continue }
            uses[blob, default: 1] -= 1
            if uses[blob] == 0 { total -= sizes[blob] ?? 0 }
        }
        return repos.reduce(into: [:]) { out, entry in
            out[entry.key] = entry.value.filter { !dropped.contains(entry.key + "\n" + $0.id) }
        }
    }

    // MARK: Recent changes

    /// The latest changes across a repo, JetBrains' Recent Changes: versions of one kind and name close together are
    /// one change (a turn's edits, a replace across files), newest first, each with the files it changed.
    static func recent(_ versions: [LocalVersion], limit: Int = recentLimit, gap: TimeInterval = groupGap) -> [LocalChangeGroup] {
        let all = ordered(versions)
        var members: [[LocalVersion]] = []
        for version in all.reversed() where !version.before {
            if let group = members.last, let first = group.first, let last = group.last, first.kind == version.kind,
               first.detail == version.detail, last.date.timeIntervalSince(version.date) <= gap {
                members[members.count - 1].append(version)
            } else {
                if members.count == limit { break }
                members.append([version])
            }
        }
        let byPath = Dictionary(grouping: all, by: \.path)
        return members.map { group in
            var files: [LocalChangeGroup.File] = []
            var seen = Set<String>()
            for version in group where seen.insert(version.path).inserted {
                // What the change started from: the version before the group's oldest of this file.
                let oldest = group.last { $0.path == version.path } ?? version
                let sequence = byPath[version.path] ?? []
                let at = sequence.firstIndex { $0.id == oldest.id } ?? 0
                files.append(LocalChangeGroup.File(version: version, previous: at > 0 ? sequence[at - 1] : nil))
            }
            return LocalChangeGroup(id: group[0].id, kind: group[0].kind, detail: group[0].detail, date: group[0].date,
                                    started: group[group.count - 1].date, files: files)
        }
    }

    // MARK: The History tool window

    /// A row of a file's history: a local version or a commit.
    enum Entry: Equatable {
        case local(LocalVersion)
        case commit(FileLog.Revision)
    }

    /// A file's local versions and its commits as one timeline, newest first, both lists given newest first. The
    /// commits keep git's order (author dates need not be in order); each version goes above the first commit not
    /// newer than it, so on the same second the version, made in the working copy, is above the commit.
    static func timeline(local: [LocalVersion], commits: [FileLog.Revision]) -> [Entry] {
        var out: [Entry] = []
        var at = 0
        for commit in commits {
            while at < local.count, local[at].date >= commit.date {
                out.append(.local(local[at]))
                at += 1
            }
            out.append(.commit(commit))
        }
        out += local[at...].map(Entry.local)
        return out
    }

    // MARK: Words

    /// A time of day, with the day when it was not today: "14:02", "30 Nov 14:02".
    static func clock(_ date: Date, now: Date = Date(), calendar: Calendar = .current) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_GB")
        formatter.timeZone = calendar.timeZone
        formatter.dateFormat = calendar.isDate(date, inSameDayAs: now) ? "HH:mm" : "d MMM HH:mm"
        return formatter.string(from: date)
    }

    /// A revert's name: "Reverted to the version from 14:02".
    static func revertDetail(to version: LocalVersion, now: Date = Date(), calendar: Calendar = .current) -> String {
        "Reverted to the version from " + clock(version.date, now: now, calendar: calendar)
    }

    /// Replace in Files' name: what was replaced with what, cut short.
    static func replaceDetail(find: String, with replacement: String) -> String {
        func cut(_ text: String) -> String {
            let line = text.replacingOccurrences(of: "\n", with: "⏎")
            return line.count > 30 ? String(line.prefix(29)) + "…" : line
        }
        return "“\(cut(find))” → “\(cut(replacement))”"
    }

    /// One version as a line of a launch action's report.
    static func reportLine(_ version: LocalVersion) -> String {
        "local \(version.kind.rawValue)\(version.before ? " (before)" : ""): \(version.title)"
            + (version.caption.map { " [\($0)]" } ?? "") + " \(version.blob.map { String($0.prefix(8)) } ?? "none") \(version.size) B"
    }

    // MARK: Reverting

    /// Putting a version back into an open tab: one edit from the first character that differs to the last, so it is
    /// one undo step and the text around the change (and the caret, when it is there) stays where it was. Nil when the
    /// texts are the same. Measured in UTF-16, as the text view counts.
    static func edit(from old: String, to new: String) -> TextEdit? {
        let a = old as NSString, b = new as NSString
        guard !a.isEqual(to: new) else { return nil }
        var start = 0
        let shorter = min(a.length, b.length)
        while start < shorter, a.character(at: start) == b.character(at: start) { start += 1 }
        var tail = 0
        while tail < shorter - start, a.character(at: a.length - 1 - tail) == b.character(at: b.length - 1 - tail) { tail += 1 }
        // Never split a surrogate pair or a CR LF.
        let range = a.rangeOfComposedCharacterSequences(for: NSRange(location: start, length: a.length - tail - start))
        let lead = range.location, trail = a.length - NSMaxRange(range)
        return TextEdit(range: range, replacement: b.substring(with: NSRange(location: lead, length: b.length - trail - lead)))
    }

    // MARK: Diffs

    /// Where a blob is written out for git to compare (`DiffSubject.Sides.local`); the app sets the folder.
    static var checkoutFolder = FileManager.default.temporaryDirectory.appendingPathComponent("initd-local-history")

    /// A diff side's file: a blob written out, or /dev/null for a file that was not there.
    static func checkoutPath(_ blob: String) -> String {
        blob.isEmpty ? "/dev/null" : checkoutFolder.appendingPathComponent(blob).path
    }

    // MARK: Git

    /// Reads `git cat-file --batch`'s answer for the objects asked, in order: each "<oid> <type> <size>", the bytes
    /// and a newline, or "<name> missing". A missing object, or one that is not a blob, is nil.
    static func batch(_ output: Data, count: Int) -> [Data?] {
        var out: [Data?] = []
        var at = output.startIndex
        while out.count < count, at < output.endIndex {
            guard let newline = output[at...].firstIndex(of: 10) else { break }
            let header = String(decoding: output[at..<newline], as: UTF8.self).split(separator: " ")
            at = output.index(after: newline)
            guard header.count == 3, let size = Int(header[2]) else {
                out.append(nil) // "<name> missing", "<name> ambiguous"
                continue
            }
            let end = min(output.index(at, offsetBy: size, limitedBy: output.endIndex) ?? output.endIndex, output.endIndex)
            out.append(header[1] == "blob" ? Data(output[at..<end]) : nil)
            at = end < output.endIndex ? output.index(after: end) : end
        }
        while out.count < count { out.append(nil) }
        return out
    }
}

/// An entry of Recent changes: one change across files (a turn's edits, a replace), its newest moment first.
struct LocalChangeGroup: Equatable, Identifiable {
    struct File: Equatable, Identifiable {
        /// The file as the change left it.
        var version: LocalVersion
        /// The file before the change; nil when local history had nothing of it from before.
        var previous: LocalVersion?
        var id: String { version.id }
    }

    var id: String
    var kind: LocalVersion.Kind
    var detail: String?
    /// The newest version's date, and the oldest's.
    var date: Date
    var started: Date
    var files: [File]

    var title: String { files.first?.version.title ?? "" }
}

/// One change to record: the file before it, when known, and after it.
struct LocalChange {
    /// The file inside its repo.
    var path: String
    var kind: LocalVersion.Kind
    var detail: String?
    var date = Date()
    /// The file just before the change; nil when not known, or when it was not there.
    var before: Data?
    /// Since when `before` was so (a turn's start); the change's own moment when nil.
    var beforeDate: Date?
    /// The file after the change; nil when the change deleted it.
    var after: Data?
}

/// Local history on disk: blobs named by their content, shared by every repo, and an append-only log of versions per
/// repo. In the app's own data folder (`Application Support/initd/LocalHistory`, the Debug build's in `initd-debug`),
/// never in the repo.
///
///     blobs/ab/cdef…               a version's bytes, named by their SHA-256: "z" and LZFSE, or "r" and the bytes
///     repos/<key>/root             the repo's folder (the key is a hash of it)
///     repos/<key>/versions.jsonl   one `LocalVersion` a line, in the order recorded
///
/// The same content is stored once however many versions, files or repos have it (a branch session's worktree and its
/// repo share most). Not thread-safe: the app uses it from one serial queue.
final class LocalHistoryStore {
    struct Limits: Equatable {
        /// Versions from the last this many days on which the file changed (JetBrains' "working days"), so a file left
        /// alone over a holiday still has its last days of work.
        var days = 5
        /// However few days a file changed on, nothing older than this.
        var maxAge: TimeInterval = 30 * 24 * 60 * 60
        /// At most this many of one file's newest versions: a file Claude rewrites all afternoon can't push every
        /// other file's history out.
        var perFile = 100
        /// Every repo's blobs together, as stored (compressed). Source compresses about four times, so this holds a
        /// few thousand versions of ordinary files. The oldest versions go first when it is over.
        var budget = 200 * 1024 * 1024
        /// Files bigger than this are not kept. Hand-written source is far smaller; past it, a file is generated or
        /// data, which git or a rebuild restores. VS Code stops at 256 KB; this keeps big source files too.
        var fileSize = 1024 * 1024
    }

    let folder: URL
    let limits: Limits
    /// Each repo's versions in the order recorded, read from its log once.
    private var logs: [String: [LocalVersion]] = [:]
    /// Unreferenced blobs younger than this are left by pruning: another copy of the app may have just written one
    /// whose log line it has yet to append.
    static let blobGrace: TimeInterval = 60 * 60

    init(folder: URL, limits: Limits = Limits()) {
        self.folder = folder
        self.limits = limits
    }

    // MARK: Blobs

    func blobURL(_ hash: String) -> URL {
        folder.appendingPathComponent("blobs").appendingPathComponent(String(hash.prefix(2))).appendingPathComponent(String(hash.dropFirst(2)))
    }

    /// Stores content once; returns its name.
    @discardableResult
    func put(_ data: Data) throws -> String {
        let hash = LocalHistory.hash(data)
        let url = blobURL(hash)
        guard !FileManager.default.fileExists(atPath: url.path) else { return hash }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Self.pack(data).write(to: url, options: .atomic)
        return hash
    }

    func content(_ hash: String) -> Data? {
        guard let packed = try? Data(contentsOf: blobURL(hash)) else { return nil }
        return Self.unpack(packed)
    }

    func hasBlob(_ hash: String) -> Bool { FileManager.default.fileExists(atPath: blobURL(hash).path) }

    /// LZFSE when that is smaller, the bytes as they are when not (tiny files); one byte says which.
    static func pack(_ data: Data) -> Data {
        if !data.isEmpty, let compressed = try? (data as NSData).compressed(using: .lzfse) as Data, compressed.count < data.count {
            return Data("z".utf8) + compressed
        }
        return Data("r".utf8) + data
    }

    static func unpack(_ packed: Data) -> Data? {
        guard let mark = packed.first else { return nil }
        let body = packed.dropFirst()
        switch mark {
        case UInt8(ascii: "r"): return Data(body)
        case UInt8(ascii: "z"): return try? (Data(body) as NSData).decompressed(using: .lzfse) as Data
        default: return nil
        }
    }

    // MARK: Logs

    /// A repo's folder, spelt one way: the CLI reports `/private/var/…` where the app may hold `/var/…`.
    static func normal(_ root: String) -> String { TurnPaths.normal(root) }

    static func key(_ root: String) -> String { String(LocalHistory.hash(Data(normal(root).utf8)).prefix(16)) }

    private func repoFolder(_ root: String) -> URL {
        folder.appendingPathComponent("repos").appendingPathComponent(Self.key(root))
    }

    private func logURL(_ root: String) -> URL { repoFolder(root).appendingPathComponent("versions.jsonl") }

    /// A repo's versions in the order recorded.
    func log(_ root: String) -> [LocalVersion] {
        let root = Self.normal(root)
        if let cached = logs[root] { return cached }
        let text = (try? String(contentsOf: logURL(root), encoding: .utf8)) ?? ""
        let decoder = JSONDecoder()
        let list = text.split(separator: "\n").compactMap { try? decoder.decode(LocalVersion.self, from: Data($0.utf8)) }
        logs[root] = list
        return list
    }

    /// One file's versions, newest first.
    func versions(of path: String, root: String) -> [LocalVersion] {
        LocalHistory.versions(of: path, in: log(root))
    }

    /// The repos that have a log.
    func roots() -> [String] {
        let folders = (try? FileManager.default.contentsOfDirectory(at: folder.appendingPathComponent("repos"), includingPropertiesForKeys: nil)) ?? []
        return folders.compactMap { try? String(contentsOf: $0.appendingPathComponent("root"), encoding: .utf8) }
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }.sorted()
    }

    private static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        return encoder
    }()

    private func lines(_ versions: [LocalVersion]) -> Data {
        var data = Data()
        for version in versions {
            guard let line = try? Self.encoder.encode(version) else { continue }
            data.append(line)
            data.append(10)
        }
        return data
    }

    private func prepare(_ root: String) throws {
        let repo = repoFolder(root)
        try FileManager.default.createDirectory(at: repo, withIntermediateDirectories: true)
        let rootFile = repo.appendingPathComponent("root")
        if !FileManager.default.fileExists(atPath: rootFile.path) { try Data(root.utf8).write(to: rootFile, options: .atomic) }
    }

    private func append(_ versions: [LocalVersion], root: String) throws {
        let known = log(root) // read before the new lines go in, or they would be read twice
        try prepare(root)
        let url = logURL(root)
        if !FileManager.default.fileExists(atPath: url.path) { FileManager.default.createFile(atPath: url.path, contents: nil) }
        let handle = try FileHandle(forWritingTo: url)
        defer { try? handle.close() }
        try handle.seekToEnd()
        try handle.write(contentsOf: lines(versions))
        logs[root] = known + versions
    }

    /// Writes a repo's whole log again (a relabel, a merge, pruning); an empty one goes with its folder.
    private func rewrite(_ versions: [LocalVersion], root: String) throws {
        logs[root] = versions
        guard !versions.isEmpty else {
            try? FileManager.default.removeItem(at: repoFolder(root))
            return
        }
        try prepare(root)
        try lines(versions).write(to: logURL(root), options: .atomic)
    }

    // MARK: Recording

    /// Records a change: its "before" first when no version has that yet, then the change itself, unless the newest
    /// version already has it (`LocalHistory.step`). Returns the versions added or renamed. Content that is binary or
    /// too big is not kept, and a change to such content is not recorded at all.
    @discardableResult
    func record(_ change: LocalChange, root: String) throws -> [LocalVersion] {
        let root = Self.normal(root)
        if let after = change.after, !LocalHistory.isRecordable(after, limit: limits.fileSize) { return [] }
        // A save of an unchanged tab, a replace that put back what was there: nothing changed, nothing to keep.
        if change.before != nil, change.before == change.after { return [] }
        var list = log(root)
        let latest = LocalHistory.latest(change.path, in: list)
        let afterBlob = change.after.map(LocalHistory.hash)
        switch LocalHistory.step(kind: change.kind, blob: afterBlob, date: change.date, latest: latest) {
        case .skip:
            return []
        case .relabel(let id):
            var renamed: [LocalVersion] = []
            let ids = Set([id] + (Self.before(latest, in: list).map { [$0.id] } ?? []))
            for index in list.indices where ids.contains(list[index].id) {
                list[index].kind = change.kind
                list[index].detail = change.detail
                renamed.append(list[index])
            }
            try rewrite(list, root: root)
            return renamed
        case .replace(let id):
            guard let after = change.after, let index = list.firstIndex(where: { $0.id == id }) else { return [] }
            try put(after)
            let version = LocalVersion(date: change.date, path: change.path, kind: change.kind, detail: change.detail,
                                       blob: afterBlob, size: after.count)
            list[index] = version
            try rewrite(list, root: root)
            return [version]
        case .append:
            var added: [LocalVersion] = []
            let beforeDate = change.beforeDate ?? change.date.addingTimeInterval(-0.001)
            if let before = change.before, LocalHistory.isRecordable(before, limit: limits.fileSize),
               LocalHistory.keepsBefore(blob: LocalHistory.hash(before), beforeDate: beforeDate, afterBlob: afterBlob, latest: latest) {
                let blob = try put(before)
                added.append(LocalVersion(date: beforeDate, path: change.path, kind: change.kind, detail: change.detail,
                                          blob: blob, size: before.count, before: true))
            }
            if let after = change.after { try put(after) }
            added.append(LocalVersion(date: change.date, path: change.path, kind: change.kind, detail: change.detail,
                                      blob: afterBlob, size: change.after?.count ?? 0))
            try append(added, root: root)
            return added
        }
    }

    /// The "before" version recorded with an outside change, which goes with it when it is renamed.
    private static func before(_ latest: LocalVersion?, in list: [LocalVersion]) -> LocalVersion? {
        guard let latest else { return nil }
        let earlier = LocalHistory.ordered(list.filter { $0.path == latest.path })
        guard let at = earlier.firstIndex(where: { $0.id == latest.id }), at > 0 else { return nil }
        let version = earlier[at - 1]
        return version.before && version.kind == .outside ? version : nil
    }

    /// At a turn's end: versions seen from outside while it ran, in files it changed, become the turn's.
    @discardableResult
    func attribute(root: String, paths: Set<String>, from: Date, to: Date, kind: LocalVersion.Kind, detail: String?) throws -> Int {
        let root = Self.normal(root)
        let (list, changed) = LocalHistory.attributed(log(root), paths: paths, from: from, to: to, kind: kind, detail: detail)
        if changed > 0 { try rewrite(list, root: root) }
        return changed
    }

    // MARK: Pruning

    struct Usage: Equatable {
        var versions = 0
        var blobs = 0
        var bytes = 0
    }

    private func blobFiles() -> [(hash: String, url: URL, size: Int, modified: Date)] {
        let blobs = folder.appendingPathComponent("blobs")
        let keys: [URLResourceKey] = [.fileSizeKey, .contentModificationDateKey, .isRegularFileKey]
        guard let walker = FileManager.default.enumerator(at: blobs, includingPropertiesForKeys: keys) else { return [] }
        var out: [(String, URL, Int, Date)] = []
        for case let url as URL in walker {
            guard let values = try? url.resourceValues(forKeys: Set(keys)), values.isRegularFile == true else { continue }
            let hash = url.deletingLastPathComponent().lastPathComponent + url.lastPathComponent
            out.append((hash, url, values.fileSize ?? 0, values.contentModificationDate ?? .distantPast))
        }
        return out
    }

    /// How much is kept.
    func usage() -> Usage {
        let files = blobFiles()
        return Usage(versions: roots().reduce(0) { $0 + log($1).count }, blobs: files.count, bytes: files.reduce(0) { $0 + $1.size })
    }

    /// Lets old versions go: each repo keeps what `LocalHistory.kept` says, then all of them together fit the budget,
    /// then blobs no version names any more are deleted. Returns how many versions and blobs went.
    @discardableResult
    func prune(now: Date = Date(), calendar: Calendar = .current) -> (versions: Int, blobs: Int) {
        var repos: [String: [LocalVersion]] = [:]
        for root in roots() { repos[root] = LocalHistory.kept(log(root), now: now, limits: limits, calendar: calendar) }
        let files = blobFiles()
        let sizes = Dictionary(files.map { ($0.hash, $0.size) }, uniquingKeysWith: { a, _ in a })
        repos = LocalHistory.withinBudget(repos, sizes: sizes, budget: limits.budget)
        var droppedVersions = 0
        for (root, kept) in repos {
            let before = log(root)
            guard kept.count != before.count else { continue }
            droppedVersions += before.count - kept.count
            try? rewrite(kept, root: root)
        }
        let named = Set(repos.values.joined().compactMap(\.blob))
        var droppedBlobs = 0
        for file in files where !named.contains(file.hash) && now.timeIntervalSince(file.modified) > Self.blobGrace {
            if (try? FileManager.default.removeItem(at: file.url)) != nil { droppedBlobs += 1 }
        }
        return (droppedVersions, droppedBlobs)
    }

    /// Forgets what was read, so the logs are read from disk again (another copy of the app wrote to them).
    func forget() { logs = [:] }
}
