import Foundation

/// How carefully a pull request deserves to be read, decided from its files and size alone, with every reason
/// shown. Deliberately conservative: anything that can break much or is hard to undo asks for a careful read, and
/// a quick look needs positive evidence (only documentation, or a small change whose tests changed and passed).
/// A tier that is wrong teaches the wrong habit, so each rule is one plain, checkable statement.
struct ReviewDepth: Equatable {
    enum Tier: String, CaseIterable {
        case careful = "Careful read"
        case normal = "Normal review"
        case quick = "Quick look"
    }

    let tier: Tier
    /// Each reason starts in lower case so it can follow "Careful read:" in a sentence.
    let reasons: [String]

    // The limits. Google's small-change guidance: about 100 lines can be reviewed in one sitting, 1,000 rarely can.
    static let carefulLines = 400
    static let carefulFiles = 20
    static let docsLines = 200
    static let smallLines = 30

    static let lead = "Review depth should match what a change could break."
    static let guidance = "Around 100 changed lines can be reviewed properly in one sitting; over 1,000 rarely can. "
        + "Spend your attention on what's risky and hard to undo, and let checks carry the rest."
    static let sources = "From Google's guide to small changes and Thoughtworks on risk-tiered review."

    /// The whole explanation as one paragraph: what "Why?" says.
    var explanation: String {
        "\(Self.lead) \(tier.rawValue): \(reasons.joined(separator: "; ")). \(Self.guidance)"
    }

    init(tier: Tier, reasons: [String]) {
        self.tier = tier
        self.reasons = reasons
    }

    init(_ request: PullRequest) {
        let files = request.files
        var careful: [String] = []
        func flag(_ matching: (String) -> Bool, _ reason: String) {
            let paths = files.map(\.path).filter(matching)
            if !paths.isEmpty { careful.append("\(reason): \(PRPaths.list(paths))") }
        }
        flag(PRPaths.isWorkflow, "changes CI workflows, which run with the repo's secrets")
        flag(PRPaths.isSafety, "touches safety code")
        flag(PRPaths.isSchema, "changes database migrations or SQL")
        flag(PRPaths.isSecurity, "touches authentication or security code")
        flag(PRPaths.isDependency, "changes a dependency manifest or lockfile")
        let deletedTests = files.filter { $0.change == .deleted && PRPaths.isTest($0.path) }.map(\.path)
        if !deletedTests.isEmpty { careful.append("deletes tests: \(PRPaths.list(deletedTests))") }
        if request.lines > Self.carefulLines { careful.append("changes \(PRPaths.count(request.lines)) lines") }
        if request.changedFiles > Self.carefulFiles { careful.append("changes \(PRPaths.count(request.changedFiles)) files") }
        if !careful.isEmpty {
            self.init(tier: .careful, reasons: careful)
            return
        }

        let size = "changes \(PRPaths.count(request.lines)) \(request.lines == 1 ? "line" : "lines")"
        let changedTests = files.filter { $0.change != .deleted && PRPaths.isTest($0.path) }.map(\.path)
        // A quick look needs the whole file list: an unseen file could be anything.
        if request.filesComplete, !files.isEmpty {
            if files.allSatisfy({ PRPaths.isDocumentation($0.path) }), request.lines <= Self.docsLines {
                self.init(tier: .quick, reasons: ["only documentation: \(PRPaths.list(files.map(\.path)))", size])
                return
            }
            if request.lines <= Self.smallLines, !changedTests.isEmpty, request.checks == .passed {
                self.init(tier: .quick, reasons: [size, "tests changed: \(PRPaths.list(changedTests))", "checks passed"])
                return
            }
        }

        var normal = ["\(size) in \(PRPaths.count(request.changedFiles)) \(request.changedFiles == 1 ? "file" : "files")"]
        normal.append(request.filesComplete
            ? "no CI, safety, schema, security or dependency files"
            : "only \(request.files.count) of the files could be listed")
        normal.append(changedTests.isEmpty ? "no test files changed" : "tests changed: \(PRPaths.list(changedTests))")
        let instructions = files.map(\.path).filter(PRPaths.isAgentInstructions)
        if !instructions.isEmpty { normal.append("changes instructions that coding agents follow: \(PRPaths.list(instructions))") }
        self.init(tier: .normal, reasons: normal)
    }
}

/// What a changed path is, by name only. Case-insensitive except where a convention depends on case.
enum PRPaths {
    static func isWorkflow(_ path: String) -> Bool {
        path.hasPrefix(".github/workflows/") || path.hasPrefix(".github/actions/")
    }

    /// The same folder names the repo-health safety check uses (TwinCAT safety projects among them).
    static func isSafety(_ path: String) -> Bool {
        folders(path).contains { $0.contains("safety") || $0.contains("twinsafe") }
    }

    static func isSchema(_ path: String) -> Bool {
        folders(path).contains { ["migrations", "migration", "migrate"].contains($0) } || fileExtension(path) == "sql"
    }

    static let securityNames: Set<String> = ["auth", "authn", "authz", "authentication", "authorization", "security", "crypto", "permission", "permissions"]

    /// A folder, or a file's name without its extension, called auth, security, crypto or permissions.
    static func isSecurity(_ path: String) -> Bool {
        (folders(path) + [stem(path)]).contains { securityNames.contains($0) }
    }

    static let manifests: Set<String> = [
        "package.json", "package-lock.json", "npm-shrinkwrap.json", "yarn.lock", "pnpm-lock.yaml", "bun.lockb", "bun.lock",
        "cargo.toml", "cargo.lock", "go.mod", "go.sum", "pipfile", "pipfile.lock", "poetry.lock", "pyproject.toml", "uv.lock",
        "setup.py", "setup.cfg", "gemfile", "gemfile.lock", "package.swift", "package.resolved", "podfile", "podfile.lock",
        "cartfile", "cartfile.resolved", "composer.json", "composer.lock", "pom.xml", "build.gradle", "build.gradle.kts",
        "gradle.lockfile", "packages.lock.json", "directory.packages.props", "mix.exs", "mix.lock", "pubspec.yaml", "pubspec.lock",
    ]

    static func isDependency(_ path: String) -> Bool {
        let name = fileName(path).lowercased()
        if manifests.contains(name) { return true }
        if name.hasSuffix(".csproj") || name.hasSuffix(".fsproj") { return true }
        // requirements.txt, requirements-dev.txt, requirements/base.txt
        return fileExtension(path) == "txt" && (name.hasPrefix("requirements") || name.hasPrefix("constraints") || folders(path).contains("requirements"))
    }

    private static let testFolders: Set<String> = ["test", "tests", "__tests__", "spec", "specs", "testing"]
    private static let testName = try! NSRegularExpression(
        pattern: #"^(test_.+\.py|.+_test\.(py|go|rb|exs|dart)|.+[._](test|spec)\.(js|jsx|ts|tsx|mjs|cjs)|.+_spec\.rb)$"#, options: [.caseInsensitive])
    /// Java, Kotlin, C# and Swift name test classes in CamelCase, so `Latest.swift` must not count.
    private static let testClass = try! NSRegularExpression(pattern: #"^.+Tests?\.(swift|java|kt|cs)$"#)

    static func isTest(_ path: String) -> Bool {
        if folders(path).contains(where: { testFolders.contains($0) || $0.hasSuffix("tests") }) { return true }
        let name = fileName(path)
        let range = NSRange(name.startIndex..., in: name)
        return testName.firstMatch(in: name, range: range) != nil || testClass.firstMatch(in: name, range: range) != nil
    }

    private static let agentFiles: Set<String> = ["claude.md", "agents.md", "gemini.md", ".cursorrules", "copilot-instructions.md"]

    /// Files that coding agents read as instructions: prose, but they change what every session does.
    static func isAgentInstructions(_ path: String) -> Bool {
        agentFiles.contains(fileName(path).lowercased()) || folders(path).contains { [".claude", ".cursor"].contains($0) }
    }

    private static let proseExtensions: Set<String> = ["md", "markdown", "mdx", "rst", "adoc", "txt"]

    /// Prose for people: Markdown and text files, or anything under docs/. Build files that happen to end in .txt
    /// and agent instruction files do not count.
    static func isDocumentation(_ path: String) -> Bool {
        guard !isAgentInstructions(path), !isDependency(path), fileName(path).lowercased() != "cmakelists.txt" else { return false }
        if let top = folders(path).first, top == "docs" || top == "doc" { return true }
        return proseExtensions.contains(fileExtension(path))
    }

    // MARK: Text

    /// "a, b and 3 more"
    static func list(_ paths: [String], showing: Int = 2) -> String {
        let shown = paths.prefix(showing).joined(separator: ", ")
        return paths.count > showing ? "\(shown) and \(paths.count - showing) more" : shown
    }

    /// 1,240: grouped the British way, whatever the Mac's own region.
    static func count(_ value: Int) -> String {
        let formatter = NumberFormatter()
        formatter.locale = Locale(identifier: "en_GB")
        formatter.numberStyle = .decimal
        return formatter.string(from: NSNumber(value: value)) ?? String(value)
    }

    // MARK: Parts of a path

    /// The folders of a path, lower-cased, without the file name.
    static func folders(_ path: String) -> [String] {
        path.split(separator: "/").dropLast().map { $0.lowercased() }
    }

    static func fileName(_ path: String) -> String {
        path.split(separator: "/").last.map(String.init) ?? path
    }

    static func fileExtension(_ path: String) -> String {
        let name = fileName(path)
        guard let dot = name.lastIndex(of: "."), dot != name.startIndex else { return "" }
        return name[name.index(after: dot)...].lowercased()
    }

    /// The file name without its extension, lower-cased.
    static func stem(_ path: String) -> String {
        let name = fileName(path)
        guard let dot = name.lastIndex(of: "."), dot != name.startIndex else { return name.lowercased() }
        return name[..<dot].lowercased()
    }
}
