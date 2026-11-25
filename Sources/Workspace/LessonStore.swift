import Foundation

/// Where lessons are kept and the file operations on them. The text changes are in `Lessons` (Core); this reads the
/// file again right before each write and gives up when the line it was asked to move is no longer there, so an edit
/// made meanwhile in the reader is never overwritten.
enum LessonStore {
    /// The file new lessons go to and the Home list reads.
    struct Target: Equatable {
        let file: URL
        /// How the sheet and Home name it: "home/wiki/learned.md", or "lessons.md on this Mac".
        let label: String
        /// True when the file is in the home repo (so it is shared with whoever shares that repo).
        let inHome: Bool
    }

    enum Outcome: Equatable {
        case done
        /// The same lesson or rule is already written, in this file.
        case duplicate(String)
        /// The file changed on disk since it was read; nothing was written.
        case changedOnDisk
        case failed(String)
    }

    /// The home repo's `wiki/learned.md`, unless there is no home repo or it is shared with a team: then a personal
    /// file in the app's own folder, so a lesson meant for you never lands in a teammate's sessions.
    static func target(home: URL?, shared: Bool = HomeSettings.isShared) -> Target {
        if let home, !shared {
            return Target(file: HomeRepo.learned(in: home), label: "\(home.lastPathComponent)/wiki/learned.md", inHome: true)
        }
        return Target(file: AppSupport.folder.appendingPathComponent("lessons.md"), label: "lessons.md on this Mac", inHome: false)
    }

    static func lessons(home: URL?) -> [Lesson] {
        Lessons.parse(read(target(home: home).file))
    }

    static var today: String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter.string(from: Date())
    }

    /// The exact line `remember` would write.
    static func line(for text: String, scope: LessonScope) -> String {
        Lessons.line(text: text, scope: scope, date: today)
    }

    /// Where the same thing is already written, if anywhere: house rules, the repo's notes, or the lessons file.
    static func duplicate(of text: String, scope: LessonScope, home: URL?) -> String? {
        var sources: [(label: String, text: String)] = []
        if let home {
            if let rules = HouseRules.file(in: home) { sources.append(("your house rules", read(rules))) }
            if let repo = scope.repo { sources.append(("your notes for \(repo)", read(HomeRepo.projectNotes(in: home, for: repo)))) }
        }
        sources.append(("your lessons", read(target(home: home).file)))
        return Lessons.duplicate(of: text, in: sources)
    }

    /// Appends a lesson under "To review". Only ever called after the user confirmed the exact text and file.
    @discardableResult
    static func remember(_ text: String, scope: LessonScope, home: URL?) -> Outcome {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .failed("Nothing to remember.") }
        if let where_ = duplicate(of: trimmed, scope: scope, home: home) { return .duplicate(where_) }
        let file = target(home: home).file
        return write(Lessons.adding(Lessons.line(text: trimmed, scope: scope, date: today), to: read(file)), to: file)
    }

    /// Removes the lesson's line from the file.
    @discardableResult
    static func delete(_ lesson: Lesson, home: URL?) -> Outcome {
        let file = target(home: home).file
        guard let text = Lessons.removing(lesson, from: read(file)) else { return .changedOnDisk }
        return write(text, to: file)
    }

    /// The file a lesson becomes a rule in: house rules for every repo, the repo's notes in the home repo otherwise.
    static func ruleFile(for lesson: Lesson, home: URL) -> URL {
        if let repo = lesson.scope.repo { return HomeRepo.projectNotes(in: home, for: repo) }
        return HouseRules.file(in: home) ?? home.appendingPathComponent("house-rules.md")
    }

    /// "Keep as house rule" or "Keep in notes for demo".
    static func promoteTitle(for lesson: Lesson) -> String {
        lesson.scope.repo.map { "Keep in notes for \($0)" } ?? "Keep as house rule"
    }

    /// Appends the lesson as a rule under "## Learned" in its rule file, then moves it to "Accepted".
    @discardableResult
    static func promote(_ lesson: Lesson, home: URL) -> Outcome {
        let file = target(home: home).file
        guard let accepted = Lessons.accepting(lesson, note: "kept \(today)", in: read(file)) else { return .changedOnDisk }
        let rules = ruleFile(for: lesson, home: home)
        var existing = read(rules)
        if existing.isEmpty { existing = lesson.scope.repo.map { "# \($0)\n" } ?? "# House rules\n" }
        let written = write(Lessons.appendingRule(lesson.text, to: existing), to: rules)
        guard written == .done else { return written }
        return write(accepted, to: file)
    }

    private static func read(_ file: URL) -> String {
        (try? String(contentsOf: file, encoding: .utf8)) ?? ""
    }

    private static func write(_ text: String, to file: URL) -> Outcome {
        do {
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: file, atomically: true, encoding: .utf8)
            NotificationCenter.default.post(name: .lessonsChanged, object: nil)
            return .done
        } catch {
            return .failed(error.localizedDescription)
        }
    }
}

extension Notification.Name {
    /// Posted after the app changes a lessons or rules file, so Home shows the new state.
    static let lessonsChanged = Notification.Name("initd.lessonsChanged")
}
