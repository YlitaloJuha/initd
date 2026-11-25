import Foundation

/// What a health check found.
enum HealthState: Equatable {
    case passes, fails, notApplicable, couldNotTell
}

/// Must: a security risk, or Claude can't verify its own work. Should: it materially improves results or hygiene.
enum HealthPriority: Equatable {
    case must, should
}

/// The question each group of checks answers.
enum HealthGroup: CaseIterable {
    case feedback, instructions, safety, collaboration

    var title: String {
        switch self {
        case .feedback: return "Feedback loop"
        case .instructions: return "Instructions"
        case .safety: return "Safety"
        case .collaboration: return "Collaboration"
        }
    }

    var question: String {
        switch self {
        case .feedback: return "Can Claude check its own work?"
        case .instructions: return "Does Claude know what it can't see?"
        case .safety: return "Is it safe to let Claude run here?"
        case .collaboration: return "Will a teammate's change read cleanly?"
        }
    }
}

/// One check as the catalogue describes it: what it is about and why it matters. What it found is a `HealthResult`.
struct HealthCheck {
    let id: String
    /// A short name, for settings and prompts: "Secrets files".
    let title: String
    let group: HealthGroup
    let priority: HealthPriority
    /// A failure here is the one thing allowed to mark the repo in the sidebar: a secret may be committed.
    var alarm = false
    /// The reason, two or three sentences, for the "Why?" disclosure.
    let why: String
    /// Pages that back the reason; every one is in `TeachingSources.all`.
    var sources: [TeachingSource] = []
}

/// Every health check and its copy. The wording is the product: plain, specific, no exclamation marks, nothing the
/// research could not back. The line a check shows depends on what it found, so it is written in `HealthChecks`.
enum HealthCatalog {
    static let all: [HealthCheck] = [
        HealthCheck(
            id: "S1", title: "Secrets files", group: .safety, priority: .must, alarm: true,
            why: "Anything in git is copied to every clone and every push, and Claude reads it like any other file. Removing the file now doesn't remove it from history, so treat what it held as exposed and rotate it.",
            sources: [TeachingSources.pushProtection]
        ),
        HealthCheck(
            id: "S2", title: "Key-shaped strings", group: .safety, priority: .must, alarm: true,
            why: "Keys from AWS, GitHub, Slack and Anthropic have formats that are easy to recognise, and so do private keys. One in the code is exposed to everyone with the repo and to every tool that reads it, Claude included. Revoke it first: deleting the line isn't enough.",
            sources: [TeachingSources.pushProtection]
        ),
        HealthCheck(
            id: "F1", title: "Test command", group: .feedback, priority: .must,
            why: "The most consistent advice for working with agents is to give them a check to run. With one known test command Claude can check a change before it says it's done; without one it guesses, and you become the test runner.",
            sources: [TeachingSources.claudeBestPractices]
        ),
        HealthCheck(
            id: "I1", title: "Instruction file", group: .instructions, priority: .must,
            why: "An instruction file holds what Claude can't see in the code: the commands to run, the traps, the decisions. Keep it short: in a 2026 study, context files raised agents' cost by over 20%, and overviews of the folder layout didn't help.",
            sources: [TeachingSources.agentsMD, TeachingSources.agentsStudy]
        ),
        HealthCheck(
            id: "F2", title: "Test command in the instructions", group: .feedback, priority: .must,
            why: "Claude reads the instruction file at the start of every session. Anthropic's guidance is to put in it only what Claude can't find by reading the repo, and the exact test, lint and type-check commands, including how to run one test file, come first.",
            sources: [TeachingSources.claudeBestPractices]
        ),
        HealthCheck(
            id: "I3", title: "Dead references", group: .instructions, priority: .must,
            why: "Agents follow what instruction files tell them, so a path or command that no longer exists sends Claude looking for something that isn't there. Claude Code's own `/doctor prompt-audit` looks for the same thing.",
            sources: [TeachingSources.agentsStudy, TeachingSources.claudeMemory]
        ),
        HealthCheck(
            id: "I2", title: "AGENTS.md and CLAUDE.md", group: .instructions, priority: .must,
            why: "Claude Code reads AGENTS.md only when there's no CLAUDE.md, while most other coding agents read AGENTS.md. With both and no import, people edit one while Claude follows the other. A line `@AGENTS.md` in CLAUDE.md joins them.",
            sources: [TeachingSources.claudeMemory, TeachingSources.agentsMD]
        ),
        HealthCheck(
            id: "P1", title: "PLC safety folders", group: .safety, priority: .must,
            why: "Code that guards people and machines should change only when a person decides to change it. A line in the instructions asks Claude not to touch it; a deny rule in `.claude/settings.json` makes Claude's edit tools refuse, in every permission mode. Shell commands can still write files unless the sandbox is on.",
            sources: [TeachingSources.claudeBestPractices]
        ),
        HealthCheck(
            id: "F5", title: "Linter", group: .feedback, priority: .should,
            why: "A linter flags likely mistakes in seconds, and good ones explain each rule. Claude can run it after every change, and unlike a line in the instructions, a lint rule holds every time.",
            sources: [TeachingSources.ruffRules, TeachingSources.claudeBestPractices]
        ),
        HealthCheck(
            id: "F7", title: "Strict types", group: .feedback, priority: .should,
            why: "A type checker catches values used the wrong way before anything runs, and TypeScript's strict mode turns on the checks that catch the most. It's fast feedback Claude can run after every change."
        ),
        HealthCheck(
            id: "F9", title: "Tests in CI", group: .feedback, priority: .should,
            why: "CI runs the same checks on every change, whoever or whatever wrote it. It also lets you review an agent's pull request by its evidence instead of running it yourself.",
            sources: [TeachingSources.scorecard]
        ),
        HealthCheck(
            id: "S3", title: ".gitignore", group: .safety, priority: .should,
            why: "Build output and caches change on every run. Tracked, they bury real changes in noise and make every diff, Claude's included, look bigger than it is. A `.env` that isn't ignored is one `git add -A` away from being committed."
        ),
        HealthCheck(
            id: "C3", title: "Line endings", group: .collaboration, priority: .should,
            why: "In a team that edits on both Windows and Mac, line endings can flip with every save. Without a rule in `.gitattributes`, a one-line change can show as the whole file changing, which hides the real change from review.",
            sources: [TeachingSources.gitattributes]
        ),
        HealthCheck(
            id: "I4", title: "Instruction file length", group: .instructions, priority: .should,
            why: "Anthropic's guidance is to keep each CLAUDE.md under 200 lines, because all of it is loaded into every session. Rules for one folder can move to .claude/rules with a `paths` filter, and procedures to skills, so they load only when needed.",
            sources: [TeachingSources.claudeMemory, TeachingSources.instructionBloat]
        ),
        HealthCheck(
            id: "I7", title: "Personal Claude files", group: .instructions, priority: .should,
            why: "`CLAUDE.local.md` and `.claude/settings.local.json` hold your own instructions and the commands you've allowed. Committed, they become everyone's, including permissions you granted only for yourself.",
            sources: [TeachingSources.claudeMemory, TeachingSources.claudeSettings]
        ),
    ]

    private static let byID = Dictionary(uniqueKeysWithValues: all.map { ($0.id, $0) })

    static func check(_ id: String) -> HealthCheck {
        guard let check = byID[id] else { preconditionFailure("unknown health check \(id)") }
        return check
    }

    static func contains(_ id: String) -> Bool { byID[id] != nil }
}
