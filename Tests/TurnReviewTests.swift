import XCTest

/// Turn review and undo: the test-command matcher, the flags, the record built from tool calls and git, the review
/// message, the undo rules, and a real git repo going through a turn.
final class TurnReviewTests: XCTestCase {
    private let start = Date(timeIntervalSince1970: 1_800_000_000)

    // MARK: Test commands

    func testTestCommandMatcher() {
        let yes = ["npm test", "npm run test:unit", "pnpm test", "yarn test --watch", "pytest -q", "python -m pytest tests",
                   "go test ./...", "cargo test", "swift test", "xcodebuild test -scheme x", "make test", "scripts/build.sh test",
                   "jest", "npx vitest run", "cd app && npm test", "CI=1 npm test", "go build ./... && go test ./auth -count=30"]
        let no = ["npm run build", "npm install", "make", "go build", "cat tests/test_seed.py", "pytesting", "git commit -m test",
                  "echo test", "swift build"]
        for command in yes { XCTAssertTrue(TestCommand.matches(command), command) }
        for command in no { XCTAssertFalse(TestCommand.matches(command), command) }
        XCTAssertEqual(TurnText.shortTest("cd app && npm test -- --watch"), "npm test")
        XCTAssertEqual(TurnText.shortTest("python -m pytest -q"), "python -m pytest")
    }

    // MARK: Flags

    private func record(_ files: [TurnFile], commands: [TurnCommand] = [], blocked: Int = 0) -> TurnRecord {
        var record = TurnRecord(id: "u", started: start, ended: start)
        record.files = files
        record.commands = commands
        record.blocked = blocked
        return record
    }

    private func kinds(_ record: TurnRecord) -> [TurnFlag.Kind] { TurnFlags.compute(record).map(\.kind) }

    func testEachFlagOnAndOff() {
        let code = TurnFile(path: "src/cart.ts", added: 1, removed: 1, byTool: true)
        let test = TurnCommand(command: "make test", failed: false, isTest: true)
        XCTAssertEqual(kinds(record([code], commands: [test])), [])
        XCTAssertEqual(kinds(record([code])), [.noTests])
        XCTAssertEqual(kinds(record([TurnFile(path: "README.md", added: 1, removed: 0, byTool: true)])), [], "docs need no test run")

        XCTAssertTrue(kinds(record([TurnFile(path: "tests/test_seed.py", byTool: true)], commands: [test])).contains(.testEdited))
        XCTAssertTrue(kinds(record([TurnFile(path: "tests/test_seed.py", change: .deleted, byTool: true)], commands: [test])).contains(.testDeleted))
        XCTAssertTrue(kinds(record([TurnFile(path: "package-lock.json", byTool: false)])).contains(.lockfile))
        XCTAssertTrue(kinds(record([TurnFile(path: "package.json", byTool: true)])).contains(.dependencies))
        XCTAssertTrue(kinds(record([TurnFile(path: "requirements-dev.txt", byTool: true)])).contains(.dependencies))
        XCTAssertTrue(kinds(record([TurnFile(path: ".github/workflows/ci.yml", byTool: true)])).contains(.ci))
        XCTAssertTrue(kinds(record([TurnFile(path: ".env", byTool: true)])).contains(.secrets))
        XCTAssertFalse(kinds(record([TurnFile(path: ".env.example", byTool: true)])).contains(.secrets))
        XCTAssertTrue(kinds(record([TurnFile(path: "big.md", added: 0, removed: 250, byTool: true)])).contains(.largeDeletion))
        XCTAssertTrue(kinds(record([TurnFile(path: "old.md", change: .deleted, byTool: true)])).contains(.fileDeleted))
        XCTAssertTrue(kinds(record([TurnFile(path: "gen.md", added: 1200, removed: 0, byTool: true)])).contains(.largeDiff))
        XCTAssertTrue(kinds(record([TurnFile(path: "/etc/hosts", byTool: true, outsideRepo: true)])).contains(.outsideRepo))
        XCTAssertEqual(kinds(record([], blocked: 2)), [.blocked])
        XCTAssertEqual(TurnFlags.compute(record([], blocked: 2))[0].title, "2 actions were blocked")
        XCTAssertTrue(kinds(record([code], commands: [TurnCommand(command: "npm test", failed: true, isTest: true)])).contains(.testsFailed))
        let byCommand = TurnFlags.compute(record([TurnFile(path: "data.txt", byTool: false)]))
        XCTAssertEqual(byCommand.map(\.kind), [.commandChanges])
        XCTAssertEqual(byCommand[0].title, "1 file changed by a command")
        for flag in TurnFlags.compute(record([code, TurnFile(path: ".env", byTool: false)], blocked: 1)) {
            XCTAssertLessThanOrEqual(flag.why.components(separatedBy: ". ").count, 2, flag.why)
        }
    }

    // MARK: Building

    func testRecordFromToolCallsAndNumstat() {
        let root = "/Users/dev/demo"
        var inputs = TurnBuilder.Inputs(id: "u1", started: start, ended: start.addingTimeInterval(14), durationMs: 14_000, root: root)
        inputs.start = TurnSnapshot(head: "aaa", tree: "t1", branch: "main")
        inputs.end = TurnSnapshot(head: "aaa", tree: "t2", branch: "main")
        inputs.calls = [
            ToolCall(id: "1", name: "Edit", input: ["file_path": .string("\(root)/README.md")]),
            ToolCall(id: "2", name: "Write", input: ["file_path": .string("\(root)/notes/plan.md")]),
            ToolCall(id: "3", name: "Bash", input: ["command": .string("echo x >> data.txt")]),
            ToolCall(id: "4", name: "Edit", input: ["file_path": .string("\(root)/src/fail.ts")]),
            ToolCall(id: "5", name: "Write", input: ["file_path": .string("/tmp/elsewhere.txt")]),
            ToolCall(id: "6", name: "Bash", input: ["command": .string("make test")]),
        ]
        inputs.outcomes = [
            "1": ToolOutcome(toolUseID: "1", isError: false, excerpt: "updated"),
            "2": ToolOutcome(toolUseID: "2", isError: false, excerpt: "created"),
            "3": ToolOutcome(toolUseID: "3", isError: false, excerpt: ""),
            "4": ToolOutcome(toolUseID: "4", isError: true, excerpt: "String not found"),
            "5": ToolOutcome(toolUseID: "5", isError: false, excerpt: "created"),
            "6": ToolOutcome(toolUseID: "6", isError: true, excerpt: "1 failed"),
        ]
        inputs.numstat = "2\t1\tREADME.md\n3\t0\tnotes/plan.md\n1\t0\tdata.txt\n"
        inputs.nameStatus = "M\tREADME.md\nA\tnotes/plan.md\nM\tdata.txt\n"
        let record = TurnBuilder.build(inputs)
        XCTAssertEqual(record.files.map(\.path), ["README.md", "notes/plan.md", "data.txt", "/tmp/elsewhere.txt"])
        XCTAssertEqual(record.files.map(\.byTool), [true, true, false, true])
        XCTAssertEqual(record.files[1].change, .added)
        XCTAssertTrue(record.files[3].outsideRepo)
        XCTAssertEqual(record.added, 6)
        XCTAssertEqual(record.removed, 1)
        XCTAssertEqual(record.commands.map(\.failed), [false, true])
        XCTAssertEqual(record.testCommands.map(\.command), ["make test"])
        XCTAssertEqual(record.commandFiles.map(\.path), ["data.txt"])
        XCTAssertEqual(Set(record.flags.map(\.kind)), [.outsideRepo, .testsFailed, .commandChanges])
        XCTAssertTrue(record.isWorthShowing)
        XCTAssertEqual(TurnText.readyLine(record), "4 files changed · tests failed")
    }

    func testAQuietTurnIsNotShown() {
        var inputs = TurnBuilder.Inputs(id: "u", started: start, ended: start, root: "/r")
        inputs.start = TurnSnapshot(head: "a", tree: "t", branch: "main")
        inputs.end = TurnSnapshot(head: "a", tree: "t", branch: "main")
        inputs.calls = [ToolCall(id: "1", name: "Read", input: ["file_path": .string("/r/a.txt")])]
        let record = TurnBuilder.build(inputs)
        XCTAssertFalse(record.isWorthShowing)
        XCTAssertNil(TurnText.readyLine(record))
    }

    func testRecordRoundTripsThroughTheTranscript() throws {
        var record = TurnRecord(id: "u", started: start, ended: start, durationMs: 1200, startTree: "a", endTree: "b")
        record.files = [TurnFile(path: "x.swift", change: .added, added: 3, removed: 0, byTool: true)]
        record.commands = [TurnCommand(command: "swift test", failed: false, isTest: true, excerpt: "ok")]
        record.flags = TurnFlags.compute(record)
        record.undone = TurnUndoNote(date: start, restored: ["x.swift"], notRestored: [])
        let transcript = Transcript(entries: [.prompt(text: "Go", date: start), .review(record)])
        let data = try XCTUnwrap(transcript.encoded())
        let entries = try XCTUnwrap(Transcript.decode(data))
        XCTAssertEqual(entries, transcript.entries)
        XCTAssertEqual(Transcript(entries: entries).latestReview?.record, record)
        XCTAssertNil(Transcript(entries: entries + [.prompt(text: "Next", date: start)]).latestReview)
    }

    // MARK: Review message

    func testReviewMessageForTwoComments() {
        let text = ReviewMessage.text([
            ReviewComment(path: "src/cart.ts", lines: 12...14, quote: "return Math.round(price * quantity * 100) / 100;", text: "Round per line, not per order."),
            ReviewComment(path: "tests/test_seed.py", lines: 3...3, quote: "def test_placeholder():", text: "Replace this with a real test of the seed script."),
        ])
        XCTAssertEqual(text, """
        Comments on your changes:
        1. src/cart.ts:12-14
           > return Math.round(price * quantity * 100) / 100;
           Round per line, not per order.
        2. tests/test_seed.py:3
           > def test_placeholder():
           Replace this with a real test of the seed script.
        Address each numbered comment and reply briefly per number.
        """)
    }

    // MARK: Undo

    func testUndoAvailability() {
        var record = self.record([TurnFile(path: "a.md", byTool: true)])
        XCTAssertEqual(TurnUndo.availability(record, isLatest: true, running: false, sessionOpen: true), .available)
        XCTAssertEqual(TurnUndo.availability(record, isLatest: true, running: true, sessionOpen: true), .running)
        XCTAssertEqual(TurnUndo.availability(record, isLatest: false, running: false, sessionOpen: true), .notLatest)
        XCTAssertEqual(TurnUndo.availability(record, isLatest: true, running: false, sessionOpen: false), .sessionEnded)
        XCTAssertEqual(TurnUndo.availability(self.record([TurnFile(path: "a.md", byTool: false)]), isLatest: true, running: false, sessionOpen: true), .nothingToRestore)
        record.undone = TurnUndoNote(date: start, restored: [], notRestored: [])
        XCTAssertEqual(TurnUndo.availability(record, isLatest: true, running: false, sessionOpen: true), .alreadyUndone)
    }

    func testUndoPlanListsCommandChangesAsNotCovered() {
        let record = self.record([TurnFile(path: "README.md", byTool: true), TurnFile(path: "notes.md", change: .added, byTool: true), TurnFile(path: "data.txt", byTool: false)])
        let preview = RewindPreview.parse(ok: true, payload: .object([
            "canRewind": .bool(true), "filesChanged": .array([.string("/private/var/ws/demo/README.md"), .string("/var/ws/demo/notes.md")]),
            "insertions": .int(1), "deletions": .int(5),
        ]), error: nil)
        XCTAssertTrue(preview.canRewind)
        let plan = TurnUndo.plan(record, preview: preview, root: "/var/ws/demo")
        XCTAssertEqual(plan.restore, ["README.md", "notes.md"])
        XCTAssertEqual(plan.notCovered, ["data.txt"])
        let sheet = TurnUndo.confirmation(plan)
        XCTAssertEqual(sheet.title, "Undo this turn?")
        XCTAssertTrue(sheet.body.contains("Restores 2 files to how they were before this turn (+1 −5):"))
        XCTAssertTrue(sheet.body.contains("• data.txt"))
        XCTAssertEqual(TurnUndo.note(plan), "Undid this turn: restored README.md and notes.md. Not undone: data.txt (changed by commands).")
        XCTAssertEqual(TurnUndo.contextLine(plan), "[The user undid your previous turn: README.md, notes.md restored to how they were before it; data.txt not restored.]")
        XCTAssertFalse(RewindPreview.parse(ok: false, payload: nil, error: "No checkpoint").canRewind)
    }

    // MARK: A real repo

    private var root: URL!

    private func shell(_ arguments: [String]) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        process.arguments = ["git", "-c", "user.name=T", "-c", "user.email=t@example.com"] + arguments
        process.currentDirectoryURL = root
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try? process.run()
        process.waitUntilExit()
    }

    private func write(_ path: String, _ text: String) throws {
        let url = root.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func read(_ path: String) -> String? { try? String(contentsOf: root.appendingPathComponent(path), encoding: .utf8) }

    func testATurnInARealRepo() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("initd-turn-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        shell(["init", "-q", "-b", "main"])
        try write(".gitignore", "build/\n")
        try write("README.md", "# demo\n\none\ntwo\nthree\n")
        try write("data.txt", "1\n")
        shell(["add", "-A"])
        shell(["commit", "-q", "-m", "start"])
        // Work from before the turn: an uncommitted edit and an untracked file, which must not count as the turn's.
        try write("draft.md", "draft\n")
        try write("README.md", "# demo\n\none\ntwo\nthree\nbefore\n")

        let before = try XCTUnwrap(TurnGit.snapshot(root))
        XCTAssertNotNil(before.tree)
        XCTAssertEqual(before.branch, "main")
        XCTAssertEqual(TurnGit.git(["status", "--porcelain"], in: root).output.contains("A "), false, "the real index is untouched")

        // The turn: Claude edits README and writes a new file; a command changes data.txt and commits draft.md.
        try write("README.md", "# demo\n\none\nTWO\nthree\nbefore\n")
        try write("notes/plan.md", "plan\n")
        try write("data.txt", "1\n2\n")
        try write("build/out.o", "binary-ish\n")
        shell(["add", "draft.md"])
        shell(["commit", "-q", "-m", "Add the draft"])

        let after = try XCTUnwrap(TurnGit.snapshot(root))
        var inputs = TurnBuilder.Inputs(id: "u", started: start, ended: start, root: root.path)
        inputs.start = before
        inputs.end = after
        inputs.calls = [
            ToolCall(id: "1", name: "Edit", input: ["file_path": .string(root.appendingPathComponent("README.md").path)]),
            ToolCall(id: "2", name: "Write", input: ["file_path": .string(root.appendingPathComponent("notes/plan.md").path)]),
        ]
        inputs.outcomes = ["1": ToolOutcome(toolUseID: "1", isError: false, excerpt: ""), "2": ToolOutcome(toolUseID: "2", isError: false, excerpt: "")]
        let record = TurnGit.record(inputs, root: root)
        XCTAssertEqual(record.files.map(\.path).sorted(), ["README.md", "data.txt", "notes/plan.md"], "draft.md and the ignored build output are not the turn's")
        XCTAssertEqual(record.files.first { $0.path == "README.md" }?.added, 1)
        XCTAssertEqual(record.files.first { $0.path == "README.md" }?.removed, 1)
        XCTAssertEqual(record.files.first { $0.path == "data.txt" }?.byTool, false)
        XCTAssertEqual(record.files.first { $0.path == "notes/plan.md" }?.change, .added)
        XCTAssertEqual(record.commits.count, 1)
        XCTAssertTrue(record.commits[0].hasSuffix("\tAdd the draft"))

        // The turn's diff, then one hunk put back.
        let diff = TurnGit.diff(.turn, record: record, base: nil, root: root, paths: ["README.md"])
        let file = try XCTUnwrap(DiffModel.parse(diff.output).first)
        XCTAssertEqual(file.hunks.count, 1)
        let reverted = TurnGit.revert(patch: file.patch(for: file.hunks[0]), root: root)
        XCTAssertTrue(reverted.ok, reverted.error)
        XCTAssertEqual(read("README.md"), "# demo\n\none\ntwo\nthree\nbefore\n", "back to how it was before the turn, keeping the earlier edit")
        // A second time it no longer applies, and nothing changes.
        XCTAssertFalse(TurnGit.revert(patch: file.patch(for: file.hunks[0]), root: root).ok)
        XCTAssertEqual(read("README.md"), "# demo\n\none\ntwo\nthree\nbefore\n")

        // Uncommitted shows the untracked new file as added; Branch compares with main's history.
        let uncommitted = DiffModel.parse(TurnGit.diff(.uncommitted, record: nil, base: nil, root: root).output)
        XCTAssertTrue(uncommitted.contains { $0.path == "notes/plan.md" && $0.status == .added })
        XCTAssertTrue(uncommitted.contains { $0.path == "data.txt" })

        // The gutter: README has one added line against HEAD; an untracked file has no tracked marks.
        let marks = try XCTUnwrap(TurnGit.gutter(path: "README.md", root: root))
        XCTAssertEqual(marks.lines[6], .added)
        XCTAssertNil(TurnGit.gutter(path: "notes/plan.md", root: root))
    }
}
