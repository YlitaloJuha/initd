import Foundation

/// What one check found in one repo.
struct HealthResult: Equatable, Identifiable {
    /// The check's id in `HealthCatalog`.
    let id: String
    var state: HealthState
    /// One plain line saying what is true now. Commands and paths are in `backticks`.
    var line: String
    /// What the line is based on: paths, `path:line` locations, commands. Never a secret's value.
    var evidence: [String] = []
    /// What to ask Claude, when the check fails and a fix exists.
    var fix: String?
    /// Usually the catalogue's; some findings are more serious (an unignored .env, a tracked settings.local.json).
    var priority: HealthPriority

    init(_ id: String, _ state: HealthState, _ line: String, evidence: [String] = [], fix: String? = nil, priority: HealthPriority? = nil) {
        self.id = id
        self.state = state
        self.line = line
        self.evidence = evidence
        self.fix = state == .fails ? fix : nil
        self.priority = priority ?? HealthCatalog.check(id).priority
    }

    var check: HealthCheck { HealthCatalog.check(id) }
    /// A failing secrets check: the only finding allowed to show outside the health view.
    var isAlarm: Bool { state == .fails && check.alarm }
}

/// Everything the checks found in one repo.
struct HealthReport: Equatable {
    var results: [HealthResult]
    /// Languages and project kinds found at the root, for the footer.
    var languages: [String]
    /// Folders that hold projects of their own, which v1 does not check.
    var otherProjects: [String]

    func result(_ id: String) -> HealthResult? { results.first { $0.id == id } }
    var alarm: HealthResult? { results.first { $0.isAlarm } }
}

/// What the user decides for the checks: today, which folders Claude must not edit.
struct HealthOptions: Equatable {
    /// Folder names (any depth, any case), such as the ones holding TwinSAFE code. Empty: not configured.
    var safetyFolders: [String] = []

    /// "Safety, TwinSAFE" -> ["Safety", "TwinSAFE"].
    static func folders(from text: String) -> [String] {
        text.split(whereSeparator: { $0 == "," || $0 == "\n" }).map { $0.trimmingCharacters(in: .whitespaces) }
            .map { $0.trimmingCharacters(in: CharacterSet(charactersIn: "/")) }.filter { !$0.isEmpty }
    }
}

/// The repo health checks: deterministic, fast, local, and read-only. Each is a function of what `RepoFiles` shows,
/// so the same input always gives the same answer, and tests can run them on temporary repos.
/// A check that does not apply says so (`notApplicable`) and is hidden; one that cannot decide says `couldNotTell`.
enum HealthChecks {
    /// Runs every check, in the catalogue's order.
    static func run(_ files: RepoFiles, options: HealthOptions = HealthOptions()) -> HealthReport {
        let facts = RepoFacts(files)
        let results = [
            secretFiles(facts), keyStrings(facts), testCommand(facts), instructionFile(facts), testCommandDocumented(facts),
            deadReferences(facts), agentsDrift(facts), plcSafety(facts, options), linter(facts), strictTypes(facts), ci(facts),
            gitignore(facts), lineEndings(facts), instructionLength(facts), personalFiles(facts),
        ]
        return HealthReport(results: results, languages: facts.languageNames, otherProjects: facts.otherProjects)
    }

    /// Only the two secrets checks, for the quiet scan of every repo that feeds the sidebar mark.
    static func secrets(_ files: RepoFiles) -> [HealthResult] {
        let facts = RepoFacts(files, light: true)
        return [secretFiles(facts), keyStrings(facts)]
    }

    /// What "Ask Claude to fix" sends. It always ends by asking for a proposal first.
    static func prompt(for result: HealthResult) -> String? {
        guard result.state == .fails, let fix = result.fix else { return nil }
        return "Health check (\(result.check.title)): \(result.line) \(fix) Propose the change first and wait for my go-ahead."
    }

    // MARK: - Safety

    /// S1: files whose names and contents say they hold secrets, tracked in git.
    static func secretFiles(_ facts: RepoFacts) -> HealthResult {
        let found = facts.tracked.filter { isSecretsFile($0, facts.files) }
        guard !found.isEmpty else { return HealthResult("S1", .passes, "No secrets files are tracked.") }
        let list = found.prefix(3).map { "`\($0)`" }.joined(separator: ", ")
        return HealthResult(
            "S1", .fails, "A secrets file is tracked in git: \(code(found[0]))\(more(found.count - 1)).",
            evidence: found,
            fix: "These secrets files are tracked: \(list)\(more(found.count - 3)). Untrack them, add them to .gitignore, add a template with placeholder values where the code needs one, and list which credentials I should rotate. Don't rewrite history."
        )
    }

    /// Placeholder suffixes that mark a template rather than real settings.
    private static let templateSuffixes = ["example", "sample", "template", "dist", "defaults", "default", "tmpl", "tpl"]

    static func isSecretsFile(_ path: String, _ files: RepoFiles) -> Bool {
        let name = (path as NSString).lastPathComponent
        let lower = name.lowercased()
        let ext = (lower as NSString).pathExtension
        if lower == ".env" || lower.hasPrefix(".env.") {
            if templateSuffixes.contains(where: { lower.hasSuffix("." + $0) }) { return false }
            // Some toolchains commit .env files of non-secret defaults on purpose; only real-looking secrets count.
            return files.read(path).map(envHasSecret) ?? false
        }
        if ext == "pem" || ext == "key" {
            guard let text = files.read(path) else { return false } // binary: a Keynote file, a DER certificate
            if text.contains("PRIVATE KEY") { return true }
            if text.contains("BEGIN CERTIFICATE") || text.contains("BEGIN PUBLIC KEY") || text.contains("BEGIN X509 CRL") { return false }
            return true
        }
        if ext == "p12" || ext == "pfx" { return true }
        if ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].contains(where: { lower.hasPrefix($0) }), !lower.hasSuffix(".pub") { return true }
        if lower == "credentials.json" {
            let text = files.read(path)?.lowercased() ?? ""
            return ["private_key", "client_secret", "secret", "password", "token"].contains { text.contains($0) }
        }
        if lower == ".npmrc" {
            return files.read(path)?.components(separatedBy: .newlines).contains { line in
                guard let range = line.range(of: "_authToken") else { return false }
                let value = line[range.upperBound...].drop { $0 == "=" || $0 == " " }
                return !value.isEmpty && !value.hasPrefix("${")
            } ?? false
        }
        if lower == ".pypirc" {
            return files.read(path)?.components(separatedBy: .newlines).contains { line in
                let parts = line.split(separator: "=", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
                return parts.count == 2 && parts[0].lowercased() == "password" && !parts[1].isEmpty
            } ?? false
        }
        return false
    }

    /// True when a .env-style file assigns a real-looking value to a secret-sounding name, or holds a URL with a password.
    static func envHasSecret(_ text: String) -> Bool {
        let secretWords: Set<String> = ["SECRET", "TOKEN", "PASSWORD", "PASSWD", "PASS", "APIKEY", "AUTH", "CREDENTIAL", "CREDENTIALS"]
        for raw in text.components(separatedBy: .newlines) {
            var line = raw.trimmingCharacters(in: .whitespaces)
            if line.hasPrefix("#") || line.isEmpty { continue }
            if line.hasPrefix("export ") { line = String(line.dropFirst(7)) }
            guard let equals = line.firstIndex(of: "=") else { continue }
            let name = line[..<equals].trimmingCharacters(in: .whitespaces).uppercased()
            let value = line[line.index(after: equals)...].trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
            guard !value.isEmpty, !isPlaceholder(value) else { continue }
            let words = Set(name.split(separator: "_").map(String.init))
            if !words.isDisjoint(with: secretWords) || ["API_KEY", "PRIVATE_KEY", "ACCESS_KEY", "SECRET"].contains(where: name.contains) { return true }
            if value.range(of: #"://[^/\s:@]+:[^/\s@]+@"#, options: .regularExpression) != nil { return true }
        }
        return false
    }

    private static func isPlaceholder(_ value: String) -> Bool {
        let lower = value.lowercased()
        if lower.hasPrefix("<") || lower.hasPrefix("${") || lower.hasPrefix("$") { return true }
        if ["your", "changeme", "change-me", "change_me", "xxx", "example", "dummy", "fake", "placeholder", "todo", "replace", "none", "null", "false", "true"]
            .contains(where: { lower.hasPrefix($0) }) { return true }
        return Set(lower).count <= 1
    }

    /// The key formats S2 looks for, as extended regular expressions for `git grep`.
    static let keyPatterns = [
        "-----BEGIN ([A-Z]+ )*PRIVATE KEY-----",
        "AKIA[0-9A-Z]{16}",
        "gh[pousr]_[A-Za-z0-9]{36}",
        "github_pat_[A-Za-z0-9_]{60,}",
        "xox[abprs]-[A-Za-z0-9-]{10,}",
        "sk-ant-[A-Za-z0-9_-]{20,}",
    ]
    private static let keyExpressions = keyPatterns.compactMap { try? NSRegularExpression(pattern: $0) }

    /// S2: key-shaped strings in tracked files. The evidence is `path:line` only, never the text.
    static func keyStrings(_ facts: RepoFacts) -> HealthResult {
        guard let hits = facts.files.search(keyPatterns) else {
            return HealthResult("S2", .couldNotTell, "Not checked: the search for keys took too long.")
        }
        let secretFiles = Set(facts.tracked.filter { isSecretsFile($0, facts.files) })
        let real = hits.filter { hit in
            guard !secretFiles.contains(hit.path) else { return false } // S1 already names the whole file
            let lower = hit.text.lowercased()
            if ["example", "dummy", "fake", "placeholder"].contains(where: lower.contains) { return false }
            let range = NSRange(hit.text.startIndex..., in: hit.text)
            return keyExpressions.contains { expression in
                expression.matches(in: hit.text, range: range).contains { match in
                    guard let found = Range(match.range, in: hit.text) else { return false }
                    return !isRepeatedFiller(String(hit.text[found]))
                }
            }
        }
        guard let first = real.first else { return HealthResult("S2", .passes, "No key-shaped strings were found.") }
        let places = real.map { "\($0.path):\($0.line)" }
        let list = places.prefix(3).map { "`\($0)`" }.joined(separator: ", ")
        return HealthResult(
            "S2", .fails, "Something that looks like a live key is in \(code("\(first.path):\(first.line)"))\(more(real.count - 1)).",
            evidence: places,
            fix: "\(list)\(more(real.count - 3)) \(real.count == 1 ? "contains" : "contain") what looks like a live key. Move each to environment configuration, add a placeholder to .env.example, and tell me where to revoke it. Never print the key."
        )
    }

    /// `AKIAXXXXXXXXXXXXXXXX`: a placeholder made of one repeated character after the prefix.
    private static func isRepeatedFiller(_ match: String) -> Bool {
        guard !match.hasPrefix("-----") else { return false }
        let body = match.replacingOccurrences(of: #"^(AKIA|gh[pousr]_|github_pat_|xox[abprs]-|sk-ant-)"#, with: "", options: .regularExpression)
        return Set(body.filter { $0.isLetter || $0.isNumber }).count <= 1
    }

    /// S3: build output, caches and a local .env are ignored.
    static func gitignore(_ facts: RepoFacts) -> HealthResult {
        let files = facts.files
        let envs = [".env", ".env.local"].filter { files.exists($0) && !facts.trackedSet.contains($0) && !files.isIgnored($0) }
        guard facts.isCode || !envs.isEmpty else { return HealthResult("S3", .notApplicable, "") }
        var probes: [(shown: String, path: String)] = []
        if facts.languages.contains(.python) {
            probes.append(("__pycache__/", "__pycache__/x.pyc"))
            if files.exists(".venv") { probes.append((".venv/", ".venv/x")) }
        }
        if facts.languages.contains(.typescript) || facts.languages.contains(.javascript) { probes.append(("node_modules/", "node_modules/x")) }
        if facts.has("Package.swift") { probes.append((".build/", ".build/x")) }
        for project in facts.xcodeProjects { probes.append(("xcuserdata/", project + "/xcuserdata/x")) }
        if files.exists("DerivedData") { probes.append(("DerivedData/", "DerivedData/x")) }
        if facts.isCode { probes.append((".DS_Store", ".DS_Store")) }
        let missing = Array(Set(probes.filter { !files.isIgnored($0.path) }.map(\.shown))).sorted()
        if !envs.isEmpty {
            return HealthResult(
                "S3", .fails, "\(code(envs[0])) isn't ignored, so the next `git add -A` commits it."
                    + (missing.isEmpty ? "" : " Also not covered: \(missing.map(code).joined(separator: ", "))."),
                evidence: envs + missing,
                fix: "Add these to .gitignore: \((envs + missing).joined(separator: ", ")). If any are already tracked, untrack them and tell me what you removed.",
                priority: .must
            )
        }
        guard !missing.isEmpty else { return HealthResult("S3", .passes, "`.gitignore` covers build output and caches.") }
        return HealthResult(
            "S3", .fails, "`.gitignore` doesn't cover \(missing.map(code).joined(separator: ", ")).",
            evidence: missing,
            fix: "Add these to .gitignore: \(missing.joined(separator: ", ")). If any are already tracked, untrack them and tell me what you removed."
        )
    }

    /// P1: the folders the user named as off limits to Claude (safety code, vendored code, migrations) are protected by
    /// deny rules, in any repo that has them. Unnamed, only a TwinCAT project is nudged, since PLC safety code is
    /// what most needs it; elsewhere the check stays quiet.
    static func plcSafety(_ facts: RepoFacts, _ options: HealthOptions) -> HealthResult {
        guard !options.safetyFolders.isEmpty else {
            guard facts.languages.contains(.twincat) else { return HealthResult("P1", .notApplicable, "") }
            return HealthResult("P1", .couldNotTell, "No protected folders are set yet, so this PLC project's safety code isn't checked.")
        }
        let wanted = Set(options.safetyFolders.map { $0.lowercased() })
        var folders: [String] = []
        for path in facts.tracked {
            let parts = path.split(separator: "/").dropLast()
            if let index = parts.firstIndex(where: { wanted.contains($0.lowercased()) }) {
                let folder = parts[...index].joined(separator: "/")
                if !folders.contains(folder) { folders.append(folder) }
            }
        }
        guard !folders.isEmpty else { return HealthResult("P1", .notApplicable, "") }
        let settings = facts.files.read(".claude/settings.json").flatMap { JSONish.object($0) } ?? [:]
        let deny = ((settings["permissions"] as? [String: Any])?["deny"] as? [String]) ?? []
        let hooks = hookCommands(settings)
        let open = folders.filter { folder in
            !deny.contains { denies($0, folder) } && !hooks.contains { $0.contains(folder) || $0.contains((folder as NSString).lastPathComponent) }
        }
        let shown = folders.map { code($0 + "/") }.joined(separator: ", ")
        guard !open.isEmpty else { return HealthResult("P1", .passes, "Claude can't edit \(shown).", evidence: folders) }
        return HealthResult(
            "P1", .fails, "\(code(open[0] + "/"))\(more(open.count - 1)) isn't protected from Claude's edits.",
            evidence: open.map { $0 + "/" },
            fix: "Add deny rules to .claude/settings.json so Claude can't edit anything under \(open.map { $0 + "/" }.joined(separator: ", ")). Change nothing inside those folders."
        )
    }

    /// True when a permission rule such as `Edit(Safety/**)` covers everything in the folder.
    static func denies(_ rule: String, _ folder: String) -> Bool {
        let trimmed = rule.trimmingCharacters(in: .whitespaces)
        if trimmed == "Edit" || trimmed == "Edit(*)" || trimmed == "Edit(**)" { return true }
        guard trimmed.hasPrefix("Edit("), trimmed.hasSuffix(")") else { return false }
        var pattern = String(trimmed.dropFirst(5).dropLast())
        while pattern.hasPrefix("./") { pattern.removeFirst(2) }
        let target = folder.lowercased()
        let lower = pattern.lowercased()
        if lower.hasPrefix("//") || lower.hasPrefix("~/") { return lower.contains("/" + target + "/") && lower.hasSuffix("**") }
        let bare = lower.hasPrefix("/") ? String(lower.dropFirst()) : lower
        if bare == target || bare == target + "/" || bare == target + "/**" || bare == target + "/**/*" { return true }
        let name = (target as NSString).lastPathComponent
        return bare == "**/" + name + "/**"
    }

    private static func hookCommands(_ settings: [String: Any]) -> [String] {
        guard let groups = (settings["hooks"] as? [String: Any])?["PreToolUse"] as? [[String: Any]] else { return [] }
        return groups.flatMap { ($0["hooks"] as? [[String: Any]]) ?? [] }.compactMap { $0["command"] as? String }
    }

    // MARK: - Feedback loop

    /// F1: one command runs the tests.
    static func testCommand(_ facts: RepoFacts) -> HealthResult {
        guard !facts.languages.isEmpty else { return HealthResult("F1", .notApplicable, "") }
        guard let first = facts.testEntries.first else {
            if facts.languages == [.twincat] {
                return HealthResult("F1", .couldNotTell, "Can't tell how this TwinCAT project's unit tests run.")
            }
            let target = facts.primaryInstructionFile ?? "AGENTS.md"
            return HealthResult(
                "F1", .fails, "Claude can't find one command that runs the tests.",
                fix: "Find or add one command that runs this repo's tests, make sure it exits non-zero on failure, and add it to \(target)."
            )
        }
        return HealthResult("F1", .passes, "Tests run with \(code(first.command)).", evidence: facts.testEntries.map { "\($0.command)  (\($0.source))" })
    }

    /// F2: the instruction file says how to run the tests.
    static func testCommandDocumented(_ facts: RepoFacts) -> HealthResult {
        guard let first = facts.testEntries.first, let file = facts.primaryInstructionFile else { return HealthResult("F2", .notApplicable, "") }
        let text = facts.instructionText
        let documented = facts.testEntries.contains { mentions(text, $0.command) } || facts.instructionCommands.contains(where: looksLikeTestCommand)
        guard !documented else { return HealthResult("F2", .passes, "\(code(file)) says how to run the tests.") }
        return HealthResult(
            "F2", .fails, "The test command isn't in \(code(file)), so every session has to find it again.",
            evidence: [first.command],
            fix: "Add the exact test, lint and type-check commands to \(file), including how to run a single test file, one line each. The tests run with \(first.command)."
        )
    }

    /// True when `text` names `command`, counting the usual spellings of the same thing.
    static func mentions(_ text: String, _ command: String) -> Bool {
        let lower = text.lowercased()
        let wanted = command.lowercased()
        if lower.contains(wanted) { return true }
        switch wanted {
        case "npm test": return ["npm run test", "pnpm test", "pnpm run test", "yarn test", "yarn run test"].contains(where: lower.contains)
        case "pytest": return lower.contains("pytest")
        default:
            if wanted.hasPrefix("xcodebuild") { return lower.contains("xcodebuild") && lower.contains("test") }
            return false
        }
    }

    private static let runners: Set<String> = ["make", "just", "npm", "pnpm", "yarn", "bun", "npx", "pytest", "python", "python3", "uv", "poetry",
                                               "swift", "xcodebuild", "go", "cargo", "tox", "nox", "hatch", "pdm", "task"]

    /// A command line from an instruction file that runs tests: a known runner or a script, and the word test.
    private static func looksLikeTestCommand(_ line: String) -> Bool {
        guard let first = line.split(separator: " ").first else { return false }
        let word = String(first)
        let isRunner = runners.contains(word) || word.contains("/") || word.hasSuffix(".sh")
        return isRunner && line.range(of: #"(?i)(test|pytest|vitest|jest)"#, options: .regularExpression) != nil
    }

    /// F5: a linter for each detected language that has a usual one.
    static func linter(_ facts: RepoFacts) -> HealthResult {
        let kinds: [(HealthLanguage, String, [String], [String], String)] = [
            (.python, "Python", ["ruff.toml", ".ruff.toml", ".flake8", ".pylintrc", "pylintrc"], ["ruff", "flake8", "pylint"], "Ruff"),
            (.typescript, "TypeScript", [".eslintrc", ".eslintrc.js", ".eslintrc.cjs", ".eslintrc.json", ".eslintrc.yml", ".eslintrc.yaml", "eslint.config.js", "eslint.config.mjs", "eslint.config.cjs", "eslint.config.ts", "biome.json", "biome.jsonc"], ["eslint", "biome", "oxlint"], "Biome or ESLint"),
            (.javascript, "JavaScript", [".eslintrc", ".eslintrc.js", ".eslintrc.cjs", ".eslintrc.json", ".eslintrc.yml", ".eslintrc.yaml", "eslint.config.js", "eslint.config.mjs", "eslint.config.cjs", "biome.json", "biome.jsonc"], ["eslint", "biome", "oxlint"], "Biome or ESLint"),
            (.swift, "Swift", [".swiftlint.yml", ".swiftlint.yaml", ".swift-format"], ["swiftlint", "swift-format", "swift format"], "SwiftLint or swift-format"),
        ]
        let applicable = kinds.filter { facts.languages.contains($0.0) }
        guard !applicable.isEmpty else { return HealthResult("F5", .notApplicable, "") }
        let mentions = facts.toolingText
        var found: [String] = []
        var missing: [(name: String, suggestion: String)] = []
        for (_, name, configs, words, suggestion) in applicable {
            if let config = configs.first(where: facts.has) {
                found.append("\(code(config)) checks \(name)")
            } else if name == "Python", let config = ["pyproject.toml", "setup.cfg", "tox.ini"].first(where: { file in
                (facts.files.read(file) ?? "").contains("[tool.ruff") || (facts.files.read(file) ?? "").contains("[flake8]") || (facts.files.read(file) ?? "").contains("[tool.pylint")
            }) {
                found.append("\(code(config)) configures a linter for Python")
            } else if let word = words.first(where: { mentions.contains($0) }) {
                found.append("\(word) checks \(name)")
            } else {
                missing.append((name, suggestion))
            }
        }
        guard !missing.isEmpty else { return HealthResult("F5", .passes, sentence(found.joined(separator: "; ")) + ".", evidence: found) }
        let names = missing.map(\.name).joined(separator: " and ")
        let tools = missing.map { "\($0.suggestion) for \($0.name)" }.joined(separator: ", ")
        let target = facts.primaryInstructionFile ?? "AGENTS.md"
        return HealthResult(
            "F5", .fails, "No linter for \(names), so Claude gets no quick signal on likely mistakes.",
            evidence: missing.map(\.name),
            fix: "Add \(tools) with default rules and a lint command, and put the command in \(target). List the existing findings instead of fixing them all at once."
        )
    }

    /// F7: TypeScript runs in strict mode.
    static func strictTypes(_ facts: RepoFacts) -> HealthResult {
        guard let text = facts.files.read("tsconfig.json") else { return HealthResult("F7", .notApplicable, "") }
        guard let config = JSONish.object(text) else { return HealthResult("F7", .couldNotTell, "Can't tell: `tsconfig.json` couldn't be read.") }
        func strict(_ object: [String: Any]) -> Bool? { (object["compilerOptions"] as? [String: Any])?["strict"] as? Bool }
        var value = strict(config)
        if value == nil, let parent = config["extends"] as? String {
            // A relative parent can be read; a package (`@tsconfig/…`) can't be resolved without installing it.
            guard parent.hasPrefix("."), let parentText = facts.files.read(normalise(parent.hasSuffix(".json") ? parent : parent + ".json")),
                  let parentConfig = JSONish.object(parentText)
            else { return HealthResult("F7", .couldNotTell, "Can't tell: `tsconfig.json` extends \(code(parent)), which isn't in the repo.") }
            value = strict(parentConfig)
        }
        if value == true { return HealthResult("F7", .passes, "TypeScript runs in strict mode.") }
        return HealthResult(
            "F7", .fails, "TypeScript isn't in strict mode, so many type errors pass silently.",
            evidence: ["tsconfig.json"],
            fix: "Turn on strict in tsconfig.json. First list how many errors that causes per folder, then fix them folder by folder in separate commits."
        )
    }

    /// F9: CI runs the tests. Only for repos on GitHub or with workflows, and only once there is a test command.
    static func ci(_ facts: RepoFacts) -> HealthResult {
        guard let test = facts.testEntries.first else { return HealthResult("F9", .notApplicable, "") }
        if let other = [".gitlab-ci.yml", "azure-pipelines.yml", "Jenkinsfile", "bitbucket-pipelines.yml"].first(where: facts.has) {
            return HealthResult("F9", .passes, "CI file found (\(code(other))); not inspected.")
        }
        let workflows = facts.tracked.filter { $0.hasPrefix(".github/workflows/") && ($0.hasSuffix(".yml") || $0.hasSuffix(".yaml")) }
        let onGitHub = facts.files.remoteURL?.lowercased().contains("github.com") ?? false
        guard onGitHub || !workflows.isEmpty else { return HealthResult("F9", .notApplicable, "") }
        for workflow in workflows {
            let text = facts.files.read(workflow) ?? ""
            let triggered = text.contains("pull_request") || text.range(of: #"(?m)^\s*(on:\s*\[?\s*push|push:)"#, options: .regularExpression) != nil
            let runsTests = facts.testEntries.contains { mentions(text, $0.command) }
                || text.range(of: #"(?im)^\s*(-\s*)?run:.*(test|pytest)"#, options: .regularExpression) != nil
            if triggered && runsTests { return HealthResult("F9", .passes, "\(code(workflow)) runs the tests.") }
        }
        let line = workflows.isEmpty ? "Nothing runs the tests on pull requests." : "No workflow runs the tests on pull requests."
        return HealthResult(
            "F9", .fails, line,
            evidence: workflows,
            fix: "Add a GitHub Actions workflow that runs the tests (\(test.command)) on pull requests, with actions pinned to full commit SHAs and permissions: contents: read."
        )
    }

    // MARK: - Instructions

    /// I1: an instruction file exists at the root.
    static func instructionFile(_ facts: RepoFacts) -> HealthResult {
        guard facts.isCode else { return HealthResult("I1", .notApplicable, "") }
        guard !facts.instructionFiles.isEmpty else {
            return HealthResult(
                "I1", .fails, "No `AGENTS.md` or `CLAUDE.md`: every session starts without this repo's commands and conventions.",
                fix: "Draft a short AGENTS.md, under 60 lines, with only the build, test and lint commands, the gotchas, and decisions that aren't visible in the code. Don't describe the folder layout. Add a CLAUDE.md that contains just @AGENTS.md."
            )
        }
        let described = facts.instructionFiles.map { "\(code($0)), \(lineCount($0, facts)) lines" }
        return HealthResult("I1", .passes, sentence(described.joined(separator: "; ")) + ".", evidence: facts.instructionFiles)
    }

    /// I2: when AGENTS.md and a CLAUDE.md both exist, CLAUDE.md imports AGENTS.md.
    static func agentsDrift(_ facts: RepoFacts) -> HealthResult {
        let claudes = ["CLAUDE.md", ".claude/CLAUDE.md"].filter(facts.instructionFiles.contains)
        guard facts.instructionFiles.contains("AGENTS.md"), !claudes.isEmpty else { return HealthResult("I2", .notApplicable, "") }
        let joined = claudes.contains { file in
            if let link = facts.files.linkDestination(file), (link as NSString).lastPathComponent == "AGENTS.md" { return true }
            let prose = InstructionMarkdown(facts.files.read(file) ?? "").prose.joined(separator: "\n")
            let spellings = file == "CLAUDE.md" ? ["@AGENTS.md", "@./AGENTS.md"] : ["@../AGENTS.md"]
            return spellings.contains(where: prose.contains)
        }
        if joined { return HealthResult("I2", .passes, "\(code(claudes[0])) imports `AGENTS.md`.") }
        return HealthResult(
            "I2", .fails, "\(code(claudes[0])) doesn't import `AGENTS.md`, so Claude reads only \(code(claudes[0])) and the two can drift.",
            evidence: ["AGENTS.md"] + claudes,
            fix: "Make AGENTS.md the single source: move anything useful from \(claudes[0]) into it, and reduce \(claudes[0]) to @AGENTS.md plus lines only Claude needs."
        )
    }

    /// I3: every path, import and command the instruction files mention exists.
    static func deadReferences(_ facts: RepoFacts) -> HealthResult {
        guard !facts.instructionFiles.isEmpty else { return HealthResult("I3", .notApplicable, "") }
        var dead: [(file: String, reference: String)] = []
        for file in facts.instructionFiles {
            for reference in InstructionReferences.dead(in: file, facts) where !dead.contains(where: { $0.reference == reference }) {
                dead.append((file, reference))
            }
        }
        let names = facts.instructionFiles.map(code).joined(separator: " and ")
        guard !dead.isEmpty else { return HealthResult("I3", .passes, "Every path and command in \(names) exists.") }
        let files = Array(Set(dead.map(\.file))).sorted()
        let subject = files.count == 1 ? code(files[0]) : "The instruction files"
        let verb = files.count == 1 ? "points to" : "point to"
        let what = dead.count == 1 ? "something that doesn't exist" : "\(dead.count) things that don't exist"
        let shown = dead.prefix(2).map { code($0.reference) }.joined(separator: ", ")
        let list = dead.prefix(8).map { files.count == 1 ? $0.reference : "\($0.reference) (in \($0.file))" }.joined(separator: ", ")
        return HealthResult(
            "I3", .fails, "\(subject) \(verb) \(what): \(shown)\(more(dead.count - 2)).",
            evidence: dead.map { files.count == 1 ? $0.reference : "\($0.file): \($0.reference)" },
            fix: "These references in \(files.joined(separator: " and ")) no longer exist: \(list)\(more(dead.count - 8)). Fix or remove each one; check the build files for the right names."
        )
    }

    /// I4: each instruction file is under 200 lines.
    static func instructionLength(_ facts: RepoFacts) -> HealthResult {
        guard !facts.instructionFiles.isEmpty else { return HealthResult("I4", .notApplicable, "") }
        let counts = facts.instructionFiles.map { ($0, lineCount($0, facts)) }
        if let long = counts.first(where: { $0.1 > 200 }) {
            return HealthResult(
                "I4", .fails, "\(code(long.0)) is \(long.1) lines, over the 200 that Anthropic suggests.",
                evidence: counts.filter { $0.1 > 200 }.map { "\($0.0): \($0.1) lines" },
                fix: "Trim \(long.0) to under 200 lines: keep commands, gotchas and decisions; move folder-specific rules to .claude/rules/ with paths: front matter and procedures to .claude/skills/. Show me what moves where."
            )
        }
        let longest = counts.max { $0.1 < $1.1 }!
        return HealthResult("I4", .passes, "\(code(longest.0)) is \(longest.1) lines, under 200.")
    }

    /// I7: personal Claude files are ignored.
    static func personalFiles(_ facts: RepoFacts) -> HealthResult {
        let personal = ["CLAUDE.local.md", ".claude/settings.local.json"]
        let present = personal.filter { facts.trackedSet.contains($0) || facts.files.exists($0) }
        guard !present.isEmpty else { return HealthResult("I7", .notApplicable, "") }
        let fix = "Add CLAUDE.local.md and .claude/settings.local.json to .gitignore, and untrack them if they're tracked."
        if let tracked = present.first(where: facts.trackedSet.contains) {
            return HealthResult("I7", .fails, "Personal Claude files are committed: \(code(tracked)).", evidence: present.filter(facts.trackedSet.contains), fix: fix, priority: .must)
        }
        if let open = present.first(where: { !facts.files.isIgnored($0) }) {
            return HealthResult("I7", .fails, "\(code(open)) isn't ignored, so it could be committed.", evidence: present.filter { !facts.files.isIgnored($0) }, fix: fix)
        }
        return HealthResult("I7", .passes, "Personal Claude files are ignored.")
    }

    // MARK: - Collaboration

    /// C3: line endings are normalised where Windows and Mac meet.
    static func lineEndings(_ facts: RepoFacts) -> HealthResult {
        let crlf = facts.files.crlfFiles
        guard facts.languages.contains(.twincat) || !crlf.isEmpty else { return HealthResult("C3", .notApplicable, "") }
        let rules = (facts.files.read(".gitattributes") ?? "").components(separatedBy: .newlines)
            .map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.hasPrefix("#") }
        let normalised = rules.contains { $0.contains("text=auto") || $0.contains("eol=") || $0.range(of: #"^\*\s+text\b"#, options: .regularExpression) != nil }
        if normalised { return HealthResult("C3", .passes, "`.gitattributes` normalises line endings.") }
        let line = crlf.isEmpty
            ? "Line endings aren't normalised for this TwinCAT project."
            : "Line endings aren't normalised: \(crlf.count) \(crlf.count == 1 ? "file is" : "files are") stored with Windows line endings."
        var fix = "Add a .gitattributes with * text=auto and mark binary files. Tell me which files would be renormalised before doing it."
        if facts.languages.contains(.twincat) { fix += " Ask me before changing the line endings of TwinCAT project files." }
        return HealthResult(
            "C3", .fails, line,
            evidence: Array(crlf.prefix(20)),
            fix: fix
        )
    }

    // MARK: - Helpers

    static func code(_ text: String) -> String { "`\(text)`" }
    static func more(_ count: Int) -> String { count > 0 ? " and \(count) more" : "" }

    private static func sentence(_ text: String) -> String {
        guard let first = text.first, first.isLowercase else { return text }
        return first.uppercased() + text.dropFirst()
    }

    private static func lineCount(_ file: String, _ facts: RepoFacts) -> Int {
        let text = facts.files.read(file) ?? ""
        var lines = text.components(separatedBy: "\n")
        if lines.last == "" { lines.removeLast() }
        return lines.count
    }

    /// "./a/../b.json" -> "b.json", relative to the repo root.
    static func normalise(_ path: String) -> String {
        var parts: [Substring] = []
        for part in path.split(separator: "/") {
            if part == "." || part.isEmpty { continue }
            if part == ".." { if !parts.isEmpty { parts.removeLast() } else { return path } } else { parts.append(part) }
        }
        return parts.joined(separator: "/")
    }
}

// MARK: - Facts shared by the checks

/// Languages and project kinds the checks know about.
enum HealthLanguage: String, CaseIterable {
    case python = "Python", typescript = "TypeScript", javascript = "JavaScript", swift = "Swift", twincat = "TwinCAT"
}

/// What several checks need to know about a repo, worked out once.
final class RepoFacts {
    let files: RepoFiles
    let tracked: [String]
    let trackedSet: Set<String>
    private(set) var languages: Set<HealthLanguage> = []
    private(set) var isCode = false
    /// AGENTS.md, CLAUDE.md and .claude/CLAUDE.md, the ones that exist, in that order.
    private(set) var instructionFiles: [String] = []
    private(set) var testEntries: [TestEntry] = []
    private(set) var otherProjects: [String] = []
    private(set) var xcodeProjects: [String] = []

    struct TestEntry: Equatable {
        let command: String
        let source: String
    }

    /// `light` skips everything the secrets checks don't need.
    init(_ files: RepoFiles, light: Bool = false) {
        self.files = files
        tracked = files.tracked
        trackedSet = Set(tracked)
        guard !light else { return }
        detectLanguages()
        instructionFiles = ["AGENTS.md", "CLAUDE.md", ".claude/CLAUDE.md"].filter { files.exists($0) || trackedSet.contains($0) }
        testEntries = findTestEntries()
        otherProjects = findOtherProjects()
    }

    /// Tracked or present in the working tree.
    func has(_ path: String) -> Bool { trackedSet.contains(path) || files.exists(path) }

    var languageNames: [String] { HealthLanguage.allCases.filter(languages.contains).map(\.rawValue) }

    /// CLAUDE.md when there is one (it is what Claude reads), otherwise the first instruction file.
    var primaryInstructionFile: String? {
        instructionFiles.contains("CLAUDE.md") ? "CLAUDE.md" : instructionFiles.first
    }

    /// The instruction files, with what they import one level deep.
    lazy var instructionText: String = instructionFiles.map { file -> String in
        let text = files.read(file) ?? ""
        let folder = (file as NSString).deletingLastPathComponent
        let imports = InstructionMarkdown(text).imports.compactMap { path -> String? in
            guard !path.hasPrefix("~"), !path.hasPrefix("/") else { return nil }
            return files.read(HealthChecks.normalise(folder.isEmpty ? path : folder + "/" + path))
        }
        return ([text] + imports).joined(separator: "\n")
    }.joined(separator: "\n")

    /// Command lines in the instruction files: inline code and lines of code blocks, without a leading `$ `.
    lazy var instructionCommands: [String] = {
        let markdown = InstructionMarkdown(instructionText)
        return (markdown.spans + markdown.fenced).map(RepoFacts.commandLine).filter { !$0.isEmpty }
    }()

    /// A documented command as it would be typed: no `$ ` prompt, no trailing `# comment`, single spaces.
    static func commandLine(_ raw: String) -> String {
        var line = raw.trimmingCharacters(in: .whitespaces)
        if line.hasPrefix("$ ") { line.removeFirst(2) }
        if let comment = line.range(of: #"\s+#.*$"#, options: .regularExpression) { line.removeSubrange(comment) }
        return line.split(whereSeparator: \.isWhitespace).joined(separator: " ")
    }

    /// Lower-cased text of the files where tools are usually declared or run, to find a linter by name.
    lazy var toolingText: String = {
        var paths = ["pyproject.toml", "package.json", ".pre-commit-config.yaml", "Makefile", "makefile", "justfile", "Justfile",
                     "Package.swift", "project.yml", "setup.cfg", "tox.ini"]
        paths += tracked.filter { $0.hasPrefix(".github/workflows/") || ($0.hasPrefix("requirements") && $0.hasSuffix(".txt")) || $0.hasPrefix("scripts/") }
        let texts = paths.prefix(60).compactMap { files.read($0) }
        return (texts + [instructionText]).joined(separator: "\n").lowercased()
    }()

    private func detectLanguages() {
        let lower = tracked.map { $0.lowercased() }
        let python = has("pyproject.toml") || has("setup.py") || has("setup.cfg") || has("Pipfile")
            || tracked.contains { !$0.contains("/") && $0.hasPrefix("requirements") && $0.hasSuffix(".txt") }
            || lower.filter { $0.hasSuffix(".py") }.count >= 5
        if python { languages.insert(.python) }
        if has("package.json") {
            let typescript = has("tsconfig.json") || lower.contains { ($0.hasSuffix(".ts") && !$0.hasSuffix(".d.ts")) || $0.hasSuffix(".tsx") }
            languages.insert(typescript ? .typescript : .javascript)
        }
        xcodeProjects = Array(Set(tracked.compactMap { path -> String? in
            guard let range = path.range(of: ".xcodeproj/") else { return nil }
            return String(path[..<range.lowerBound]) + ".xcodeproj"
        })).sorted()
        if xcodeProjects.isEmpty, has("project.yml"), let name = files.read("project.yml")?.components(separatedBy: .newlines)
            .first(where: { $0.hasPrefix("name:") })?.dropFirst(5).trimmingCharacters(in: .whitespaces), !name.isEmpty {
            xcodeProjects = [name + ".xcodeproj"]
        }
        let swift = has("Package.swift") || (has("project.yml") && (files.read("project.yml") ?? "").contains("targets:"))
            || tracked.contains { $0.hasSuffix(".xcodeproj/project.pbxproj") && $0.split(separator: "/").count <= 4 }
        if swift { languages.insert(.swift) }
        // A TwinCAT project is recognised by its project files only: a solution (.tsproj) or a PLC project (.plcproj).
        if lower.contains(where: { $0.hasSuffix(".tsproj") || $0.hasSuffix(".plcproj") }) { languages.insert(.twincat) }
        let sourceExtensions: Set<String> = ["py", "ts", "tsx", "js", "jsx", "mjs", "swift", "go", "rs", "c", "h", "cc", "cpp", "hpp", "cs", "java",
                                             "kt", "rb", "php", "m", "mm", "scala", "tcpou", "tcgvl", "tcdut", "sh"]
        isCode = !languages.isEmpty || lower.contains { sourceExtensions.contains(($0 as NSString).pathExtension) }
    }

    private func findTestEntries() -> [TestEntry] {
        var entries: [TestEntry] = []
        func add(_ command: String, _ source: String) {
            if !entries.contains(where: { $0.command == command }) { entries.append(TestEntry(command: command, source: source)) }
        }
        if let json = files.read("package.json").flatMap(JSONish.object), let scripts = json["scripts"] as? [String: Any] {
            if let test = scripts["test"] as? String, !test.contains("no test specified") { add("npm test", "package.json") }
            for name in scripts.keys.sorted() where name.hasPrefix("test:") { add("npm run \(name)", "package.json") }
        }
        for name in ["Makefile", "makefile", "GNUmakefile"] where has(name) {
            for target in ["test", "tests"] where MakefileTargets.has(files.read(name) ?? "", target) == true { add("make \(target)", name) }
        }
        for name in ["justfile", "Justfile", ".justfile"] where has(name) {
            if JustfileRecipes.names(files.read(name) ?? "").contains("test") { add("just test", name) }
        }
        for name in ["Taskfile.yml", "Taskfile.yaml"] where has(name) {
            if (files.read(name) ?? "").range(of: #"(?m)^\s{2,4}test:\s*$"#, options: .regularExpression) != nil { add("task test", name) }
        }
        if (files.read("pyproject.toml") ?? "").contains("[tool.pytest") { add("pytest", "pyproject.toml") }
        if has("pytest.ini") { add("pytest", "pytest.ini") }
        if (files.read("setup.cfg") ?? "").contains("[tool:pytest]") { add("pytest", "setup.cfg") }
        if let tox = files.read("tox.ini") {
            if tox.contains("[pytest]") { add("pytest", "tox.ini") }
            if tox.contains("[tox]") || tox.contains("[testenv") { add("tox", "tox.ini") }
        }
        if has("noxfile.py") { add("nox", "noxfile.py") }
        if let test = tracked.first(where: { $0.range(of: #"(^|/)tests?/(.*/)?test_[^/]+\.py$|(^|/)[^/]+_test\.py$"#, options: .regularExpression) != nil }) {
            add("pytest", test)
        }
        if (files.read("Package.swift") ?? "").contains(".testTarget(") { add("swift test", "Package.swift") }
        if let yml = files.read("project.yml"), yml.contains("testTargets") || yml.contains("bundle.unit-test") { add("xcodebuild test", "project.yml") }
        for scheme in tracked where scheme.contains("xcshareddata/xcschemes/") && scheme.hasSuffix(".xcscheme") {
            if (files.read(scheme) ?? "").contains("<TestableReference") {
                add("xcodebuild test -scheme \(((scheme as NSString).lastPathComponent as NSString).deletingPathExtension)", scheme)
            }
        }
        // A documented command that runs a script of this repo and mentions tests ("scripts/build.sh test").
        for file in instructionFiles {
            let markdown = InstructionMarkdown(files.read(file) ?? "")
            for line in markdown.spans + markdown.fenced {
                let command = RepoFacts.commandLine(line)
                guard let first = command.split(separator: " ").first else { continue }
                let script = first.hasPrefix("./") ? String(first.dropFirst(2)) : String(first)
                if trackedSet.contains(script), command.lowercased().contains("test") { add(command, file) }
            }
        }
        // The instruction file's own command first: it is the one the repo's authors chose to document.
        return entries.filter { instructionFiles.contains($0.source) } + entries.filter { !instructionFiles.contains($0.source) }
    }

    private func findOtherProjects() -> [String] {
        let manifests: Set<String> = ["package.json", "pyproject.toml", "Package.swift", "Cargo.toml", "go.mod", "setup.py"]
        var folders: [String] = []
        for path in tracked where path.contains("/") && !path.contains("node_modules/") {
            let parts = path.split(separator: "/")
            guard parts.count <= 3, manifests.contains(String(parts.last!)) else { continue }
            let folder = String(parts[0])
            if !folders.contains(folder) { folders.append(folder) }
        }
        return folders.sorted()
    }
}

// MARK: - Small parsers

/// The parts of a markdown file the checks look at. Imports and links count only outside code, as Claude Code
/// reads them; commands count inside code too.
struct InstructionMarkdown {
    /// Inline code outside fenced blocks.
    var spans: [String] = []
    /// Lines inside fenced blocks.
    var fenced: [String] = []
    /// Lines outside fenced blocks, with inline code removed.
    var prose: [String] = []
    /// Targets of `[text](target)` links outside code.
    var links: [String] = []
    /// `@path` imports outside code: the token must look like a path (a `/` or a `.`), so `@someone` is not one.
    var imports: [String] = []

    init(_ text: String) {
        var fence: String?
        for line in text.components(separatedBy: "\n") {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if let open = fence {
                if trimmed.hasPrefix(open) { fence = nil } else { fenced.append(line) }
                continue
            }
            if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                fence = String(trimmed.prefix(3))
                continue
            }
            var outside = ""
            var inCode = false
            var current = ""
            for character in line {
                if character == "`" {
                    if inCode { spans.append(current) }
                    inCode.toggle()
                    current = ""
                } else if inCode {
                    current.append(character)
                } else {
                    outside.append(character)
                }
            }
            if inCode { outside += "`" + current } // an unclosed backtick is just a character
            prose.append(outside)
            let range = NSRange(outside.startIndex..., in: outside)
            for match in Self.link.matches(in: outside, range: range) {
                if let target = Range(match.range(at: 1), in: outside) { links.append(String(outside[target])) }
            }
            for match in Self.importToken.matches(in: outside, range: range) {
                guard let token = Range(match.range(at: 1), in: outside) else { continue }
                let path = String(outside[token]).trimmingCharacters(in: CharacterSet(charactersIn: ".,;:)"))
                if path.contains("/") || path.contains(".") { imports.append(path) }
            }
        }
    }

    private static let link = try! NSRegularExpression(pattern: #"\[[^\]]*\]\(([^)\s]+)\)"#)
    private static let importToken = try! NSRegularExpression(pattern: #"(?:^|\s)@([^\s`]+)"#)
}

/// Make targets, read from the rule lines of a Makefile.
enum MakefileTargets {
    /// True or false when the file decides it; nil when it includes other files or uses pattern rules, so it can't be told.
    static func has(_ text: String, _ target: String) -> Bool? {
        var unknowable = false
        for line in text.components(separatedBy: "\n") {
            if line.hasPrefix("\t") || line.hasPrefix("#") { continue }
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("include ") || trimmed.hasPrefix("-include ") { unknowable = true }
            guard let colon = trimmed.firstIndex(of: ":") else { continue }
            let after = trimmed.index(after: colon)
            if after < trimmed.endIndex, trimmed[after] == "=" { continue } // `x := y` is an assignment
            let left = trimmed[..<colon]
            if left.contains("=") || left.contains("$") { continue }
            let targets = left.split(whereSeparator: \.isWhitespace).map(String.init)
            if targets.contains(target) { return true }
            if targets.contains(where: { $0.contains("%") }) { unknowable = true }
        }
        return unknowable ? nil : false
    }
}

/// Recipe names in a justfile.
enum JustfileRecipes {
    static func names(_ text: String) -> Set<String> {
        var names = Set<String>()
        for line in text.components(separatedBy: "\n") {
            guard let first = line.first, !first.isWhitespace, first != "#" else { continue }
            guard let colon = line.firstIndex(of: ":") else { continue }
            let after = line.index(after: colon)
            if after < line.endIndex, line[after] == "=" { continue }
            var head = line[..<colon].split(separator: " ").first.map(String.init) ?? ""
            if head.hasPrefix("@") { head.removeFirst() }
            if !head.isEmpty, head.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" }) { names.insert(head) }
        }
        return names
    }
}

/// JSON with comments and trailing commas, as tsconfig.json and editor settings allow.
enum JSONish {
    static func object(_ text: String) -> [String: Any]? {
        let cleaned = stripTrailingCommas(stripComments(text))
        guard let data = cleaned.data(using: .utf8) else { return nil }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    }

    private static func stripComments(_ text: String) -> String {
        var result = ""
        var index = text.startIndex
        var inString = false
        while index < text.endIndex {
            let character = text[index]
            let next = text.index(after: index)
            if inString {
                result.append(character)
                if character == "\\", next < text.endIndex { result.append(text[next]); index = text.index(after: next); continue }
                if character == "\"" { inString = false }
                index = next
                continue
            }
            if character == "\"" { inString = true; result.append(character); index = next; continue }
            if character == "/", next < text.endIndex, text[next] == "/" {
                index = text[next...].firstIndex(of: "\n") ?? text.endIndex
                continue
            }
            if character == "/", next < text.endIndex, text[next] == "*" {
                index = text[text.index(after: next)...].range(of: "*/")?.upperBound ?? text.endIndex
                continue
            }
            result.append(character)
            index = next
        }
        return result
    }

    private static func stripTrailingCommas(_ text: String) -> String {
        text.replacingOccurrences(of: #",(\s*[}\]])"#, with: "$1", options: .regularExpression)
    }
}
