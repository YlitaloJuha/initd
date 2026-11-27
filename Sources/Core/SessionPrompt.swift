import CryptoKit
import Foundation

// Everything a Claude session starts with is assembled here, in one place: the text appended to Claude Code's own
// system prompt, the launch arguments that are part of the contract, and a hash of the text. The Home screen shows
// the same parts, so what it says a session is given is exactly what is sent.

/// A file the session is given: a short label ("house-rules.md"), the absolute path it was read from, and its text.
struct PromptSource: Equatable {
    let label: String
    let path: String
    let text: String
}

/// A skill in the home repo: its name, the `description:` from its front matter, and its file.
struct PromptSkill: Equatable {
    let name: String
    let description: String?
    let path: String
}

/// A colleague's branch looked at without checking it out.
struct ReadOnlyBranch: Equatable {
    let ref: String
    let author: String?
    /// The branch it is compared with, for `git diff <base>...<ref>`.
    let base: String
}

/// What the assembler reads. Built from disk by the app (`SessionSources`), by hand in tests.
struct SessionInputs: Equatable {
    var repoName: String
    var repoPath: String
    /// The home repo, when there is one.
    var homePath: String?
    var houseRules: PromptSource?
    /// `projects/<repo>.md` in the home repo.
    var projectNotes: PromptSource?
    /// Skills in the home repo's `skills/` folder: listed by name in the prompt, read by Claude on demand.
    var skills: [PromptSkill] = []
    /// Skills in the home repo's `.claude/skills`: Claude Code finds them itself through `--add-dir`. Shown, never sent.
    var nativeSkills: [PromptSkill] = []
    /// Instruction files Claude Code loads by itself (the repo's CLAUDE.md, the user's ~/.claude/CLAUDE.md). Shown and
    /// checked for repeated rules, never added to the prompt.
    var loadedByClaudeCode: [PromptSource] = []
    var readOnly: ReadOnlyBranch?
    /// What the home repo's `initd.json` sets for this repo (defaults when there is no file).
    var policy = RepoPolicy()

    var isHome: Bool { homePath != nil && homePath == repoPath }
}

/// One piece of the appended prompt, as sent.
struct PromptPart: Equatable {
    enum Kind: String, CaseIterable {
        case gitPolicy, houseRules, projectNotes, skills, repoRules, readOnly
    }

    let kind: Kind
    /// "House rules"
    let title: String
    /// Where it comes from: a file label, or "built in".
    let source: String
    /// The file to open; nil when built in.
    let path: String?
    /// Exactly the text sent for this part.
    let text: String
    /// Lines of the source file (or of the text, when built in).
    let lines: Int
    let warnings: [String]

    var characters: Int { text.count }
    /// Characters ÷ 4: a rough count, always shown with "≈".
    var approxTokens: Int { SessionAssembler.approxTokens(characters) }
    var sha256: String { SessionAssembler.sha256(text) }
}

/// The same rule written in more than one loaded file: one fact should live in one place.
struct RuleOverlap: Equatable {
    /// The rule as first written.
    let rule: String
    /// The files it appears in, in loading order.
    let sources: [String]
}

/// What `--append-system-prompt` carries, with its parts and hash.
struct SessionPrompt: Equatable {
    let parts: [PromptPart]
    /// The parts joined by a blank line. Empty when there is nothing to append.
    let text: String
    /// SHA-256 of the exact UTF-8 bytes of `text`, in hex.
    let sha256: String
    /// What was left out on purpose, and why.
    let notes: [String]
    /// Rules repeated across loaded files, sent ones and those Claude Code loads itself.
    let overlaps: [RuleOverlap]

    var approxTokens: Int { SessionAssembler.approxTokens(text.count) }
    var warnings: [String] { parts.flatMap(\.warnings) }

    /// What is kept with a saved conversation, to notice later that the rules changed.
    var record: PromptRecord {
        PromptRecord(version: SessionAssembler.version, sha256: sha256,
                     parts: parts.map { PromptRecord.Entry(title: $0.title, source: $0.source, sha256: $0.sha256) })
    }
}

enum SessionAssembler {
    /// Bump when the wording or the layout of the prompt changes on purpose.
    static let version = 1
    /// Above this, house rules get a warning: long instruction files are followed less closely.
    static let longRules = 200
    /// A document longer than this is cut, and the prompt says where the rest is. Never cut silently.
    static let cutAt = 100_000
    /// The label used for parts that come from the app itself.
    static let builtIn = "built in"

    static func approxTokens(_ characters: Int) -> Int { (characters + 3) / 4 }

    static func sha256(_ text: String) -> String {
        SHA256.hash(data: Data(text.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    static func prompt(_ inputs: SessionInputs) -> SessionPrompt {
        var parts: [PromptPart] = []
        var notes: [String] = []

        if inputs.readOnly == nil {
            // Commit summaries are the default; the home repo can turn them off per repo.
            let git = GitPolicy.instruction + (inputs.policy.commitSummaries ? "\n" + CommitMessageCheck.instruction : "")
            parts.append(PromptPart(kind: .gitPolicy, title: "Git policy", source: builtIn, path: nil, text: "# Git in this app\n" + git,
                                    lines: lineCount(git), warnings: []))
        }

        if let rules = inputs.houseRules, let home = inputs.homePath {
            if inputs.isHome && rules.label == "CLAUDE.md" {
                // Claude Code already loads CLAUDE.md in its own repo; adding it again would say everything twice.
                notes.append("CLAUDE.md is loaded by Claude Code itself in the home repo, so it is not added again.")
            } else {
                let (body, cut) = fitted(rules)
                var warnings: [String] = []
                let lines = lineCount(rules.text)
                if lines > longRules {
                    warnings.append("House rules are \(lines) lines. Long instruction files are followed less reliably; move rules that apply to only some repos into those repos.")
                }
                if cut { warnings.append(cutWarning(rules.label)) }
                let text = "# House rules\nFrom the user's home repo at \(home). They apply in every repo.\n"
                    + "<house_rules file=\"\(rules.label)\">\n\(body)\n</house_rules>"
                parts.append(PromptPart(kind: .houseRules, title: "House rules", source: rules.label, path: rules.path,
                                        text: text, lines: lines, warnings: warnings))
            }
        }

        if let notesFile = inputs.projectNotes {
            let (body, cut) = fitted(notesFile)
            let text = "# Notes for this project\nFrom the user's home repo; they apply only in \(inputs.repoName).\n"
                + "<project_notes file=\"\(notesFile.label)\">\n\(body)\n</project_notes>"
            parts.append(PromptPart(kind: .projectNotes, title: "Project notes", source: notesFile.label, path: notesFile.path,
                                    text: text, lines: lineCount(notesFile.text), warnings: cut ? [cutWarning(notesFile.label)] : []))
        }

        if !inputs.skills.isEmpty, let home = inputs.homePath {
            let list = inputs.skills.map { skill in "- \(skill.name)" + (skill.description.map { ": \($0)" } ?? "") }
            let text = (["# The user's skills",
                         "They live in \(home)/skills. Before a task one of them covers, read its file and follow it."] + list)
                .joined(separator: "\n")
            parts.append(PromptPart(kind: .skills, title: "Skills", source: "skills/", path: home + "/skills",
                                    text: text, lines: list.count, warnings: []))
        }

        if inputs.readOnly == nil, let home = inputs.homePath, !inputs.policy.forbiddenFiles.isEmpty || inputs.policy.wiki != nil {
            var lines = ["# This repo's rules", "From the user's home repo (\(RepoPolicy.fileName))."]
            if !inputs.policy.forbiddenFiles.isEmpty {
                lines.append("- Don't create or edit these files: \(inputs.policy.forbiddenFiles.joined(separator: ", ")). initd refuses it.")
            }
            if let wiki = inputs.policy.wiki {
                let folder = (home as NSString).appendingPathComponent(wiki)
                lines.append("- The wiki for this repo is \(folder). Read the pages that touch your task before you start.")
                if inputs.policy.keepWikiUp {
                    lines.append("- When you learn something about this repo that will still hold next month, add it to the wiki in a line or two.")
                }
            }
            parts.append(PromptPart(kind: .repoRules, title: "Repo rules", source: RepoPolicy.fileName,
                                    path: (home as NSString).appendingPathComponent(RepoPolicy.fileName),
                                    text: lines.joined(separator: "\n"), lines: lines.count - 2, warnings: []))
        }

        if let branch = inputs.readOnly {
            let text = "# Read-only branch\n"
                + "The user is viewing \(branch.ref) read-only; it belongs to \(branch.author ?? "a colleague"). "
                + "Inspect it with git commands that take a ref (git log, git show, git diff \(branch.base)...\(branch.ref)). "
                + "Don't check it out, change files, commit or push: initd blocks edits in this conversation."
            parts.append(PromptPart(kind: .readOnly, title: "Read-only notice", source: builtIn, path: nil, text: text,
                                    lines: 1, warnings: []))
        }

        let text = parts.map(\.text).joined(separator: "\n\n")
        var compared: [(String, String)] = []
        if let rules = parts.first(where: { $0.kind == .houseRules }), let file = inputs.houseRules { compared.append((rules.source, file.text)) }
        if let notesFile = inputs.projectNotes { compared.append((notesFile.label, notesFile.text)) }
        compared += inputs.loadedByClaudeCode.map { ($0.label, $0.text) }
        return SessionPrompt(parts: parts, text: text, sha256: sha256(text), notes: notes, overlaps: RuleOverlaps.find(compared))
    }

    static func lineCount(_ text: String) -> Int {
        let trimmed = trimmedEnd(text)
        return trimmed.isEmpty ? 0 : trimmed.split(separator: "\n", omittingEmptySubsequences: false).count
    }

    private static func trimmedEnd(_ text: String) -> String {
        var text = Substring(text)
        while let last = text.last, last.isWhitespace { text = text.dropLast() }
        return String(text)
    }

    /// The document as sent: trailing whitespace trimmed, cut at `cutAt` with a line saying where the rest is.
    private static func fitted(_ source: PromptSource) -> (String, Bool) {
        let body = trimmedEnd(source.text)
        guard body.count > cutAt else { return (body, false) }
        return (String(body.prefix(cutAt)) + "\n[Cut at 100,000 characters; the rest is in \(source.path).]", true)
    }

    private static func cutWarning(_ label: String) -> String {
        "Cut at 100,000 characters: the end of \(label) never reaches Claude."
    }
}

/// Finds a rule written in two loaded files. Compares list items and sentences after lowercasing and dropping
/// punctuation; lines under three words ("Tests.", headings) are ignored, as they are too short to mean the same rule.
enum RuleOverlaps {
    static func find(_ sources: [(label: String, text: String)]) -> [RuleOverlap] {
        var order: [String] = []
        var seen: [String: (rule: String, sources: [String])] = [:]
        for (label, text) in sources {
            var inFence = false
            for raw in text.components(separatedBy: "\n") {
                let line = raw.trimmingCharacters(in: .whitespaces)
                if line.hasPrefix("```") { inFence.toggle(); continue }
                if inFence || line.isEmpty || line.hasPrefix("#") || line.hasPrefix("<") || line.hasPrefix("|") { continue }
                let rule = listItem(line)
                let key = normalised(rule)
                guard key.split(separator: " ").count >= 3 else { continue }
                if var entry = seen[key] {
                    if !entry.sources.contains(label) { entry.sources.append(label) }
                    seen[key] = entry
                } else {
                    seen[key] = (rule, [label])
                    order.append(key)
                }
            }
        }
        return order.compactMap { key in
            guard let entry = seen[key], entry.sources.count > 1 else { return nil }
            return RuleOverlap(rule: entry.rule, sources: entry.sources)
        }
    }

    /// "- Prefer the standard library." -> "Prefer the standard library."
    static func listItem(_ line: String) -> String {
        var text = Substring(line)
        if let first = text.first, "-*+".contains(first) {
            text = text.dropFirst()
        } else if let dot = text.firstIndex(where: { $0 == "." || $0 == ")" }), dot > text.startIndex,
                  text[text.startIndex..<dot].allSatisfy(\.isNumber) {
            text = text[text.index(after: dot)...]
        }
        return text.trimmingCharacters(in: .whitespaces)
    }

    /// Lowercased, letters and digits only, single spaces.
    static func normalised(_ text: String) -> String {
        let kept = text.lowercased().unicodeScalars.map { CharacterSet.alphanumerics.contains($0) ? Character($0) : " " }
        return String(kept).split(separator: " ").joined(separator: " ")
    }
}

/// The prompt a conversation last ran with, kept beside it. Only hashes: the text itself is in the files.
struct PromptRecord: Codable, Equatable {
    struct Entry: Codable, Equatable {
        let title: String
        let source: String
        let sha256: String
    }

    var version: Int
    var sha256: String
    var parts: [Entry]
}

enum PromptDrift {
    /// One quiet line for a restored conversation whose rules changed since it last ran, or nil when nothing did
    /// (or when there is no record, as for conversations saved before records were kept).
    static func note(stored: PromptRecord?, current: PromptRecord) -> String? {
        guard let stored, stored.sha256 != current.sha256 else { return nil }
        let lead = "House rules changed since this conversation started"
        var changes: [String] = []
        for entry in current.parts {
            if let old = stored.parts.first(where: { $0.title == entry.title }) {
                if old.sha256 != entry.sha256 { changes.append(describe(entry, entry.source == SessionAssembler.builtIn ? "changed" : "edited")) }
            } else {
                changes.append(describe(entry, "added"))
            }
        }
        for old in stored.parts where !current.parts.contains(where: { $0.title == old.title }) {
            changes.append(describe(old, "removed"))
        }
        guard !changes.isEmpty else { return lead + "." }
        let shown = changes.prefix(3).joined(separator: ", ")
        let more = changes.count > 3 ? " and \(changes.count - 3) more" : ""
        return "\(lead): \(shown)\(more)."
    }

    private static func describe(_ entry: PromptRecord.Entry, _ verb: String) -> String {
        entry.source == SessionAssembler.builtIn ? "\(entry.title.lowercased()) \(verb)" : "\(entry.source) \(verb)"
    }
}

enum SkillFrontMatter {
    /// The `description:` value from a SKILL.md's front matter (between the opening and closing `---`), if any.
    static func description(in text: String) -> String? {
        let lines = text.components(separatedBy: "\n")
        guard lines.first?.trimmingCharacters(in: .whitespaces) == "---" else { return nil }
        for line in lines.dropFirst() {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed == "---" { break }
            guard trimmed.hasPrefix("description:") else { continue }
            var value = trimmed.dropFirst("description:".count).trimmingCharacters(in: .whitespaces)
            if value.count >= 2, let first = value.first, first == "\"" || first == "'", value.last == first {
                value = String(value.dropFirst().dropLast())
            }
            return value.isEmpty ? nil : value
        }
        return nil
    }
}
