import Foundation

/// Rules the home repo sets for the repos, in `home/initd.json`: defaults for every repo, and per repo what differs.
///
///     { "defaults": { "forbiddenFiles": ["AGENTS.md"], "commitSummaries": true, "skills": ["review-pr"],
///                     "wiki": "wiki", "keepWikiUp": true },
///       "repos": { "demo": { "skills": ["release-notes"], "wiki": "wiki/demo" } } }
///
/// The rules are enforced in code where they can be (a forbidden file is refused at the permission layer; commit
/// messages are checked after each turn) and told to the session where they can't (where the wiki is).
struct RepoPolicy: Equatable {
    /// File names or paths no session may create or edit; `*` matches any run of characters in a name.
    var forbiddenFiles: [String] = []
    /// Commit messages are a short subject and a few plain sentences on what changed and why (`CommitMessageCheck`).
    var commitSummaries = true
    /// Skills from the home repo's `skills/` folder this repo's sessions are told about; nil is all of them.
    var skills: [String]?
    /// A folder in the home repo that is this repo's wiki; nil is none.
    var wiki: String?
    /// Sessions add what they learn to the wiki.
    var keepWikiUp = false

    static let fileName = "initd.json"

    /// What a repo gets: the defaults, with the repo's own entry laid over them key by key.
    static func load(_ data: Data?, repo: String) -> RepoPolicy {
        guard let data, let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return RepoPolicy() }
        var policy = RepoPolicy()
        if let defaults = object["defaults"] as? [String: Any] { policy.apply(defaults) }
        if let repos = object["repos"] as? [String: Any], let own = repos[repo] as? [String: Any] { policy.apply(own) }
        return policy
    }

    private mutating func apply(_ entry: [String: Any]) {
        if let files = entry["forbiddenFiles"] as? [String] { forbiddenFiles = files.filter { !$0.isEmpty } }
        if let on = entry["commitSummaries"] as? Bool { commitSummaries = on }
        if entry.keys.contains("skills") { skills = entry["skills"] as? [String] }
        if entry.keys.contains("wiki") { wiki = (entry["wiki"] as? String).flatMap { $0.isEmpty ? nil : $0 } }
        if let on = entry["keepWikiUp"] as? Bool { keepWikiUp = on }
    }

    /// The file with one entry (`repo` nil: the defaults) replaced, everything else kept as it was.
    static func updating(_ data: Data?, repo: String?, with policy: RepoPolicy) -> Data? {
        var object = (data.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }) ?? [:]
        var entry: [String: Any] = ["forbiddenFiles": policy.forbiddenFiles, "commitSummaries": policy.commitSummaries,
                                    "keepWikiUp": policy.keepWikiUp]
        entry["skills"] = policy.skills.map { $0 as Any } ?? NSNull()
        entry["wiki"] = policy.wiki.map { $0 as Any } ?? NSNull()
        if let repo {
            var repos = object["repos"] as? [String: Any] ?? [:]
            repos[repo] = entry
            object["repos"] = repos
        } else {
            object["defaults"] = entry
        }
        return try? JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
    }

    // MARK: Forbidden files

    /// The rule a path breaks, or nil. A rule without a slash matches the file's name anywhere in the repo; one with a
    /// slash matches the path from the repo's root.
    func forbidden(_ path: String, root: String) -> String? {
        let relative = path.hasPrefix(root + "/") ? String(path.dropFirst(root.count + 1)) : path
        let name = (relative as NSString).lastPathComponent
        return forbiddenFiles.first { rule in
            rule.contains("/") ? Self.matches(relative, rule) : Self.matches(name, rule)
        }
    }

    /// `*` matches any run of characters; matching ignores case, as the Mac's file system does.
    static func matches(_ text: String, _ pattern: String) -> Bool {
        let parts = pattern.lowercased().components(separatedBy: "*")
        var rest = Substring(text.lowercased())
        guard rest.hasPrefix(parts[0]) else { return false }
        rest = rest.dropFirst(parts[0].count)
        if parts.count == 1 { return rest.isEmpty }
        for part in parts.dropFirst().dropLast() where !part.isEmpty {
            guard let range = rest.range(of: part) else { return false }
            rest = rest[range.upperBound...]
        }
        return rest.hasSuffix(parts.last!)
    }

    /// The rule a shell command breaks by writing a forbidden file (`> AGENTS.md`, `touch`, `cp`, `mv`, `tee`,
    /// `git mv`), or nil. Reading or removing one is fine.
    func forbiddenWrite(in command: String, root: String) -> String? {
        guard !forbiddenFiles.isEmpty else { return nil }
        let writers: Set<String> = ["touch", "cp", "mv", "tee", "ln", "install", "rsync"]
        let parts = command.replacingOccurrences(of: "&&", with: "\n").replacingOccurrences(of: "||", with: "\n")
            .split(whereSeparator: { $0 == "\n" || $0 == ";" || $0 == "|" })
        for part in parts {
            let words = part.split(whereSeparator: { $0 == " " || $0 == "\t" }).map { $0.filter { $0 != "\"" && $0 != "'" } }
            // Redirection: whatever follows > or >> is written.
            for (index, word) in words.enumerated() {
                var target: String?
                if word == ">" || word == ">>" { target = words.indices.contains(index + 1) ? words[index + 1] : nil }
                else if word.hasPrefix(">>") { target = String(word.dropFirst(2)) }
                else if word.hasPrefix(">"), !word.hasPrefix(">&") { target = String(word.dropFirst()) }
                if let target, !target.isEmpty, let rule = forbidden(target, root: root) { return rule }
            }
            guard let first = words.first else { continue }
            let verb = first == "git" && words.count > 1 ? words[1] : first
            guard writers.contains(verb) || (first == "git" && verb == "mv") else { continue }
            // The last operand is what gets written (cp, mv, ln); for touch and tee every operand is.
            let operands = words.dropFirst(first == "git" ? 2 : 1).filter { !$0.hasPrefix("-") }
            let written = verb == "touch" || verb == "tee" ? Array(operands) : operands.last.map { [$0] } ?? []
            if let rule = written.lazy.compactMap({ forbidden($0, root: root) }).first { return rule }
        }
        return nil
    }

    /// What the session is told when it tries.
    static func refusal(_ rule: String) -> String {
        "This repo's rules (the home repo's \(fileName)) don't allow \(rule). Leave it out, or ask the user to change the rule."
    }
}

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
