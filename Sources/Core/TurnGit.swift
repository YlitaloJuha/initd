import Foundation

/// The git commands behind turn review: snapshots before and after a turn, the turn's diff, the diffs of the other
/// review scopes, and putting one hunk back. Synchronous: call them off the main thread. Foundation only, so the
/// integration test runs them on a temporary repo.
enum TurnGit {
    struct Result {
        var status: Int32
        var output: String
        var error: String
        var ok: Bool { status == 0 }
    }

    /// Runs git in `directory`. `environment` is added to the process's own; `input` goes to stdin.
    static func git(_ arguments: [String], in directory: URL, environment: [String: String] = [:], input: String? = nil, timeout: TimeInterval = 20) -> Result {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/git")
        process.arguments = ["-c", "core.quotepath=false", "-c", "core.fsmonitor=false"] + arguments
        process.currentDirectoryURL = directory
        var env = ProcessInfo.processInfo.environment
        env["GIT_TERMINAL_PROMPT"] = "0"
        env["GIT_OPTIONAL_LOCKS"] = "0"
        for (key, value) in environment { env[key] = value }
        process.environment = env
        let output = Pipe(), errors = Pipe(), stdin = Pipe()
        process.standardOutput = output
        process.standardError = errors
        process.standardInput = input == nil ? FileHandle.nullDevice : stdin
        let exited = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in exited.signal() }
        do { try process.run() } catch { return Result(status: -1, output: "", error: error.localizedDescription) }
        let timer = DispatchWorkItem { if process.isRunning { process.terminate() } }
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + timeout, execute: timer)
        if let input {
            DispatchQueue.global(qos: .userInitiated).async {
                try? stdin.fileHandleForWriting.write(contentsOf: Data(input.utf8))
                try? stdin.fileHandleForWriting.close()
            }
        }
        var errorData = Data()
        let group = DispatchGroup()
        group.enter()
        DispatchQueue.global(qos: .userInitiated).async {
            errorData = errors.fileHandleForReading.readDataToEndOfFile()
            group.leave()
        }
        let data = output.fileHandleForReading.readDataToEndOfFile()
        group.wait()
        exited.wait()
        timer.cancel()
        return Result(status: process.terminationStatus, output: String(decoding: data, as: UTF8.self), error: String(decoding: errorData, as: UTF8.self))
    }

    // MARK: Snapshots

    /// HEAD, the branch and a tree of the whole working copy. The tree is written through a copy of the index, so
    /// the real index, refs and files are never touched; untracked files are in it, ignored ones are not.
    /// Nil when the folder is not a git repo.
    static func snapshot(_ root: URL) -> TurnSnapshot? {
        let inside = git(["rev-parse", "--is-inside-work-tree"], in: root, timeout: 5)
        guard inside.ok, inside.output.hasPrefix("true") else { return nil }
        var snapshot = TurnSnapshot()
        let head = git(["rev-parse", "--verify", "-q", "HEAD"], in: root, timeout: 5)
        snapshot.head = head.ok ? head.output.trimmingCharacters(in: .whitespacesAndNewlines) : nil
        let branch = git(["symbolic-ref", "--short", "-q", "HEAD"], in: root, timeout: 5)
        snapshot.branch = branch.ok ? branch.output.trimmingCharacters(in: .whitespacesAndNewlines) : nil

        let temporary = FileManager.default.temporaryDirectory.appendingPathComponent("initd-index-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: temporary) }
        // Starting from the real index keeps git's file stat cache, so only changed files are read.
        let indexPath = git(["rev-parse", "--git-path", "index"], in: root, timeout: 5).output.trimmingCharacters(in: .whitespacesAndNewlines)
        if !indexPath.isEmpty {
            let index = indexPath.hasPrefix("/") ? URL(fileURLWithPath: indexPath) : root.appendingPathComponent(indexPath)
            try? FileManager.default.copyItem(at: index, to: temporary)
        }
        let environment = ["GIT_INDEX_FILE": temporary.path]
        guard git(["add", "-A", "--", "."], in: root, environment: environment, timeout: 15).ok else { return snapshot }
        let tree = git(["write-tree"], in: root, environment: environment, timeout: 10)
        if tree.ok { snapshot.tree = tree.output.trimmingCharacters(in: .whitespacesAndNewlines) }
        return snapshot
    }

    /// Builds the record for a turn from its two snapshots and what the CLI reported.
    static func record(_ inputs: TurnBuilder.Inputs, root: URL) -> TurnRecord {
        var inputs = inputs
        if let from = inputs.start?.tree, let to = inputs.end?.tree {
            inputs.numstat = git(["diff", "--numstat", "--no-renames", from, to], in: root).output
            inputs.nameStatus = git(["diff", "--name-status", "--no-renames", from, to], in: root).output
        }
        if let from = inputs.start?.head, let to = inputs.end?.head, from != to {
            inputs.commitLog = git(["log", "--format=%h%x09%s", "\(from)..\(to)"], in: root).output
        }
        return TurnBuilder.build(inputs)
    }

    // MARK: Review scopes

    /// The unified diff a review shows. `paths` limits it to some files; empty means all.
    static func diff(_ scope: ReviewScope, record: TurnRecord?, base: String?, root: URL, paths: [String] = []) -> Result {
        let limit = paths.isEmpty ? [] : ["--"] + paths
        switch scope {
        case .turn:
            guard let record, let from = record.startTree, let to = record.endTree else {
                return Result(status: 1, output: "", error: "No snapshot of this turn")
            }
            return git(["diff", "--no-color", "--no-renames", from, to] + limit, in: root)
        case .uncommitted:
            var result = git(["diff", "--no-color", "--no-renames", "HEAD"] + limit, in: root)
            // Untracked files are shown as added, each against /dev/null.
            let untracked = git(["ls-files", "--others", "--exclude-standard"] + limit, in: root).output
                .split(separator: "\n").map(String.init).prefix(TurnBuilder.fileLimit)
            for file in untracked {
                let added = git(["diff", "--no-color", "--no-index", "--", "/dev/null", file], in: root)
                result.output += added.output
            }
            return result
        case .branch:
            guard let base else { return Result(status: 1, output: "", error: "No base branch") }
            let mergeBase = git(["merge-base", base, "HEAD"], in: root)
            guard mergeBase.ok else { return Result(status: 1, output: "", error: "No common history with \(base)") }
            let from = mergeBase.output.trimmingCharacters(in: .whitespacesAndNewlines)
            return git(["diff", "--no-color", "--no-renames", from] + limit, in: root)
        }
    }

    /// Takes one hunk back out of the working copy. Fails, changing nothing, when the lines have changed since.
    static func revert(patch: String, root: URL) -> Result {
        let check = git(["apply", "-R", "--check", "--recount", "-"], in: root, input: patch)
        guard check.ok else { return check }
        return git(["apply", "-R", "--recount", "-"], in: root, input: patch)
    }

    /// The file as the last commit has it, as a checkout would write it (line endings and filters applied): what the
    /// editor compares the open text with, live, for its change marks. Nil when git does not track the file; empty
    /// when it is new since the last commit.
    static func headText(path: String, root: URL) -> String? {
        let tracked = git(["ls-files", "--error-unmatch", "--", path], in: root, timeout: 5)
        guard tracked.ok else { return nil }
        // `./` makes the path relative to the working folder, not to the top of the repo.
        let blob = git(["cat-file", "--filters", "HEAD:./\(path)"], in: root, timeout: 10)
        return blob.ok ? blob.output : ""
    }

    /// `git diff -U0 HEAD -- <path>` for the reader's gutter; an untracked file is nil (all of it is new).
    static func gutter(path: String, root: URL) -> GutterMarks? {
        let tracked = git(["ls-files", "--error-unmatch", "--", path], in: root, timeout: 5)
        guard tracked.ok else { return nil }
        return GutterMarks.parse(git(["diff", "--no-color", "-U0", "HEAD", "--", path], in: root, timeout: 10).output)
    }
}

/// What a review compares.
enum ReviewScope: String, Codable, CaseIterable {
    /// From the snapshot before the turn to the one after it.
    case turn
    /// The working copy against HEAD, untracked files included.
    case uncommitted
    /// The working copy against where this branch left its base.
    case branch

    var title: String {
        switch self {
        case .turn: "This turn"
        case .uncommitted: "Uncommitted"
        case .branch: "Branch"
        }
    }
}
