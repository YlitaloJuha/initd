import Foundation

/// What one turn of Claude did, as evidence the app computed itself: the files that changed (by Claude's edit tools
/// or by commands), the commands it ran and how they ended, commits, and flags worth a look. Deterministic and with
/// no model call: everything comes from the tool calls the CLI reported and from git snapshots taken before and
/// after the turn. Saved inside the transcript, so a restored conversation can still be reviewed.
struct TurnRecord: Codable, Equatable {
    /// The uuid of the user message that started the turn: the CLI rewinds files to the state before it.
    var id: String
    var started: Date
    var ended: Date
    var durationMs: Int?
    /// Trees of the whole working copy (tracked and untracked, ignored files left out) before and after the turn.
    /// Nil when git could not take one (not a repo, a timeout).
    var startTree: String?
    var endTree: String?
    var startHead: String?
    var endHead: String?
    /// The branch changed during the turn, so "this turn" mixes in another branch's history.
    var branchChanged = false
    var files: [TurnFile] = []
    /// Files left off the list past `TurnBuilder.fileLimit`.
    var moreFiles = 0
    var commands: [TurnCommand] = []
    /// "a1b2c3d<TAB>Message" for each commit made in the turn, newest first.
    var commits: [String] = []
    /// Tool calls refused by a rule or by the user.
    var blocked = 0
    var flags: [TurnFlag] = []
    /// Set once the turn was undone: what was restored and when.
    var undone: TurnUndoNote?

    var added: Int { files.compactMap(\.added).reduce(0, +) }
    var removed: Int { files.compactMap(\.removed).reduce(0, +) }
    /// Files changed by commands (Bash), which file checkpoints cannot restore.
    var commandFiles: [TurnFile] { files.filter { !$0.byTool } }
    var testCommands: [TurnCommand] { commands.filter(\.isTest) }

    /// True when the turn is worth a review block: it changed something, a command failed or something was blocked.
    /// Otherwise the turn stays quiet.
    var isWorthShowing: Bool {
        !files.isEmpty || !commits.isEmpty || blocked > 0 || commands.contains(where: \.failed)
    }
}

/// One file the turn changed.
struct TurnFile: Codable, Equatable {
    enum Change: String, Codable { case added, modified, deleted }

    /// Relative to the repo; absolute when the file is outside it.
    var path: String
    var change: Change = .modified
    /// Lines added and removed in the turn; nil for binaries and files git does not see (ignored, outside the repo).
    var added: Int?
    var removed: Int?
    /// Changed through Claude's edit tools (Edit, Write, MultiEdit, NotebookEdit). Otherwise a command did it.
    var byTool: Bool
    var outsideRepo = false

    /// "M", "A", "D".
    var letter: String {
        switch change {
        case .added: "A"
        case .modified: "M"
        case .deleted: "D"
        }
    }
}

/// A shell command Claude ran in the turn.
struct TurnCommand: Codable, Equatable {
    var command: String
    var failed: Bool
    var isTest: Bool
    /// The start of its output, for "show me".
    var excerpt: String?
}

/// What an undo restored, kept on the record so the transcript can say it.
struct TurnUndoNote: Codable, Equatable {
    var date: Date
    var restored: [String]
    var notRestored: [String]
}

/// Something in a turn worth a second look. Computed from the record, never by a model.
struct TurnFlag: Codable, Equatable {
    enum Kind: String, Codable {
        case testEdited, testDeleted, lockfile, dependencies, ci, secrets, largeDeletion, fileDeleted, largeDiff
        case outsideRepo, blocked, noTests, testsFailed, commandChanges, branchChanged
    }

    var kind: Kind
    /// The path or count the flag is about, if any.
    var detail: String?

    var title: String {
        switch kind {
        case .testEdited: "Test file edited"
        case .testDeleted: "Test file deleted"
        case .lockfile: "Lockfile changed"
        case .dependencies: "Dependencies changed"
        case .ci: "CI changed"
        case .secrets: "Secrets-like file changed"
        case .largeDeletion: "Large deletion"
        case .fileDeleted: "File deleted"
        case .largeDiff: "Large change"
        case .outsideRepo: "Wrote outside this repo" + (detail.map { ": \($0)" } ?? "")
        case .blocked: detail == "1" ? "1 action was blocked" : "\(detail ?? "Some") actions were blocked"
        case .noTests: "No tests ran"
        case .testsFailed: "Tests failed"
        case .commandChanges: detail == "1" ? "1 file changed by a command" : "\(detail ?? "Some") files changed by commands"
        case .branchChanged: "Branch changed during the turn"
        }
    }

    /// At most two sentences on why the flag is there.
    var why: String {
        switch kind {
        case .testEdited: "A change to a test can make it pass without fixing anything. Check the test still tests what it did."
        case .testDeleted: "A deleted test stops checking what it checked. Make sure that was meant."
        case .lockfile: "Lockfiles pin the exact versions that get installed. A change here can bring in new code nobody reviewed."
        case .dependencies: "The project now depends on something different. Check what was added or upgraded."
        case .ci: "Workflow changes alter what runs on every push, often with access to secrets."
        case .secrets: "This path usually holds keys or passwords. Check nothing secret was written or exposed."
        case .largeDeletion: "Over 200 lines were removed from one file. Make sure nothing needed went with them."
        case .fileDeleted: "A file was deleted in this turn."
        case .largeDiff: "Over 1,000 lines changed in one turn. Large changes are where mistakes hide."
        case .outsideRepo: "Claude wrote to a file outside this repo, where git cannot show or undo the change."
        case .blocked: "Some tool calls were refused by a rule or by you. Claude may have worked around them."
        case .noTests: "Code changed, but nothing in this turn ran the tests. A passing claim without a run is a report, not evidence."
        case .testsFailed: "A test command in this turn ended with a failure."
        case .commandChanges: "Commands changed these files, not Claude's edit tools, so Undo turn cannot restore them."
        case .branchChanged: "The branch was switched during the turn, so this turn's changes include another branch's history."
        }
    }
}

// MARK: - Building a record

/// Turns what the CLI reported and what git saw into a `TurnRecord`.
enum TurnBuilder {
    /// The review lists at most this many files; the rest are counted.
    static let fileLimit = 300
    static let editTools: Set<String> = ["Edit", "Write", "MultiEdit", "NotebookEdit"]

    /// The paths Claude's edit tools changed successfully, absolute, in the order first touched.
    static func editedPaths(_ calls: [ToolCall], outcomes: [String: ToolOutcome]) -> [String] {
        var seen = Set<String>(), out: [String] = []
        for call in calls where editTools.contains(call.name) {
            guard let outcome = outcomes[call.id], !outcome.isError else { continue }
            guard let path = call.input["file_path"]?.string ?? call.input["notebook_path"]?.string, !path.isEmpty else { continue }
            let normal = TurnPaths.normal(path)
            if seen.insert(normal).inserted { out.append(normal) }
        }
        return out
    }

    /// The shell commands of the turn, with how each ended. A call with no result counts as not failed.
    static func commands(_ calls: [ToolCall], outcomes: [String: ToolOutcome]) -> [TurnCommand] {
        calls.compactMap { call in
            guard call.name == "Bash", let command = call.input["command"]?.string else { return nil }
            let outcome = outcomes[call.id]
            return TurnCommand(command: command, failed: outcome?.isError ?? false, isTest: TestCommand.matches(command),
                               excerpt: outcome.map { String($0.excerpt.prefix(1200)) })
        }
    }

    /// `git diff --numstat --no-renames`: path → (added, removed); binaries have nil counts.
    static func numstat(_ text: String) -> [(path: String, added: Int?, removed: Int?)] {
        text.split(separator: "\n").compactMap { line in
            let parts = line.split(separator: "\t", maxSplits: 2, omittingEmptySubsequences: false)
            guard parts.count == 3 else { return nil }
            return (unquote(String(parts[2])), Int(parts[0]), Int(parts[1]))
        }
    }

    /// `git diff --name-status --no-renames`: path → A, M or D.
    static func nameStatus(_ text: String) -> [String: TurnFile.Change] {
        var out: [String: TurnFile.Change] = [:]
        for line in text.split(separator: "\n") {
            let parts = line.split(separator: "\t", maxSplits: 1)
            guard parts.count == 2, let letter = parts[0].first else { continue }
            out[unquote(String(parts[1]))] = letter == "A" ? .added : letter == "D" ? .deleted : .modified
        }
        return out
    }

    /// `git log --format=%h%x09%s`.
    static func commits(_ text: String) -> [String] {
        text.split(separator: "\n").map(String.init).filter { !$0.isEmpty }
    }

    private static func unquote(_ path: String) -> String {
        guard path.hasPrefix("\""), path.hasSuffix("\""), path.count >= 2 else { return path }
        return String(path.dropFirst().dropLast())
    }

    /// Everything known at the end of a turn. `root` is the repo's folder (standardised, no trailing slash).
    struct Inputs {
        var id: String
        var started: Date
        var ended: Date
        var durationMs: Int?
        var root: String
        var start: TurnSnapshot?
        var end: TurnSnapshot?
        /// Between the two snapshot trees.
        var numstat = ""
        var nameStatus = ""
        var commitLog = ""
        var calls: [ToolCall] = []
        var outcomes: [String: ToolOutcome] = [:]
        var blocked = 0
    }

    static func build(_ inputs: Inputs) -> TurnRecord {
        var record = TurnRecord(id: inputs.id, started: inputs.started, ended: inputs.ended, durationMs: inputs.durationMs)
        record.startTree = inputs.start?.tree
        record.endTree = inputs.end?.tree
        record.startHead = inputs.start?.head
        record.endHead = inputs.end?.head
        if let before = inputs.start, let after = inputs.end, before.branch != after.branch { record.branchChanged = true }
        record.commands = commands(inputs.calls, outcomes: inputs.outcomes)
        record.commits = commits(inputs.commitLog)
        record.blocked = inputs.blocked

        let root = TurnPaths.normal(inputs.root)
        let edited = editedPaths(inputs.calls, outcomes: inputs.outcomes)
        var editedInside = Set<String>()
        var outside: [String] = []
        for path in edited {
            if path.hasPrefix(root + "/") { editedInside.insert(String(path.dropFirst(root.count + 1))) } else { outside.append(path) }
        }
        let statuses = nameStatus(inputs.nameStatus)
        var files: [TurnFile] = numstat(inputs.numstat).map { entry in
            TurnFile(path: entry.path, change: statuses[entry.path] ?? .modified, added: entry.added, removed: entry.removed,
                     byTool: editedInside.contains(entry.path))
        }
        // Without snapshots the edit tools are all there is to go on. With them, an edited file missing from the diff
        // ended where it started (or is ignored), so it is left out. Anything outside the repo is always listed.
        let haveSnapshots = inputs.start?.tree != nil && inputs.end?.tree != nil
        if !haveSnapshots {
            let listed = Set(files.map(\.path))
            for relative in editedInside.sorted() where !listed.contains(relative) { files.append(TurnFile(path: relative, byTool: true)) }
        }
        for path in outside { files.append(TurnFile(path: path, byTool: true, outsideRepo: true)) }
        if files.count > fileLimit {
            record.moreFiles = files.count - fileLimit
            files = Array(files.prefix(fileLimit))
        }
        record.files = files
        record.flags = TurnFlags.compute(record)
        return record
    }
}

/// A snapshot of the working copy at one moment: HEAD, the branch, and a tree object holding every tracked and
/// untracked file (ignored files left out). Taken with a temporary index, so it touches no ref, no index and no file.
struct TurnSnapshot: Codable, Equatable {
    var head: String?
    var tree: String?
    var branch: String?
}

/// One spelling for paths the CLI reports and paths the app holds: the CLI resolves symlinks (`/private/var/…`),
/// the app may not (`/var/…`), and a path that does not exist (yet, or any more) is not resolved by the system.
enum TurnPaths {
    static func normal(_ path: String) -> String {
        let standard = ReaderPaths.normal(path)
        for prefix in ["/private/var/", "/private/tmp/", "/private/etc/"] where standard.hasPrefix(prefix) {
            return String(standard.dropFirst("/private".count))
        }
        return standard
    }
}

// MARK: - Test commands

/// Recognises commands that run a test suite, by their first words.
enum TestCommand {
    private static let starts: [[String]] = [
        ["npm", "test"], ["npm", "run", "test"], ["npm", "t"], ["pnpm", "test"], ["pnpm", "run", "test"], ["yarn", "test"], ["bun", "test"],
        ["npx", "jest"], ["npx", "vitest"], ["jest"], ["vitest"], ["pytest"], ["python", "-m", "pytest"], ["python3", "-m", "pytest"],
        ["uv", "run", "pytest"], ["go", "test"], ["cargo", "test"], ["cargo", "nextest"], ["swift", "test"], ["xcodebuild", "test"],
        ["make", "test"], ["make", "check"], ["scripts/build.sh", "test"], ["./scripts/build.sh", "test"], ["mvn", "test"], ["gradle", "test"],
        ["./gradlew", "test"], ["dotnet", "test"], ["rspec"], ["bundle", "exec", "rspec"], ["mix", "test"], ["tox"], ["ctest"],
    ]

    /// True when any part of the command (split on `&&`, `||`, `;` and `|`) starts like a test run, ignoring
    /// leading `VAR=value` assignments. `npm run test:unit` counts; `npm run build` does not.
    static func matches(_ command: String) -> Bool {
        let separators = ["&&", "||", ";", "|", "\n"]
        var parts = [command]
        for separator in separators { parts = parts.flatMap { $0.components(separatedBy: separator) } }
        return parts.contains { part in
            var words = part.split(whereSeparator: { $0 == " " || $0 == "\t" }).map(String.init)
            while let first = words.first, first.contains("="), !first.hasPrefix("-") { words.removeFirst() }
            if words.first == "time" || words.first == "env" { words.removeFirst() }
            return starts.contains { start in
                guard words.count >= start.count else { return false }
                for (index, word) in start.enumerated() {
                    let actual = words[index]
                    // The last word may carry a suffix: "test:unit", "test-watch".
                    if index == start.count - 1, start.count > 1 || word.contains("test") {
                        if actual != word, !actual.hasPrefix(word + ":"), !actual.hasPrefix(word + "-") { return false }
                    } else if actual != word {
                        return false
                    }
                }
                return true
            }
        }
    }
}

// MARK: - Flags

enum TurnFlags {
    static let lockfiles: Set<String> = [
        "package-lock.json", "yarn.lock", "pnpm-lock.yaml", "bun.lockb", "Package.resolved", "go.sum", "Cargo.lock", "poetry.lock",
        "Pipfile.lock", "uv.lock", "Gemfile.lock", "composer.lock", "Podfile.lock",
    ]
    static let manifests: Set<String> = ["package.json", "Package.swift", "go.mod", "Cargo.toml", "pyproject.toml", "Gemfile", "Podfile", "composer.json", "Pipfile"]
    /// More than this many lines removed from one file is a large deletion.
    static let largeDeletion = 200
    /// More than this many lines changed in the turn is a large change.
    static let largeDiff = 1000
    /// Files that hold code, for "No tests ran" (docs and config changes do not need a test run).
    static let codeExtensions: Set<String> = [
        "swift", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "rs", "rb", "java", "kt", "kts", "c", "h", "cc", "cpp", "hpp", "m", "mm",
        "cs", "php", "scala", "ex", "exs", "dart", "vue", "svelte", "lua", "sh", "zsh", "st",
    ]

    static func isTest(_ path: String) -> Bool {
        let lower = path.lowercased()
        let name = (lower as NSString).lastPathComponent
        return lower.contains("tests/") || lower.contains("test/") || lower.contains("__tests__/") || lower.contains("spec/")
            || name.hasPrefix("test_") || name.contains("_test.") || name.contains(".test.") || name.contains(".spec.")
            || name.contains("tests.") || name.hasSuffix("test.swift") || name.hasSuffix("spec.rb")
    }

    static func isSecretLike(_ path: String) -> Bool {
        let name = (path.lowercased() as NSString).lastPathComponent
        if name == ".env.example" || name == ".env.sample" || name == ".env.template" { return false }
        return name == ".env" || name.hasPrefix(".env.") || name.hasSuffix(".pem") || name.hasSuffix(".key") || name.hasSuffix(".p12")
            || name == "id_rsa" || name == "id_ed25519" || name.contains("credentials") || name.contains("secret") || name == ".npmrc" || name == ".netrc"
    }

    static func isCI(_ path: String) -> Bool {
        path.hasPrefix(".github/workflows/") || path == ".gitlab-ci.yml" || path.hasPrefix(".circleci/") || path == "Jenkinsfile"
            || path == "azure-pipelines.yml" || path.hasPrefix(".buildkite/")
    }

    static func isCode(_ path: String) -> Bool {
        codeExtensions.contains((path as NSString).pathExtension.lowercased())
    }

    static func compute(_ record: TurnRecord) -> [TurnFlag] {
        var flags: [TurnFlag] = []
        func add(_ kind: TurnFlag.Kind, _ detail: String? = nil) {
            if !flags.contains(where: { $0.kind == kind }) { flags.append(TurnFlag(kind: kind, detail: detail)) }
        }
        let files = record.files
        let inside = files.filter { !$0.outsideRepo }
        let tests = record.testCommands

        if tests.contains(where: \.failed) { add(.testsFailed) }
        if let deletedTest = inside.first(where: { $0.change == .deleted && isTest($0.path) }) { add(.testDeleted, deletedTest.path) }
        if let editedTest = inside.first(where: { $0.change != .deleted && isTest($0.path) }) { add(.testEdited, editedTest.path) }
        if let lock = inside.first(where: { lockfiles.contains(($0.path as NSString).lastPathComponent) }) { add(.lockfile, lock.path) }
        if let manifest = inside.first(where: { manifests.contains(($0.path as NSString).lastPathComponent) || ($0.path as NSString).lastPathComponent.hasPrefix("requirements") && $0.path.hasSuffix(".txt") }) {
            add(.dependencies, manifest.path)
        }
        if let ci = inside.first(where: { isCI($0.path) }) { add(.ci, ci.path) }
        if let secret = files.first(where: { isSecretLike($0.path) }) { add(.secrets, secret.path) }
        if let big = inside.first(where: { ($0.removed ?? 0) > largeDeletion }) { add(.largeDeletion, big.path) }
        if let gone = inside.first(where: { $0.change == .deleted && !isTest($0.path) }) { add(.fileDeleted, gone.path) }
        if record.added + record.removed > largeDiff { add(.largeDiff, "\(record.added + record.removed)") }
        if let away = files.first(where: \.outsideRepo) { add(.outsideRepo, away.path) }
        if record.blocked > 0 { add(.blocked, "\(record.blocked)") }
        if tests.isEmpty, inside.contains(where: { isCode($0.path) }) { add(.noTests) }
        let byCommands = inside.filter { !$0.byTool }
        if !byCommands.isEmpty { add(.commandChanges, "\(byCommands.count)") }
        if record.branchChanged { add(.branchChanged) }
        return flags
    }
}

// MARK: - Text

/// The words the review block, the needs-you line and the undo sheet use for a turn.
enum TurnText {
    /// "3 files", "1 file".
    static func files(_ count: Int) -> String { count == 1 ? "1 file" : "\(count) files" }

    /// "make test ✓" / "npm test ✗": the first two or three words of a test command and how it ended.
    static func test(_ command: TurnCommand) -> String {
        "\(shortTest(command.command)) \(command.failed ? "✗" : "✓")"
    }

    /// The part of a compound command that runs the tests, cut to its first words: "cd app && npm test -- --watch"
    /// reads "npm test".
    static func shortTest(_ command: String) -> String {
        let parts = command.components(separatedBy: "&&").flatMap { $0.components(separatedBy: ";") }
        let part = parts.first(where: TestCommand.matches) ?? command
        let words = part.split(separator: " ").map(String.init).filter { !$0.contains("=") || $0.hasPrefix("-") }
        let keep = words.prefix(words.first == "python" || words.first == "python3" ? 3 : 2)
        return keep.joined(separator: " ")
    }

    /// For a finished conversation in the sidebar and notifications: "3 files changed · tests passed".
    /// Nil when the turn changed nothing and ran no tests, so the caller keeps its own words.
    static func readyLine(_ record: TurnRecord) -> String? {
        var parts: [String] = []
        if !record.files.isEmpty { parts.append(files(record.files.count + record.moreFiles) + " changed") }
        if !record.commits.isEmpty { parts.append(record.commits.count == 1 ? "1 commit" : "\(record.commits.count) commits") }
        let tests = record.testCommands
        if !tests.isEmpty { parts.append(tests.contains(where: \.failed) ? "tests failed" : "tests passed") }
        else if record.flags.contains(where: { $0.kind == .noTests }) { parts.append("no tests ran") }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}
