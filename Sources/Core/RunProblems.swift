import Foundation

/// The errors and warnings one run configuration printed the last time it ran (`OutputScanner`), for the Problems
/// tool window and the marks in the editor.
struct RunProblemGroup: Equatable, Identifiable {
    /// The run configuration's id (`RunConfiguration.id`): running it again starts the group over.
    let id: String
    var title: String
    /// The run that filled it.
    var run: UUID
    private(set) var problems: [Diagnostic] = []

    var errors: Int { problems.filter { $0.severity == .error }.count }
    var warnings: Int { problems.filter { $0.severity == .warning }.count }

    /// "2 errors, 1 warning", "1 error", "No problems".
    var summary: String {
        let parts = [Self.count(errors, "error"), Self.count(warnings, "warning")].compactMap { $0 }
        return parts.isEmpty ? "No problems" : parts.joined(separator: ", ")
    }

    private static func count(_ number: Int, _ word: String) -> String? {
        number == 0 ? nil : "\(number) \(word)\(number == 1 ? "" : "s")"
    }

    init(id: String, title: String, run: UUID) {
        self.id = id
        self.title = title
        self.run = run
    }

    mutating func add(_ diagnostic: Diagnostic) -> Bool {
        guard problems.count < RunProblemList.problemLimit, !problems.contains(diagnostic) else { return false }
        problems.append(diagnostic)
        return true
    }
}

/// Problems from runs, one group per run configuration, the most recently started first. A configuration that runs
/// again starts with none: what it printed before is not true any more.
struct RunProblemList: Equatable {
    static let groupLimit = 8
    static let problemLimit = 500

    private(set) var groups: [RunProblemGroup] = []

    var isEmpty: Bool { groups.allSatisfy { $0.problems.isEmpty } }

    /// A run started: its configuration's group empties and comes first.
    mutating func start(configuration: String, title: String, run: UUID) {
        groups.removeAll { $0.id == configuration }
        groups.insert(RunProblemGroup(id: configuration, title: title, run: run), at: 0)
        if groups.count > Self.groupLimit { groups.removeLast(groups.count - Self.groupLimit) }
    }

    /// Adds what a run printed to its group. False when nothing was new (or the run's group has gone).
    @discardableResult
    mutating func add(_ diagnostics: [Diagnostic], run: UUID) -> Bool {
        guard let index = groups.firstIndex(where: { $0.run == run }) else { return false }
        var changed = false
        for diagnostic in diagnostics where groups[index].add(diagnostic) { changed = true }
        return changed
    }

    /// Forgets one configuration's problems.
    mutating func clear(configuration: String) {
        groups.removeAll { $0.id == configuration }
    }

    /// Every problem in one file, from every group, in the order of the file: by line, then column; errors before
    /// warnings on the same place. The same problem from two configurations shows once.
    func problems(in path: String) -> [Diagnostic] {
        var seen = Set<Diagnostic>()
        return groups.flatMap(\.problems).filter { $0.path == path && seen.insert($0).inserted }.sorted(by: Self.order)
    }

    static func order(_ a: Diagnostic, _ b: Diagnostic) -> Bool {
        if a.line != b.line { return a.line < b.line }
        if (a.column ?? 0) != (b.column ?? 0) { return (a.column ?? 0) < (b.column ?? 0) }
        return a.severity == .error && b.severity == .warning
    }

    /// The problem after (or before) a place in a file, going round at the ends, as F2 and ⇧F2 do. `places` are
    /// where each problem starts in the text, in order; `caret` is where the caret is. Nil when there are none.
    static func next(after caret: Int, in places: [Int], forward: Bool) -> Int? {
        guard !places.isEmpty else { return nil }
        if forward { return places.first { $0 > caret } ?? places.first }
        return places.last { $0 < caret } ?? places.last
    }
}

/// Which characters of a file a problem is about, for its wavy line: the word at its column (a name, a number), or
/// one character when the column is on punctuation; without a column, the line's text less its indentation. An
/// empty line keeps its line break, so its mark in the gutter still has something to hang on.
enum ProblemSpan {
    /// `starts` are where each line starts (`LineIndex.starts`); `line` and `column` are 1-based.
    static func range(line: Int, column: Int?, starts: [Int], in text: NSString) -> NSRange? {
        guard line >= 1, line <= starts.count, starts[line - 1] <= text.length else { return nil }
        let start = starts[line - 1]
        let end = line < starts.count ? starts[line] : text.length
        var contentEnd = end
        while contentEnd > start, isBreak(text.character(at: contentEnd - 1)) { contentEnd -= 1 }
        if let column, column >= 1, start + column - 1 < contentEnd {
            let at = start + column - 1
            var stop = at
            while stop < contentEnd, isWord(text.character(at: stop)) { stop += 1 }
            return NSRange(location: at, length: max(1, stop - at))
        }
        var first = start
        while first < contentEnd, isSpace(text.character(at: first)) { first += 1 }
        if first < contentEnd { return NSRange(location: first, length: contentEnd - first) }
        return end > start ? NSRange(location: start, length: end - start) : nil
    }

    private static func isBreak(_ unit: unichar) -> Bool { unit == 0x0A || unit == 0x0D }
    private static func isSpace(_ unit: unichar) -> Bool { unit == 0x20 || unit == 0x09 }
    private static func isWord(_ unit: unichar) -> Bool {
        guard let scalar = Unicode.Scalar(unit) else { return false }
        return scalar == "_" || scalar == "$" || CharacterSet.alphanumerics.contains(scalar)
    }
}
