import Foundation

/// A commit as the sidebar shows it: what it says, not which files it touched.
struct BranchCommit: Equatable, Identifiable {
    let hash: String
    let subject: String
    /// The message after the subject: the plain-words summary.
    let body: String
    var id: String { hash }
}

enum BranchCommits {
    /// The `git log` format `parse` reads: hash, subject and body, split by unit separators, one record per commit.
    static let format = "--format=%h%x1f%s%x1f%b%x1e"

    static func parse(_ output: String) -> [BranchCommit] {
        output.split(separator: "\u{1e}").compactMap { record in
            let fields = record.split(separator: "\u{1f}", maxSplits: 2, omittingEmptySubsequences: false).map(String.init)
            guard fields.count >= 2 else { return nil }
            let hash = fields[0].trimmingCharacters(in: .whitespacesAndNewlines)
            guard !hash.isEmpty else { return nil }
            let body = fields.count > 2 ? fields[2].trimmingCharacters(in: .whitespacesAndNewlines) : ""
            return BranchCommit(hash: hash, subject: fields[1], body: body)
        }
    }
}

/// Commit messages as the commit-summaries rule wants them: a short subject, a blank line, then one to three plain
/// sentences on what changed for the user and why, not a list of files.
enum CommitMessageCheck {
    static let subjectLimit = 72
    static let bodyLimit = 600

    /// What the rule asks, in the words the session is given.
    static let instruction = """
    Commit messages: a subject under \(subjectLimit) characters, a blank line, then one to three plain sentences on \
    what changed for the user and why. Don't list the files: the diff has them.
    """

    /// What is wrong with a message, in a short phrase each; empty when it is fine.
    static func problems(_ message: String) -> [String] {
        let lines = message.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        let subject = lines.first?.trimmingCharacters(in: .whitespaces) ?? ""
        var problems: [String] = []
        if subject.isEmpty { problems.append("no subject") }
        if subject.count > subjectLimit { problems.append("the subject is over \(subjectLimit) characters") }
        let body = lines.dropFirst().joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        if body.isEmpty {
            problems.append("no sentences on what changed and why")
        } else {
            if body.count > bodyLimit { problems.append("the body is longer than a short summary") }
            if listsFiles(body) { problems.append("the body lists files instead of saying what changed") }
        }
        return problems
    }

    /// True when most of the body's lines are bullets naming files or paths.
    static func listsFiles(_ body: String) -> Bool {
        let lines = body.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        guard lines.count >= 2 else { return false }
        let pathLike = lines.filter { line in
            let words = line.split(separator: " ")
            let paths = words.filter { $0.contains("/") || $0.range(of: #"\.[a-z]{1,5}:?$"#, options: .regularExpression) != nil }
            return line.hasPrefix("-") || line.hasPrefix("*") ? !paths.isEmpty : paths.count * 2 >= max(words.count, 1)
        }
        return pathLike.count * 2 > lines.count
    }

    /// The one message sent to reword the last commit, at most once per commit.
    static func reword(_ hash: String, problems: [String]) -> String {
        "Reword the message of the last commit (\(hash)) with `git commit --amend`: \(problems.joined(separator: "; ")). "
            + instruction + " Change nothing else."
    }
}
