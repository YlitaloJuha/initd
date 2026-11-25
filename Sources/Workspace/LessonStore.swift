import Foundation

/// Where lessons are kept, for the home repo in use and the shared setting. The file work is `LessonFiles` (Core).
enum LessonStore {
    /// The file new lessons go to and the Home list reads.
    struct Target: Equatable {
        let file: URL
        /// How the sheet and Home name it: "home/wiki/learned.md", or "lessons.md on this Mac".
        let label: String
        /// True when the file is in the home repo (so it is shared with whoever shares that repo).
        let inHome: Bool
    }

    typealias Outcome = LessonFiles.Outcome

    /// The home repo's `wiki/learned.md`, unless there is no home repo or it is shared with a team: then a personal
    /// file in the app's own folder, so a lesson meant for you never lands in a teammate's sessions.
    static func target(home: URL?, shared: Bool = HomeSettings.isShared) -> Target {
        if let home, !shared {
            return Target(file: HomeRepo.learned(in: home), label: "\(home.lastPathComponent)/wiki/learned.md", inHome: true)
        }
        return Target(file: AppSupport.folder.appendingPathComponent("lessons.md"), label: "lessons.md on this Mac", inHome: false)
    }

    static func files(home: URL?) -> LessonFiles {
        LessonFiles(lessons: target(home: home).file,
                    houseRules: home.map { HouseRules.file(in: $0) ?? $0.appendingPathComponent("house-rules.md") },
                    projectNotes: { repo in home.map { HomeRepo.projectNotes(in: $0, for: repo) } },
                    today: today)
    }

    static var today: String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter.string(from: Date())
    }

    static func lessons(home: URL?) -> [Lesson] { files(home: home).list() }

    /// The exact line `remember` would write.
    static func line(for text: String, scope: LessonScope) -> String {
        Lessons.line(text: text, scope: scope, date: today)
    }

    static func duplicate(of text: String, scope: LessonScope, home: URL?) -> String? {
        files(home: home).duplicate(of: text, scope: scope)
    }

    /// Appends a lesson under "To review". Only ever called after the user confirmed the exact text and file.
    @discardableResult
    static func remember(_ text: String, scope: LessonScope, home: URL?) -> Outcome {
        changed(files(home: home).remember(text, scope: scope))
    }

    @discardableResult
    static func delete(_ lesson: Lesson, home: URL?) -> Outcome {
        changed(files(home: home).delete(lesson))
    }

    @discardableResult
    static func promote(_ lesson: Lesson, home: URL) -> Outcome {
        changed(files(home: home).promote(lesson))
    }

    /// "Keep as house rule" or "Keep in notes for demo".
    static func promoteTitle(for lesson: Lesson) -> String {
        lesson.scope.repo.map { "Keep in notes for \($0)" } ?? "Keep as house rule"
    }

    private static func changed(_ outcome: Outcome) -> Outcome {
        NotificationCenter.default.post(name: .lessonsChanged, object: nil)
        return outcome
    }
}

extension Notification.Name {
    /// Posted after the app changes a lessons or rules file, so Home shows the new state.
    static let lessonsChanged = Notification.Name("initd.lessonsChanged")
}
