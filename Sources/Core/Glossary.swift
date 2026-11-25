import Foundation

/// One term a busy engineer may meet in the app, explained in one sentence.
struct GlossaryTerm: Hashable, Identifiable {
    enum Era: Hashable { case classic, aiEra, yours }

    /// How the term is shown: "Lockfile", "CI (continuous integration)".
    let term: String
    /// The one-sentence definition, in sentence case, at most 200 characters.
    let definition: String
    /// Other spellings that should be explained too ("lock file", "CI"). The term itself is always matched,
    /// minus any part in brackets.
    var aliases: [String] = []
    /// A short caveat where the research found disagreement or a nuance worth knowing.
    var note: String?
    /// A page that was read for the research; nil where none was checked.
    var source: TeachingSource?
    var era: Era = .classic

    var id: String { term.lowercased() }

    /// Every spelling that counts as this term, longest first.
    var spellings: [String] {
        let all = [Self.bare(term)] + aliases
        return Array(Set(all)).sorted { $0.count != $1.count ? $0.count > $1.count : $0 < $1 }
    }

    /// "CI (continuous integration)" -> "CI".
    static func bare(_ term: String) -> String {
        guard let open = term.firstIndex(of: "(") else { return term }
        return term[..<open].trimmingCharacters(in: .whitespaces)
    }
}

/// The glossary: 48 terms from the standards research (classic and AI-era), each one sentence. It is data, read by
/// the term popovers and by ⌘K through `search(_:)`; it is never loaded into Claude's sessions.
/// A home repo may add or override terms with a `glossary.md` of lines `- **Term**: definition` (`parseOverrides`).
enum Glossary {
    static let terms: [GlossaryTerm] = classic + aiEra

    private static let classic: [GlossaryTerm] = [
        GlossaryTerm(term: "Atomic commit", definition: "One commit that makes one logical change and leaves the build working."),
        GlossaryTerm(term: "Conventional Commits", definition: "A commit-subject format (feat:, fix:, feat!:) that tools can read to bump versions and draft release notes.",
                     aliases: ["Conventional Commit"], note: "A team choice, not a universal norm: follow it where a repo has opted in.",
                     source: TeachingSources.conventionalCommits),
        GlossaryTerm(term: "Commit trailer", definition: "A Key: value line at the end of a commit message, such as Co-authored-by: or Signed-off-by:.",
                     aliases: ["trailer"], source: TeachingSources.coAuthors),
        GlossaryTerm(term: "Semantic Versioning (SemVer)", definition: "MAJOR.MINOR.PATCH, where MAJOR breaks compatibility, MINOR adds features and PATCH fixes bugs.",
                     aliases: ["SemVer"], source: TeachingSources.semver),
        GlossaryTerm(term: "Changelog", definition: "A curated, human-written list of notable changes per release, newest first, with an Unreleased section.",
                     note: "Keep a Changelog advises against changelogs made from commit logs, while Conventional Commits tools generate them. A draft from commits that a person edits is a middle way.",
                     source: TeachingSources.keepAChangelog),
        GlossaryTerm(term: "Trunk-based development", definition: "Everyone merges small changes into main often instead of keeping long-lived branches.",
                     aliases: ["trunk-based"], source: TeachingSources.trunkBased),
        GlossaryTerm(term: "Feature flag", definition: "A switch that lets unfinished code ship to main without being active for users.", aliases: ["feature toggle"]),
        GlossaryTerm(term: "Small PR", definition: "A pull request that does one self-contained thing, small enough to review properly in one sitting.",
                     aliases: ["small pull request"], note: "Google's guidance: about 100 changed lines is often reasonable; 1,000 is usually too large.",
                     source: TeachingSources.smallCLs),
        GlossaryTerm(term: "Stacked PRs", definition: "A chain of dependent pull requests; useful, but no substitute for splitting work well.",
                     aliases: ["stacked PR", "stacked pull requests"], source: TeachingSources.stackedPRs),
        GlossaryTerm(term: "CODEOWNERS", definition: "A file that maps paths to the people or teams who must review changes there.",
                     aliases: ["code owners"], source: TeachingSources.codeOwners),
        GlossaryTerm(term: "Branch protection", definition: "Server-side rules on a branch, such as required reviews and checks, that no local tool can bypass.",
                     aliases: ["ruleset"], source: TeachingSources.scorecard),
        GlossaryTerm(term: "EditorConfig", definition: "A small file that makes every editor use the same indentation, line endings and final newline.",
                     aliases: [".editorconfig"], source: TeachingSources.editorConfig),
        GlossaryTerm(term: "Line-ending normalisation", definition: "Git storing text files with LF so Windows and Mac edits don't create noise diffs (* text=auto).",
                     aliases: ["line endings", "line-ending", "normalised line endings"], source: TeachingSources.gitattributes),
        GlossaryTerm(term: "Lockfile", definition: "A committed file pinning the exact versions of every dependency so installs are identical everywhere.",
                     aliases: ["lock file"]),
        GlossaryTerm(term: "Toolchain pinning", definition: "Declaring the exact language or runtime version the repo expects.", aliases: ["pinned toolchain"]),
        GlossaryTerm(term: "Reproducible build", definition: "The same source and instructions produce bit-for-bit identical output.", source: TeachingSources.reproducibleBuilds),
        GlossaryTerm(term: "SBOM", definition: "A machine-readable list of every component in a piece of software (SPDX or CycloneDX).",
                     aliases: ["software bill of materials"], source: TeachingSources.sbom),
        GlossaryTerm(term: "SPDX identifier", definition: "A standard short name for a licence, such as MIT or Apache-2.0.", aliases: ["SPDX"], source: TeachingSources.reuse),
        GlossaryTerm(term: "Pre-commit hook", definition: "A script that runs before a commit is recorded and can stop it.", aliases: ["pre-commit"], source: TeachingSources.preCommit),
        GlossaryTerm(term: "Linter", definition: "A tool that flags likely bugs and bad patterns, ideally explaining why.", aliases: ["lint rule", "lint"],
                     source: TeachingSources.ruffRules),
        GlossaryTerm(term: "Formatter", definition: "A tool that rewrites code to one style so diffs show only real changes."),
        GlossaryTerm(term: "Type checker", definition: "A tool that proves values are used consistently with their types before the code runs.",
                     aliases: ["type checking", "type-check", "strict mode"]),
        GlossaryTerm(term: "Test pyramid", definition: "Many fast unit tests, fewer integration tests, few end-to-end tests.",
                     note: "The best shape is debated; what matters is fast, trustworthy feedback."),
        GlossaryTerm(term: "Mutation testing", definition: "Deliberately breaking the code to check that the tests notice.",
                     note: "Thoughtworks moved it to Adopt in November 2026 as a way to steer AI-generated code without reading every line."),
        GlossaryTerm(term: "CI (continuous integration)", definition: "Every change is built and tested automatically before it merges.",
                     aliases: ["continuous integration"], source: TeachingSources.scorecard),
        GlossaryTerm(term: "12-factor config", definition: "Settings and secrets come from the environment, not from code.", aliases: ["12-factor", "twelve-factor"],
                     note: "The 12-factor page was last updated in 2017, and it fits services rather than PLC or desktop apps.",
                     source: TeachingSources.twelveFactor),
        GlossaryTerm(term: "Secret scanning", definition: "Automatic detection of keys and tokens, ideally blocking the push before they reach the server.",
                     aliases: ["push protection", "secret scanner"], source: TeachingSources.pushProtection),
        GlossaryTerm(term: "ADR (architecture decision record)", definition: "A short note recording one decision, its context and its consequences.",
                     aliases: ["architecture decision record"], source: TeachingSources.adr),
    ]

    private static let aiEra: [GlossaryTerm] = [
        GlossaryTerm(term: "Agent", definition: "A model running in a loop that reads, runs tools and edits files until a goal is met.",
                     aliases: ["coding agent"], era: .aiEra),
        GlossaryTerm(term: "Context window", definition: "Everything the model can see at once; every token in it competes for attention.",
                     source: TeachingSources.contextEngineering, era: .aiEra),
        GlossaryTerm(term: "Context engineering", definition: "Choosing the smallest set of high-signal information the agent needs for the next step.",
                     source: TeachingSources.contextEngineering, era: .aiEra),
        GlossaryTerm(term: "Context rot", definition: "The model's recall gets worse as the context fills up.", source: TeachingSources.contextEngineering, era: .aiEra),
        GlossaryTerm(term: "Progressive disclosure", definition: "Load only names and summaries up front and fetch detail when the task needs it.",
                     source: TeachingSources.contextEngineering, era: .aiEra),
        GlossaryTerm(term: "Compaction", definition: "Summarising a long conversation so work can continue in a fresh context.",
                     source: TeachingSources.contextEngineering, era: .aiEra),
        GlossaryTerm(term: "AGENTS.md", definition: "An open, tool-neutral instruction file for coding agents, stewarded by the Agentic AI Foundation.",
                     note: "Claude Code reads AGENTS.md only when there is no CLAUDE.md; a CLAUDE.md containing @AGENTS.md bridges the two.",
                     source: TeachingSources.agentsMD, era: .aiEra),
        GlossaryTerm(term: "CLAUDE.md", definition: "Claude Code's instruction file; it can import AGENTS.md with @AGENTS.md.",
                     note: "Anthropic's guidance is to keep it under 200 lines and to leave out what Claude can find by reading the code.",
                     source: TeachingSources.claudeMemory, era: .aiEra),
        GlossaryTerm(term: "Path-scoped rule", definition: "An instruction file that loads only when the agent touches matching files (.claude/rules/ with paths:).",
                     aliases: [".claude/rules"], source: TeachingSources.claudeMemory, era: .aiEra),
        GlossaryTerm(term: "Skill (SKILL.md)", definition: "A folder with instructions and optional scripts that the agent loads only when a task matches its description.",
                     aliases: ["SKILL.md"], source: TeachingSources.agentSkills, era: .aiEra),
        GlossaryTerm(term: "MCP (Model Context Protocol)", definition: "The open protocol that connects agents to external tools and data through servers.",
                     aliases: ["Model Context Protocol"], source: TeachingSources.mcp, era: .aiEra),
        GlossaryTerm(term: "Hook", definition: "A command the harness runs at a fixed point (before a tool, after an edit, before stopping) regardless of what the model decides.",
                     aliases: ["PreToolUse hook"], note: "CLAUDE.md is context, not enforcement: rules that must always hold belong in hooks or deny rules.",
                     source: TeachingSources.claudeBestPractices, era: .aiEra),
        GlossaryTerm(term: "Deny rule", definition: "A permission rule that blocks a tool call in every mode, for example reading .env.",
                     note: "A deny rule stops Claude's own tools; a shell script that opens the file is only stopped when the sandbox is on.",
                     source: TeachingSources.claudeBestPractices, era: .aiEra),
        GlossaryTerm(term: "Sandbox", definition: "An operating-system boundary that limits which files and networks the agent's commands can reach.",
                     source: TeachingSources.agentSandboxing, era: .aiEra),
        GlossaryTerm(term: "Subagent", definition: "A separate agent with its own context, used for parallel work or an unbiased review.",
                     aliases: ["sub-agent"], source: TeachingSources.claudeBestPractices, era: .aiEra),
        GlossaryTerm(term: "Worktree", definition: "An extra checkout of the same repo so parallel sessions can't trample each other's files.",
                     source: TeachingSources.claudeBestPractices, era: .aiEra),
        GlossaryTerm(term: "Plan-then-implement", definition: "Agree a written plan or spec first, then build in small verified steps.",
                     source: TeachingSources.claudeBestPractices, era: .aiEra),
        GlossaryTerm(term: "Eval", definition: "A repeatable test of agent behaviour, graded by code, a model or a person (pass@k: at least one of k tries succeeds; pass^k: all k succeed).",
                     source: TeachingSources.evals, era: .aiEra),
        GlossaryTerm(term: "Prompt injection", definition: "Instructions hidden in content the agent reads; dangerous when one agent has private data, untrusted input and a way to send data out.",
                     aliases: ["lethal trifecta"], source: TeachingSources.lethalTrifecta, era: .aiEra),
        GlossaryTerm(term: "Risk-tiered review", definition: "Review depth matched to what a change could break; humans own the risky, irreversible changes.",
                     aliases: ["risk tier", "risk-tiered"], source: TeachingSources.riskTiered, era: .aiEra),
    ]

    /// The term with this name or spelling, ignoring case.
    static func term(named name: String, in terms: [GlossaryTerm] = Glossary.terms) -> GlossaryTerm? {
        let wanted = name.lowercased()
        return terms.first { $0.id == wanted || $0.spellings.contains { $0.lowercased() == wanted } }
    }

    // MARK: Search (⌘K)

    /// Terms for a typed query, best first: a name that starts with the query, then a word in the name that does,
    /// then any match in the name, an alias or the definition. Every word of the query must match. Empty query: nothing.
    static func search(_ query: String, in terms: [GlossaryTerm] = Glossary.terms, limit: Int = 20) -> [GlossaryTerm] {
        let words = query.lowercased().split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return [] }
        var scored: [(rank: Int, term: GlossaryTerm)] = []
        for term in terms {
            let name = term.term.lowercased()
            let names = [name] + term.spellings.map { $0.lowercased() }
            let all = (names + [term.definition.lowercased(), term.note?.lowercased() ?? ""]).joined(separator: " ")
            guard words.allSatisfy({ all.contains($0) }) else { continue }
            let phrase = words.joined(separator: " ")
            let rank: Int
            if names.contains(phrase) { rank = 0 }
            else if names.contains(where: { $0.hasPrefix(phrase) }) { rank = 1 }
            else if names.contains(where: { name in name.split(whereSeparator: { !$0.isLetter && !$0.isNumber }).contains { $0.hasPrefix(words[0]) } }) { rank = 2 }
            else if words.allSatisfy({ word in names.contains { $0.contains(word) } }) { rank = 3 }
            else { rank = 4 }
            scored.append((rank, term))
        }
        return scored.sorted { $0.rank != $1.rank ? $0.rank < $1.rank : $0.term.term.lowercased() < $1.term.term.lowercased() }
            .prefix(limit).map(\.term)
    }

    // MARK: Overrides from the home repo

    /// Terms from a markdown file of lines `- **Term**: definition`. Other lines are ignored.
    static func parseOverrides(_ markdown: String) -> [GlossaryTerm] {
        var found: [GlossaryTerm] = []
        for raw in markdown.components(separatedBy: .newlines) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            guard line.hasPrefix("- **") || line.hasPrefix("* **") else { continue }
            let rest = line.dropFirst(4)
            guard let close = rest.range(of: "**") else { continue }
            let term = rest[..<close.lowerBound].trimmingCharacters(in: .whitespaces)
            var definition = rest[close.upperBound...].trimmingCharacters(in: .whitespaces)
            if definition.hasPrefix(":") { definition = String(definition.dropFirst()).trimmingCharacters(in: .whitespaces) }
            guard !term.isEmpty, !definition.isEmpty else { continue }
            found.append(GlossaryTerm(term: term, definition: sentence(definition), era: .yours))
        }
        return found
    }

    /// The glossary with a home repo's own terms: a term with the same name replaces the built-in one.
    static func merged(with overrides: [GlossaryTerm], base: [GlossaryTerm] = Glossary.terms) -> [GlossaryTerm] {
        var result = base
        for term in overrides {
            if let index = result.firstIndex(where: { $0.id == term.id || GlossaryTerm.bare($0.term).lowercased() == term.id }) {
                result[index] = term
            } else {
                result.append(term)
            }
        }
        return result
    }

    private static func sentence(_ text: String) -> String {
        var text = text
        if let first = text.first, first.isLowercase { text = first.uppercased() + text.dropFirst() }
        if let last = text.last, !".?".contains(last) { text += "." }
        return text
    }

    // MARK: Finding terms in text

    /// A known term found in a piece of text.
    struct Match: Equatable {
        let range: Range<String.Index>
        let term: GlossaryTerm
    }

    /// The first occurrence of each known term in `text`, as whole words, ignoring case (all-capital spellings such
    /// as CI must match exactly), longest spelling first so "Pre-commit hook" wins over "Hook". Terms in `excluding`
    /// (by id) are skipped. Parts of paths and file names ("ci" in "ci.yml") never match.
    static func matches(in text: String, terms: [GlossaryTerm] = Glossary.terms, excluding: Set<String> = []) -> [Match] {
        let candidates = terms.filter { !excluding.contains($0.id) }
            .flatMap { term in term.spellings.map { (spelling: $0, term: term) } }
            .sorted { $0.spelling.count > $1.spelling.count }
        var taken: [Range<String.Index>] = []
        var seen = Set<String>()
        var found: [Match] = []
        for candidate in candidates where !seen.contains(candidate.term.id) {
            let exact = candidate.spelling.contains { $0.isLetter } && candidate.spelling == candidate.spelling.uppercased()
            var searchStart = text.startIndex
            while let range = text.range(of: candidate.spelling, options: exact ? [] : [.caseInsensitive], range: searchStart..<text.endIndex) {
                searchStart = range.upperBound
                guard let whole = wholeWord(range, in: text), !taken.contains(where: { $0.overlaps(whole) }) else { continue }
                taken.append(whole)
                seen.insert(candidate.term.id)
                found.append(Match(range: whole, term: candidate.term))
                break
            }
        }
        return found.sorted { $0.range.lowerBound < $1.range.lowerBound }
    }

    /// For texts shown in order on one screen, the term ids each text may explain: a term is explained only where it
    /// first appears. Pass the result to `matches(in:excluding:)` as everything the text may not explain.
    static func firstOccurrences(in texts: [String], terms: [GlossaryTerm] = Glossary.terms) -> [Set<String>] {
        var seen = Set<String>()
        var result: [Set<String>] = []
        for text in texts {
            result.append(seen)
            for match in matches(in: text, terms: terms, excluding: seen) { seen.insert(match.term.id) }
        }
        return result
    }

    /// The match widened by a plural "s" or "es", or nil when it is part of a longer word, path or file name.
    private static func wholeWord(_ range: Range<String.Index>, in text: String) -> Range<String.Index>? {
        func isWord(_ c: Character) -> Bool { c.isLetter || c.isNumber || c == "_" }
        func joins(_ c: Character) -> Bool { c == "." || c == "-" || c == "/" || c == "@" }
        if range.lowerBound > text.startIndex {
            let before = text[text.index(before: range.lowerBound)]
            if isWord(before) || before == "/" { return nil }
            if joins(before), text.index(before: range.lowerBound) > text.startIndex,
               isWord(text[text.index(text.index(before: range.lowerBound), offsetBy: -1)]) { return nil }
        }
        var end = range.upperBound
        for suffix in ["es", "s"] where text[end...].hasPrefix(suffix) {
            let after = text.index(end, offsetBy: suffix.count)
            if after == text.endIndex || !isWord(text[after]) { end = after; break }
        }
        guard end < text.endIndex else { return range.lowerBound..<end }
        let after = text[end]
        if isWord(after) { return nil }
        if joins(after) {
            let next = text.index(after: end)
            if next < text.endIndex, isWord(text[next]) || text[next] == "/" { return nil }
        }
        return range.lowerBound..<end
    }
}
