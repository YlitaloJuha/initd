import Foundation

/// The file side of lessons, with every path given: the lessons file, and the rule files a lesson can be kept in.
/// Each operation reads the file again right before writing and gives up when the line it was asked to move is no
/// longer there, so an edit made meanwhile in the reader is never overwritten. Writes are atomic.
struct LessonFiles {
    enum Outcome: Equatable {
        case done
        /// The same lesson or rule is already written, in the named place.
        case duplicate(String)
        /// The file changed on disk since it was read; nothing was written.
        case changedOnDisk
        case failed(String)
    }

    /// Where new lessons go.
    let lessons: URL
    /// The house rules file, when there is a home repo.
    let houseRules: URL?
    /// `projects/<repo>.md` in the home repo, for a repo name; nil without a home repo.
    let projectNotes: (String) -> URL?
    /// "2026-11-25"
    let today: String

    func read(_ file: URL) -> String {
        (try? String(contentsOf: file, encoding: .utf8)) ?? ""
    }

    func list() -> [Lesson] { Lessons.parse(read(lessons)) }

    /// Where the same thing is already written, if anywhere: house rules, the repo's notes, or the lessons file.
    func duplicate(of text: String, scope: LessonScope) -> String? {
        Lessons.duplicate(of: text, in: sources(repo: scope.repo))
    }

    /// What is already written, by label: house rules, the repo's notes (for a repo) and the lessons file.
    func sources(repo: String?) -> [(label: String, text: String)] {
        var sources: [(label: String, text: String)] = []
        if let houseRules { sources.append(("your house rules", read(houseRules))) }
        if let repo, let notes = projectNotes(repo) { sources.append(("your notes for \(repo)", read(notes))) }
        sources.append(("your lessons", read(lessons)))
        return sources
    }

    /// Appends a lesson under "To review". Only ever called after the user confirmed the exact text and file.
    func remember(_ text: String, scope: LessonScope) -> Outcome {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .failed("Nothing to remember.") }
        if let place = duplicate(of: trimmed, scope: scope) { return .duplicate(place) }
        return write(Lessons.adding(Lessons.line(text: trimmed, scope: scope, date: today), to: read(lessons)), to: lessons)
    }

    /// Removes the lesson's line from the file.
    func delete(_ lesson: Lesson) -> Outcome {
        guard let text = Lessons.removing(lesson, from: read(lessons)) else { return .changedOnDisk }
        return write(text, to: lessons)
    }

    /// The file a lesson becomes a rule in: house rules for every repo, the repo's notes otherwise.
    func ruleFile(for lesson: Lesson) -> URL? {
        if let repo = lesson.scope.repo { return projectNotes(repo) }
        return houseRules
    }

    /// Appends the lesson as a rule under "## Learned" in its rule file, then moves it to "Accepted".
    func promote(_ lesson: Lesson) -> Outcome {
        guard let rules = ruleFile(for: lesson) else { return .failed("There is no home repo to keep it in.") }
        guard let accepted = Lessons.accepting(lesson, note: "kept \(today)", in: read(lessons)) else { return .changedOnDisk }
        var existing = read(rules)
        if existing.isEmpty { existing = lesson.scope.repo.map { "# \($0)\n" } ?? "# House rules\n" }
        let written = write(Lessons.appendingRule(lesson.text, to: existing), to: rules)
        guard written == .done else { return written }
        return write(accepted, to: lessons)
    }

    private func write(_ text: String, to file: URL) -> Outcome {
        do {
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: file, atomically: true, encoding: .utf8)
            return .done
        } catch {
            return .failed(error.localizedDescription)
        }
    }
}
