import XCTest

/// The risk tier shown on the permission card, decided in code. The table errs towards the higher tier.
final class PermissionRiskTests: XCTestCase {
    func testCommandTable() {
        let table: [(String, PermissionRisk)] = [
            ("ls -la", .read),
            ("cat README.md | head -20", .read),
            ("git status", .read),
            ("git log --oneline -5", .read),
            ("git diff main...HEAD", .read),
            ("rg TODO src", .read),
            ("find . -name '*.swift'", .read),
            ("gh pr view 12", .read),
            ("cd src && ls", .read),
            ("echo hi > notes.txt", .edit),
            ("git add -A && git commit -m 'Fix'", .edit),
            ("sed -i '' 's/a/b/' file.txt", .edit),
            ("mkdir -p build", .edit),
            ("git checkout -b feature", .edit),
            ("npm run build", .run),
            ("npm test", .run),
            ("make", .run),
            ("swift build", .run),
            ("python3 scripts/seed.py", .run),
            ("curl http://localhost:8000/health", .run),
            ("echo $(whoami)", .run),
            ("find . -name '*.o' -exec ls {} \\;", .run),
            ("git push", .network),
            ("git push origin feature", .network),
            ("git pull --rebase", .network),
            ("curl -s https://example.com/api", .network),
            ("npm install left-pad", .network),
            ("pip install requests", .network),
            ("gh pr create --fill", .network),
            ("ssh host uptime", .network),
            ("scp a.txt host:/tmp/", .network),
            ("rm -rf build", .destructive),
            ("rm notes.txt", .destructive),
            ("npm test && rm -rf dist", .destructive),
            ("git reset --hard HEAD~1", .destructive),
            ("git clean -fdx", .destructive),
            ("git checkout -- src/app.ts", .destructive),
            ("git restore README.md", .destructive),
            ("git push --force", .destructive),
            ("git branch -D old", .destructive),
            ("find . -name '*.tmp' -delete", .destructive),
            ("echo 'alias x=y' >> ~/.zshrc", .destructive),
            ("sudo rm /etc/hosts", .destructive),
            ("bash -c 'rm -rf /tmp/x'", .destructive),
            ("FOO=1 env rm -f a", .destructive),
            ("ls | xargs rm", .destructive),
        ]
        for (command, tier) in table {
            XCTAssertEqual(PermissionRisk.command(command), tier, command)
        }
    }

    func testToolsOtherThanBash() {
        XCTAssertEqual(PermissionRisk.of(tool: "Read", input: ["file_path": .string("/a/b.swift")]), .read)
        XCTAssertEqual(PermissionRisk.of(tool: "Edit", input: ["file_path": .string("/repo/src/a.swift")]), .edit)
        XCTAssertEqual(PermissionRisk.of(tool: "Write", input: ["file_path": .string("/repo/.git/config")]), .destructive)
        XCTAssertEqual(PermissionRisk.of(tool: "Edit", input: ["file_path": .string("/Users/dev/.ssh/config")]), .destructive)
        XCTAssertEqual(PermissionRisk.of(tool: "WebFetch", input: ["url": .string("https://example.com")]), .network)
        XCTAssertEqual(PermissionRisk.of(tool: "mcp__slack__post_message", input: [:]), .network)
        XCTAssertEqual(PermissionRisk.of(tool: "Task", input: [:]), .run)
    }

    func testSplitKeepsQuotedSeparators() {
        XCTAssertEqual(PermissionRisk.split("echo 'a && b' && ls"), [["echo", "a && b"], ["ls"]])
        XCTAssertEqual(PermissionRisk.split("git commit -m \"x; y\""), [["git", "commit", "-m", "x; y"]])
    }

    // MARK: Card model

    func testCardModelForEachKindOfTool() {
        let bash = PermissionCardModel(PermissionRequest(requestID: "1", toolName: "Bash", description: "Build the project", input: ["command": .string("npm run build"), "description": .string("Build the project")], suggestions: []))
        XCTAssertEqual(bash.title, "Claude wants to run a command")
        XCTAssertEqual(bash.chip, "npm run build")
        XCTAssertEqual(bash.reason, "Build the project")
        XCTAssertEqual(bash.risk, .run)

        let risky = PermissionCardModel(PermissionRequest(requestID: "1", toolName: "Bash", input: ["command": .string("rm -rf build")], suggestions: []))
        XCTAssertEqual(risky.title, "Claude wants to run a command that deletes data")
        XCTAssertEqual(risky.risk.label, "Deletes data")

        let edit = PermissionCardModel(PermissionRequest(requestID: "1", toolName: "Edit", input: ["file_path": .string("/Users/dev/demo/README.md")], suggestions: []))
        XCTAssertEqual(edit.title, "Claude wants to edit README.md")
        XCTAssertEqual(edit.chip, "/Users/dev/demo/README.md")
        XCTAssertEqual(edit.risk, .edit)

        let write = PermissionCardModel(PermissionRequest(requestID: "1", toolName: "Write", input: ["file_path": .string("/Users/dev/demo/NEW.md")], suggestions: []))
        XCTAssertEqual(write.title, "Claude wants to write NEW.md")

        let fetch = PermissionCardModel(PermissionRequest(requestID: "1", toolName: "WebFetch", input: ["url": .string("https://example.com/docs")], suggestions: []))
        XCTAssertEqual(fetch.title, "Claude wants to open example.com")
        XCTAssertEqual(fetch.risk, .network)
        XCTAssertTrue(fetch.risk.isRisky)

        let other = PermissionCardModel(PermissionRequest(requestID: "1", toolName: "mcp__notes__save", displayName: "Save note", input: [:], suggestions: []))
        XCTAssertEqual(other.title, "Claude wants to use Save note")
        XCTAssertEqual(other.chip, "")
        XCTAssertEqual(other.tool, "mcp__notes__save")
    }

    func testCardDropsAReasonThatOnlyRepeatsTheFileName() {
        let edit = PermissionCardModel(PermissionRequest(requestID: "1", toolName: "Edit", description: "README.md", input: ["file_path": .string("/Users/dev/demo/README.md")], suggestions: []), root: "/Users/dev/demo")
        XCTAssertNil(edit.reason)
        XCTAssertEqual(edit.chip, "README.md", "paths inside the repo are shown relative to it")
    }
}
