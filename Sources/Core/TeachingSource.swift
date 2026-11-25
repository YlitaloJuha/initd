import Foundation

/// Where an explanation comes from: a short title and a page.
struct TeachingSource: Hashable {
    let title: String
    let url: URL

    init(_ title: String, _ address: String) {
        self.title = title
        url = URL(string: address)!
    }
}

/// The only pages the app cites. Each was fetched and read for the standards research (marked VERIFIED there), so an
/// explanation never points at a page nobody has checked. Add a page here only after reading it.
enum TeachingSources {
    // Claude Code and the AI-era formats
    static let claudeMemory = TeachingSource("Claude Code docs: memory", "https://code.claude.com/docs/en/memory")
    static let claudeBestPractices = TeachingSource("Claude Code docs: best practices", "https://code.claude.com/docs/en/best-practices")
    static let claudeSettings = TeachingSource("Claude Code docs: settings", "https://code.claude.com/docs/en/settings")
    static let agentsMD = TeachingSource("agents.md", "https://agents.md/")
    static let agentSkills = TeachingSource("Agent Skills specification", "https://agentskills.io/specification")
    static let mcp = TeachingSource("MCP specification", "https://modelcontextprotocol.io/specification/latest")
    static let contextEngineering = TeachingSource("Anthropic: effective context engineering", "https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents")
    static let evals = TeachingSource("Anthropic: demystifying evals for AI agents", "https://www.anthropic.com/engineering/demystifying-evals-for-ai-agents")
    static let agentsStudy = TeachingSource("Gloaguen et al. 2026, evaluating AGENTS.md", "https://arxiv.org/abs/2602.11988")
    static let lethalTrifecta = TeachingSource("Simon Willison: the lethal trifecta", "https://simonwillison.net/2025/Jun/16/the-lethal-trifecta/")
    static let instructionBloat = TeachingSource("Thoughtworks Radar: agent instruction bloat", "https://www.thoughtworks.com/radar/techniques/agent-instruction-bloat")
    static let agentSandboxing = TeachingSource("Thoughtworks Radar: agent sandboxing", "https://www.thoughtworks.com/radar/techniques/agent-sandboxing")
    static let riskTiered = TeachingSource("Thoughtworks Radar: risk-tiered human oversight", "https://www.thoughtworks.com/radar/techniques/risk-tiered-human-oversight")
    static let stackedPRs = TeachingSource("Thoughtworks Radar: stacked pull requests", "https://www.thoughtworks.com/radar/techniques/stacked-pull-requests")

    // Classic standards
    static let conventionalCommits = TeachingSource("Conventional Commits 1.0.0", "https://www.conventionalcommits.org/en/v1.0.0/")
    static let coAuthors = TeachingSource("GitHub docs: commits with several authors", "https://docs.github.com/en/pull-requests/committing-changes-to-your-project/creating-and-editing-commits/creating-a-commit-with-multiple-authors")
    static let semver = TeachingSource("Semantic Versioning 2.0.0", "https://semver.org/")
    static let keepAChangelog = TeachingSource("Keep a Changelog 1.1.0", "https://keepachangelog.com/en/1.1.0/")
    static let trunkBased = TeachingSource("Trunk-based development", "https://trunkbaseddevelopment.com/")
    static let smallCLs = TeachingSource("Google engineering practices: small CLs", "https://google.github.io/eng-practices/review/developer/small-cls.html")
    static let codeOwners = TeachingSource("GitHub docs: code owners", "https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/about-code-owners")
    static let scorecard = TeachingSource("OpenSSF Scorecard checks", "https://github.com/ossf/scorecard/blob/main/docs/checks.md")
    static let editorConfig = TeachingSource("EditorConfig", "https://editorconfig.org/")
    static let gitattributes = TeachingSource("Git docs: gitattributes", "https://git-scm.com/docs/gitattributes")
    static let reproducibleBuilds = TeachingSource("Reproducible Builds: definition", "https://reproducible-builds.org/docs/definition/")
    static let sbom = TeachingSource("CISA: SBOM minimum elements (2025 draft)", "https://www.cisa.gov/resources-tools/resources/2025-minimum-elements-software-bill-materials-sbom")
    static let reuse = TeachingSource("REUSE specification 3.3", "https://reuse.software/spec-3.3/")
    static let preCommit = TeachingSource("pre-commit", "https://pre-commit.com/")
    static let ruffRules = TeachingSource("Ruff: a rule page and its reasoning", "https://docs.astral.sh/ruff/rules/mutable-argument-default/")
    static let twelveFactor = TeachingSource("The Twelve-Factor App", "https://12factor.net/")
    static let pushProtection = TeachingSource("GitHub docs: push protection", "https://docs.github.com/en/code-security/secret-scanning/introduction/about-push-protection")
    static let adr = TeachingSource("Architecture decision records", "https://adr.github.io/")

    /// Every page above; the tests check that the glossary and the health checks cite nothing else.
    static let all: Set<TeachingSource> = [
        claudeMemory, claudeBestPractices, claudeSettings, agentsMD, agentSkills, mcp, contextEngineering, evals, agentsStudy,
        lethalTrifecta, instructionBloat, agentSandboxing, riskTiered, stackedPRs, conventionalCommits, coAuthors, semver,
        keepAChangelog, trunkBased, smallCLs, codeOwners, scorecard, editorConfig, gitattributes, reproducibleBuilds, sbom, reuse,
        preCommit, ruffRules, twelveFactor, pushProtection, adr,
    ]
}
