import Foundation

/// Who a lesson is for. Written as a tag after the date: `[all]`, `[demo]`, `[demo, just me]`.
enum LessonScope: Equatable, Hashable {
    /// Every repo: kept, it joins the house rules.
    case all
    /// One repo, for everyone working in it.
    case repo(String)
    /// One repo, only for the user: kept, it joins their notes for that repo in the home repo.
    case personal(String)

    var tag: String {
        switch self {
        case .all: return "[all]"
        case .repo(let name): return "[\(name)]"
        case .personal(let name): return "[\(name), just me]"
        }
    }

    /// "all repos", "demo", "demo, just me"
    var title: String {
        switch self {
        case .all: return "all repos"
        case .repo(let name): return name
        case .personal(let name): return "\(name), just me"
        }
    }

    var repo: String? {
        switch self {
        case .all: return nil
        case .repo(let name), .personal(let name): return name
        }
    }
}

/// One line of the lessons file.
struct Lesson: Equatable, Hashable {
    enum Section: String, CaseIterable {
        case toReview = "To review"
        case accepted = "Accepted"
        case discarded = "Discarded"
    }

    let section: Section
    /// "2026-11-24", or empty for a line without a date.
    let date: String
    let scope: LessonScope
    let text: String
    /// The line exactly as it is in the file, to find it again.
    let line: String
}

/// The lessons file (`home/wiki/learned.md`, or a personal file): what the user asked to remember, waiting for review.
/// Lessons are only ever added by the user's own "Remember", never inferred. Every change is a pure text transform:
/// only the one line moves, and nothing else in the file is touched.
///
///     # Lessons
///
///     ## To review
///
///     - 2026-11-24 [demo] Run the seed script with --dry-run first.
///
///     ## Accepted
///
///     - 2026-11-20 [all] Uses British spelling. (kept 2026-11-21)
enum Lessons {
    static let title = "# Lessons"
    /// Longest lesson the Remember sheet accepts: one rule, not a document.
    static let maxLength = 200

    static func parse(_ text: String) -> [Lesson] {
        var section: Lesson.Section?
        var lessons: [Lesson] = []
        for raw in text.components(separatedBy: "\n") {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.hasPrefix("#") {
                let name = line.drop { $0 == "#" }.trimmingCharacters(in: .whitespaces).lowercased()
                section = Lesson.Section.allCases.first { $0.rawValue.lowercased() == name }
                continue
            }
            guard let section, line.hasPrefix("- ") || line == "-" else { continue }
            if let lesson = parseItem(raw, in: section) { lessons.append(lesson) }
        }
        return lessons
    }

    /// "- 2026-11-24 [demo] Text", "- 2026-11-24 Text" (read as `[all]`), or "- Text".
    static func parseItem(_ raw: String, in section: Lesson.Section) -> Lesson? {
        var rest = Substring(raw.trimmingCharacters(in: .whitespaces).dropFirst()).trimmingCharacters(in: .whitespaces)[...]
        var date = ""
        if rest.count >= 10, isDate(rest.prefix(10)), rest.count == 10 || rest.dropFirst(10).first == " " {
            date = String(rest.prefix(10))
            rest = rest.dropFirst(10).drop { $0 == " " }
        }
        var scope = LessonScope.all
        if rest.hasPrefix("["), let close = rest.firstIndex(of: "]") {
            let inside = rest[rest.index(after: rest.startIndex)..<close]
            let bits = inside.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }
            if bits.first?.lowercased() == "all" {
                scope = .all
            } else if let name = bits.first, !name.isEmpty {
                scope = bits.dropFirst().contains { $0.lowercased() == "just me" } ? .personal(name) : .repo(name)
            }
            rest = rest[rest.index(after: close)...].drop { $0 == " " }
        }
        let text = rest.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return nil }
        return Lesson(section: section, date: date, scope: scope, text: text, line: raw)
    }

    private static func isDate(_ text: Substring) -> Bool {
        let chars = Array(text)
        guard chars.count == 10, chars[4] == "-", chars[7] == "-" else { return false }
        return chars.enumerated().allSatisfy { index, char in index == 4 || index == 7 || char.isNumber }
    }

    /// The line a new lesson is written as. Line breaks in the text become spaces: one lesson, one line.
    static func line(text: String, scope: LessonScope, date: String) -> String {
        let flat = text.components(separatedBy: .newlines).map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }.joined(separator: " ")
        return "- \(date) \(scope.tag) \(flat)"
    }

    /// The file with a new lesson under "## To review", creating the title and heading when missing.
    static func adding(_ line: String, to text: String) -> String {
        let base = text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? title + "\n" : text
        return inserting(line, under: Lesson.Section.toReview.rawValue, in: base)
    }

    /// The file without the lesson's line, or nil when the line is no longer there (the file changed on disk).
    static func removing(_ lesson: Lesson, from text: String) -> String? {
        var lines = text.components(separatedBy: "\n")
        guard let index = index(of: lesson, in: lines) else { return nil }
        lines.remove(at: index)
        return lines.joined(separator: "\n")
    }

    /// The lesson moved from where it is to "## Accepted", with a note such as "kept 2026-11-25" after it.
    static func accepting(_ lesson: Lesson, note: String, in text: String) -> String? {
        guard let without = removing(lesson, from: text) else { return nil }
        let moved = (lesson.line.trimmingCharacters(in: .whitespaces)) + " (\(note))"
        return inserting(moved, under: Lesson.Section.accepted.rawValue, in: without)
    }

    /// A rules file (house rules or project notes) with the lesson appended as a rule under "## Learned".
    static func appendingRule(_ text: String, to rules: String) -> String {
        inserting("- \(text)", under: "Learned", in: rules)
    }

    /// The label of the first source that already says the same thing, compared after lowercasing and dropping
    /// punctuation; lesson lines are compared by their text, without date and tag.
    static func duplicate(of text: String, in sources: [(label: String, text: String)]) -> String? {
        let wanted = RuleOverlaps.normalised(text)
        guard !wanted.isEmpty else { return nil }
        for source in sources {
            for raw in source.text.components(separatedBy: "\n") {
                let line = raw.trimmingCharacters(in: .whitespaces)
                guard !line.isEmpty, !line.hasPrefix("#") else { continue }
                let candidates = [RuleOverlaps.listItem(line), parseItem(line, in: .toReview)?.text ?? ""]
                if candidates.contains(where: { RuleOverlaps.normalised($0) == wanted }) { return source.label }
            }
        }
        return nil
    }

    // MARK: Text editing

    private static func index(of lesson: Lesson, in lines: [String]) -> Int? {
        var section: Lesson.Section?
        for (index, raw) in lines.enumerated() {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.hasPrefix("#") {
                let name = line.drop { $0 == "#" }.trimmingCharacters(in: .whitespaces).lowercased()
                section = Lesson.Section.allCases.first { $0.rawValue.lowercased() == name }
            } else if section == lesson.section, raw == lesson.line {
                return index
            }
        }
        return nil
    }

    private static func isHeading(_ line: String, _ name: String) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard trimmed.hasPrefix("## ") else { return false }
        return trimmed.dropFirst(3).trimmingCharacters(in: .whitespaces).lowercased() == name.lowercased()
    }

    /// Inserts `line` after the last non-blank line of the "## name" section, or adds the section at the end.
    static func inserting(_ line: String, under name: String, in text: String) -> String {
        var lines = text.components(separatedBy: "\n")
        if lines.last == "" { lines.removeLast() }
        if let start = lines.firstIndex(where: { isHeading($0, name) }) {
            let end = lines[(start + 1)...].firstIndex { $0.trimmingCharacters(in: .whitespaces).hasPrefix("#") } ?? lines.count
            let last = lines[(start + 1)..<end].lastIndex { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
            if let last {
                lines.insert(line, at: last + 1)
            } else {
                lines.insert(contentsOf: ["", line], at: start + 1)
                if start + 3 < lines.count, !lines[start + 3].trimmingCharacters(in: .whitespaces).isEmpty {
                    lines.insert("", at: start + 3)
                }
            }
        } else {
            while let last = lines.last, last.trimmingCharacters(in: .whitespaces).isEmpty { lines.removeLast() }
            if !lines.isEmpty { lines.append("") }
            lines += ["## \(name)", "", line]
        }
        return lines.joined(separator: "\n") + "\n"
    }
}
