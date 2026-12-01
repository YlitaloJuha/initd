import XCTest

/// The health checks on real, temporary git repos. A check that fires when it shouldn't teaches people to ignore all
/// of them, so most checks have a false-positive case next to the true one.
/// Key-shaped strings are put together at run time, so this file never contains one (and the app's own S2 stays quiet).
final class HealthChecksTests: XCTestCase {
    private var root: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("initd-health-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        try git(["init", "-q", "-b", "main"])
        // The machine's global ignore file must not decide what these tests see.
        try git(["config", "core.excludesFile", "/dev/null"])
        try git(["config", "core.autocrlf", "false"])
        try git(["config", "user.name", "Test"])
        try git(["config", "user.email", "test@example.com"])
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    // MARK: S1 secrets files

    func testATrackedEnvWithASecretIsFoundButDefaultsAndTemplatesAreNot() throws {
        try write(".env.example", "API_KEY=your-key-here\n")
        try write(".env.development", "VITE_TITLE=Shop\nDEBUG=1\n")
        try commit()
        XCTAssertEqual(result("S1").state, .passes, "templates and non-secret defaults are fine")
        try write(".env", "DATABASE_URL=postgres://shop:hunter2@db/shop\n")
        try commit()
        let found = result("S1")
        XCTAssertEqual(found.state, .fails)
        XCTAssertEqual(found.evidence, [".env"])
        XCTAssertTrue(found.isAlarm)
    }

    func testKeyFilesCountByContentNotOnlyByName() throws {
        try write("certs/ca.pem", "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n")
        try write("keys/deploy.pub", "ssh-ed25519 AAAA test")
        try write("id_ed25519.pub", "ssh-ed25519 AAAA test")
        try write(".npmrc", "//registry.npmjs.org/:_authToken=${NPM_TOKEN}\n")
        try commit()
        XCTAssertEqual(result("S1").state, .passes, "public certificates, public keys and env references are not secrets")
        try write("certs/server.key", "-----BEGIN EC " + "PRIVATE KEY-----\nMHc\n")
        try write("id_ed25519", "-----BEGIN OPENSSH " + "PRIVATE KEY-----\n")
        try commit()
        XCTAssertEqual(Set(result("S1").evidence), ["certs/server.key", "id_ed25519"])
    }

    func testANpmTokenWrittenOutIsASecret() throws {
        try write(".npmrc", "//registry.npmjs.org/:_authToken=npm_" + String(repeating: "a1", count: 18) + "\n")
        try commit()
        XCTAssertEqual(result("S1").state, .fails)
    }

    // MARK: S2 key-shaped strings

    func testAKeyShapedStringIsFoundAndTheEvidenceNeverHoldsIt() throws {
        let key = "AKIA" + "Z7Q2M8KD" + "W4NBP3XR"
        try write("tools/upload.py", "import os\n\nKEY = \"\(key)\"\n")
        try commit()
        let found = result("S2")
        XCTAssertEqual(found.state, .fails)
        XCTAssertEqual(found.evidence, ["tools/upload.py:3"])
        XCTAssertFalse(found.line.contains(key))
        XCTAssertFalse(HealthChecks.prompt(for: found)?.contains(key) ?? true, "the fix prompt never repeats the key")
        XCTAssertTrue(found.isAlarm)
    }

    func testDocumentedExamplesAndFillersAreNotKeys() throws {
        try write("docs/aws.md", "AWS uses " + "AKIA" + "IOSFODNN7EXAMPLE" + " in its docs.\n")
        try write("config/sample.yml", "key: " + "AKIA" + String(repeating: "X", count: 16) + "\n")
        try write("test/fixture.txt", "token = " + "gh" + "p_" + String(repeating: "a", count: 36) + "  # fake\n")
        try commit()
        XCTAssertEqual(result("S2").state, .passes)
    }

    func testOtherKeyFormatsAreFound() throws {
        try write("a.py", "TOKEN = '" + "gh" + "p_" + String(repeating: "a1B2", count: 9) + "'\n")
        try write("b.txt", "-----BEGIN RSA " + "PRIVATE KEY-----\n")
        try write("c.env.sh", "export ANTHROPIC=" + "sk-" + "ant-" + String(repeating: "Ab3_", count: 6) + "\n")
        try commit()
        XCTAssertEqual(Set(result("S2").evidence), ["a.py:1", "b.txt:1", "c.env.sh:1"])
    }

    func testASearchThatCannotFinishCouldNotTell() {
        let files = StubFiles(tracked: ["a.py"])
        files.searchResult = nil
        XCTAssertEqual(HealthChecks.keyStrings(RepoFacts(files)).state, .couldNotTell)
        XCTAssertNil(HealthChecks.run(files).alarm)
    }

    // MARK: F1 and F2 test command

    func testNoTestCommandFailsAndNpmsPlaceholderScriptDoesNotCount() throws {
        try write("package.json", #"{"name":"x","scripts":{"test":"echo \"Error: no test specified\" && exit 1"}}"#)
        try write("index.js", "console.log(1)\n")
        try commit()
        XCTAssertEqual(result("F1").state, .fails)
        XCTAssertEqual(result("F2").state, .notApplicable)
        XCTAssertEqual(result("F9").state, .notApplicable, "CI is only asked for once there is a test command")
    }

    func testMakeTestPassesAndTheInstructionFileMustSayIt() throws {
        try write("package.json", #"{"name":"x"}"#)
        try write("Makefile", "VERSION := 1\n\ntest: build\n\tnode --test\n")
        try write("CLAUDE.md", "# x\n\n- Build: `make build`\n")
        try commit()
        XCTAssertEqual(result("F1").state, .passes)
        XCTAssertEqual(result("F1").line, "Tests run with `make test`.")
        XCTAssertEqual(result("F2").state, .fails)
        try write("CLAUDE.md", "# x\n\n- Test: `make test`\n")
        XCTAssertEqual(result("F2").state, .passes)
    }

    func testAnEquivalentSpellingOfTheTestCommandCounts() throws {
        try write("package.json", #"{"name":"x","scripts":{"test":"vitest"}}"#)
        try write("AGENTS.md", "Run the tests with `pnpm run test`.\n")
        try commit()
        XCTAssertEqual(result("F2").state, .passes)
    }

    func testPytestAndDocumentedScriptsAreTestCommands() throws {
        try write("pyproject.toml", "[project]\nname = \"x\"\n")
        try write("tests/test_math.py", "def test_one():\n    assert 1\n")
        try commit()
        XCTAssertEqual(result("F1").line, "Tests run with `pytest`.")
        try write("scripts/check.sh", "#!/bin/sh\n")
        try write("CLAUDE.md", "```sh\n$ scripts/check.sh test   # everything\n```\n")
        try commit()
        XCTAssertEqual(result("F1").line, "Tests run with `scripts/check.sh test`.", "the documented command comes first")
    }

    func testATwinCATProjectWithoutKnownTestsCouldNotTell() throws {
        try write("Line.tsproj", "<TcSmProject/>")
        try write("PLC/PLC.plcproj", "<Project/>")
        try commit()
        XCTAssertEqual(result("F1").state, .couldNotTell)
        XCTAssertEqual(result("F5").state, .notApplicable, "no linter is asked of PLC code")
    }

    func testPOUFilesAloneDoNotMakeATwinCATProject() throws {
        try write("lib/MAIN.TcPOU", "PROGRAM MAIN\nEND_PROGRAM\n")
        try commit()
        XCTAssertEqual(HealthChecks.run(GitRepoFiles(root: root)).languages, [])
    }

    // MARK: I1, I2, I4 instruction files

    func testACodeRepoWithoutInstructionsFailsAndANotesRepoDoesNotApply() throws {
        try write("notes.md", "# Notes\n")
        try commit()
        XCTAssertEqual(result("I1").state, .notApplicable)
        try write("main.swift", "print(1)\n")
        try commit()
        XCTAssertEqual(result("I1").state, .fails)
    }

    func testClaudeMdMustImportAgentsMdWhenBothExist() throws {
        try write("AGENTS.md", "# x\n")
        try write("CLAUDE.md", "# x\nSee `@AGENTS.md` for more.\n")
        try commit()
        XCTAssertEqual(result("I2").state, .fails, "an import inside code is not an import")
        try write("CLAUDE.md", "@AGENTS.md\n\n- Claude-only line.\n")
        XCTAssertEqual(result("I2").state, .passes)
    }

    func testASymlinkedClaudeMdCounts() throws {
        try write("AGENTS.md", "# x\n")
        try FileManager.default.createSymbolicLink(atPath: root.appendingPathComponent("CLAUDE.md").path, withDestinationPath: "AGENTS.md")
        XCTAssertEqual(result("I2").state, .passes)
    }

    func testLengthFailsOverTwoHundredLines() throws {
        try write("CLAUDE.md", String(repeating: "- a line\n", count: 200))
        XCTAssertEqual(result("I4").state, .passes)
        try write("CLAUDE.md", String(repeating: "- a line\n", count: 201))
        XCTAssertEqual(result("I4").state, .fails)
        XCTAssertEqual(result("I4").line, "`CLAUDE.md` is 201 lines, over the 200 that Anthropic suggests.")
    }

    // MARK: I3 dead references

    func testDeadPathsImportsAndCommandsAreFound() throws {
        try write("package.json", #"{"scripts":{"dev":"vite"}}"#)
        try write("src/app.ts", "export {}\n")
        try write("CLAUDE.md", """
        @docs/rules.md

        - Entry point: `src/app.ts`, old one was `src/main.ts`.
        - Run `npm run dev`, then `npm run lint` and `make test`.
        - Read the [guide](docs/guide.md).
        """)
        try commit()
        let found = result("I3")
        XCTAssertEqual(found.state, .fails)
        XCTAssertEqual(Set(found.evidence), ["@docs/rules.md", "src/main.ts", "npm run lint", "make test", "docs/guide.md"])
        XCTAssertTrue(found.line.hasPrefix("`CLAUDE.md` points to 5 things that don't exist"))
    }

    func testThingsThatOnlyLookLikeDeadReferencesAreNotFlagged() throws {
        try write("Sources/App/Theme.swift", "\n")
        try write("Sources/App/MainWindowController+Git.swift", "\n")
        try write("scripts/build.sh", "#!/bin/sh\n")
        try write(".gitignore", "build/\n")
        try write("CLAUDE.md", """
        # x

        - Colours live in `Theme.swift`; git actions in `+Git.swift`; tokens in `App/Theme.swift`.
        - Work on `feat/new-thing`, compare with `origin/main`, never touch `~/.zshrc` or `.env`.
        - Replace `path/to/file.py` and `<name>.md`; output goes to `build/out.json`.
        - Build with `scripts/build.sh test`. Ask @someone. Docs: [site](https://example.org/x.md), [top](#top).

        ```
        Sources/
          Old/Thing.swift
        ```
        """)
        try commit()
        XCTAssertEqual(result("I3").state, .passes, result("I3").evidence.joined(separator: ", "))
    }

    func testAMakefileThatIncludesOthersIsNotGuessedAt() throws {
        try write("Makefile", "include common.mk\n")
        try write("CLAUDE.md", "Run `make lint`.\n")
        try write("main.go", "package main\n")
        try commit()
        XCTAssertEqual(result("I3").state, .passes)
    }

    // MARK: I7 personal files

    func testPersonalClaudeFilesMustBeIgnored() throws {
        try write("main.py", "print(1)\n")
        try write(".claude/settings.local.json", "{}")
        XCTAssertEqual(result("I7").state, .fails)
        XCTAssertEqual(result("I7").priority, .should)
        try write(".gitignore", ".claude/settings.local.json\n")
        XCTAssertEqual(result("I7").state, .passes)
        try git(["add", "-f", ".claude/settings.local.json"])
        try commit()
        XCTAssertEqual(result("I7").state, .fails)
        XCTAssertEqual(result("I7").priority, .must)
    }

    // MARK: S3 .gitignore

    func testAnUnignoredEnvIsAMustAndCachesAreAShould() throws {
        try write("pyproject.toml", "[project]\nname = \"x\"\n")
        try write(".gitignore", ".DS_Store\n")
        try commit()
        XCTAssertEqual(result("S3").state, .fails)
        XCTAssertEqual(result("S3").evidence, ["__pycache__/"])
        XCTAssertEqual(result("S3").priority, .should)
        try write(".env", "DEBUG=1\n")
        XCTAssertEqual(result("S3").priority, .must)
        try write(".gitignore", ".DS_Store\n.env\n__pycache__/\n")
        XCTAssertEqual(result("S3").state, .passes)
    }

    func testAnXcodeGenProjectThatIgnoresItsGeneratedProjectPasses() throws {
        try write("project.yml", "name: app\ntargets:\n  app:\n    type: application\n")
        try write(".gitignore", ".DS_Store\n*.xcodeproj\n")
        try commit()
        XCTAssertEqual(result("S3").state, .passes)
    }

    // MARK: C3 line endings

    func testCRLFFilesNeedALineEndingRule() throws {
        try write("tool.bat", "echo 1\r\necho 2\r\n")
        try write("main.c", "int main(void) { return 0; }\n")
        try commit()
        XCTAssertEqual(result("C3").state, .fails)
        XCTAssertEqual(result("C3").evidence, ["tool.bat"])
        try write(".gitattributes", "* text=auto\n*.png binary\n")
        XCTAssertEqual(result("C3").state, .passes)
    }

    func testLFOnlyReposDoNotNeedALineEndingRule() throws {
        try write("main.c", "int main(void) { return 0; }\n")
        try commit()
        XCTAssertEqual(result("C3").state, .notApplicable)
    }

    // MARK: F5 linter, F7 strict types

    func testALinterNamedAnywhereInTheToolingCounts() throws {
        try write("pyproject.toml", "[project]\nname = \"x\"\n")
        try commit()
        XCTAssertEqual(result("F5").state, .fails)
        XCTAssertEqual(result("F5").line, "No linter for Python, so Claude gets no quick signal on likely mistakes.")
        try write(".pre-commit-config.yaml", "repos:\n  - repo: https://github.com/astral-sh/ruff-pre-commit\n    hooks:\n      - id: ruff\n")
        XCTAssertEqual(result("F5").state, .passes, "Ruff with default rules has no config file")
    }

    func testStrictTypeScriptWithCommentsAndTrailingCommas() throws {
        try write("package.json", #"{"name":"x"}"#)
        try write("tsconfig.json", "{\n  // strict on\n  \"compilerOptions\": { \"strict\": true, /* yes */ },\n}\n")
        XCTAssertEqual(result("F7").state, .passes)
        try write("tsconfig.json", "{ \"compilerOptions\": { \"target\": \"es2022\" } }")
        XCTAssertEqual(result("F7").state, .fails)
    }

    func testAnExtendedTsconfigIsFollowedOrLeftUntold() throws {
        try write("package.json", #"{"name":"x"}"#)
        try write("tsconfig.json", #"{ "extends": "@tsconfig/strictest/tsconfig.json" }"#)
        XCTAssertEqual(result("F7").state, .couldNotTell)
        try write("tsconfig.base.json", #"{ "compilerOptions": { "strict": true } }"#)
        try write("tsconfig.json", #"{ "extends": "./tsconfig.base" }"#)
        XCTAssertEqual(result("F7").state, .passes)
    }

    // MARK: F9 CI

    func testCIOnGitHubMustRunTheTests() throws {
        try write("package.json", #"{"scripts":{"test":"vitest"}}"#)
        try commit()
        XCTAssertEqual(result("F9").state, .notApplicable, "no GitHub remote and no workflows")
        try git(["remote", "add", "origin", "https://github.com/someone/x.git"])
        XCTAssertEqual(result("F9").state, .fails)
        try write(".github/workflows/ci.yml", "on: [push, pull_request]\njobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - run: npm test\n")
        try commit()
        XCTAssertEqual(result("F9").state, .passes)
    }

    // MARK: P1 PLC safety

    func testSafetyFoldersAreOnlyCheckedOnceNamed() throws {
        try write("Line.tsproj", "<TcSmProject/>")
        try write("Safety/FB_EStop.TcPOU", "FUNCTION_BLOCK FB_EStop\n")
        try commit()
        XCTAssertEqual(result("P1").state, .notApplicable, "a PLC project isn't asked for anything until folders are named either")
        let named = HealthOptions(safetyFolders: ["safety"])
        XCTAssertEqual(result("P1", named).state, .fails)
        try write(".claude/settings.json", #"{"permissions":{"deny":["Write(Safety/**)"]}}"#)
        XCTAssertEqual(result("P1", named).state, .fails, "a Write rule alone leaves Edit open")
        try write(".claude/settings.json", #"{"permissions":{"deny":["Edit(./Safety/**)"]}}"#)
        XCTAssertEqual(result("P1", named).state, .passes)
        XCTAssertEqual(result("P1", HealthOptions(safetyFolders: ["TwinSAFE"])).state, .notApplicable, "no folder by that name")
    }

    func testProtectedFoldersAreCheckedInAnyRepoOnceNamed() throws {
        try write("vendor/lib.py", "\n")
        try commit()
        XCTAssertEqual(result("P1").state, .notApplicable, "outside a PLC project, nothing is asked for until folders are named")
        XCTAssertEqual(result("P1", HealthOptions(safetyFolders: ["vendor"])).state, .fails)
        try write(".claude/settings.json", #"{"permissions":{"deny":["Edit(vendor/**)"]}}"#)
        XCTAssertEqual(result("P1", HealthOptions(safetyFolders: ["vendor"])).state, .passes)
    }

    func testDenyRuleShapes() {
        XCTAssertTrue(HealthChecks.denies("Edit(Safety/**)", "Safety"))
        XCTAssertTrue(HealthChecks.denies("Edit(/Safety/**)", "Safety"))
        XCTAssertTrue(HealthChecks.denies("Edit(**/Safety/**)", "PLC/Safety"))
        XCTAssertTrue(HealthChecks.denies("Edit", "Safety"))
        XCTAssertFalse(HealthChecks.denies("Edit(Safety/a.TcPOU)", "Safety"))
        XCTAssertFalse(HealthChecks.denies("Read(Safety/**)", "Safety"))
        XCTAssertEqual(HealthOptions.folders(from: " Safety, TwinSAFE/ ,\n"), ["Safety", "TwinSAFE"])
    }

    // MARK: The whole report

    func testEveryFixPromptAsksForAProposalFirst() throws {
        try write("Line.tsproj", "<TcSmProject/>")
        try write("Safety/a.TcPOU", "x\r\n")
        try write("AGENTS.md", "Run `make test`.\n")
        try write("CLAUDE.md", "# x\n")
        try write("tools/up.py", "K = '" + "AKIA" + "Z7Q2M8KDW4NBP3XR" + "'\n")
        try commit()
        try write(".env", "X=1\n")
        let report = HealthChecks.run(GitRepoFiles(root: root), options: HealthOptions(safetyFolders: ["Safety"]))
        let failing = report.results.filter { $0.state == .fails }
        XCTAssertEqual(Set(failing.map(\.id)), ["S2", "I3", "I2", "P1", "S3", "C3"])
        for result in failing {
            let prompt = try XCTUnwrap(HealthChecks.prompt(for: result), result.id)
            XCTAssertTrue(prompt.hasSuffix("Propose the change first and wait for my go-ahead."), result.id)
            XCTAssertLessThanOrEqual(result.fix?.count ?? 0, 400, result.id)
        }
        XCTAssertEqual(report.alarm?.id, "S2")
    }

    func testCatalogueCopyIsCompleteCalmAndSourced() {
        XCTAssertEqual(HealthCatalog.all.count, 15)
        XCTAssertEqual(Set(HealthCatalog.all.map(\.id)).count, 15)
        let allowedCaps: Set<String> = ["AGENTS", "CLAUDE", "CRLF", "TWINCAT"]
        for check in HealthCatalog.all {
            let sentences = check.why.components(separatedBy: ". ").count
            XCTAssertLessThanOrEqual(sentences, 3, check.id)
            XCTAssertFalse(check.why.contains("!"), check.id)
            for word in check.why.split(whereSeparator: { !$0.isLetter }) where word.count >= 5 && word == word.uppercased() {
                XCTAssertTrue(allowedCaps.contains(String(word)), "\(check.id): \(word)")
            }
        }
        XCTAssertEqual(HealthCatalog.all.filter(\.alarm).map(\.id), ["S1", "S2"], "only a committed secret may mark the sidebar")
    }

    func testHiddenChecksAreTakenOutAndKeptPerRepo() {
        var hidden = HealthHidden(stored: ["/a": ["F5", "nonsense"], "/b": ["S2"]])
        XCTAssertEqual(hidden.stored, ["/a": ["F5"], "/b": ["S2"]])
        XCTAssertTrue(hidden.isHidden("F5", in: "/a"))
        XCTAssertFalse(hidden.isHidden("F5", in: "/b"))
        hidden.hide("I4", in: "/a")
        XCTAssertEqual(hidden.all.map { "\($0.repo) \($0.id)" }, ["/a F5", "/a I4", "/b S2"])
        hidden.show("S2", in: "/b")
        XCTAssertNil(hidden.stored["/b"])
        let report = HealthReport(results: [HealthResult("S2", .fails, "x"), HealthResult("F5", .fails, "y")], languages: [], otherProjects: [])
        XCTAssertEqual(hidden.filter(report, repo: "/a").results.map(\.id), ["S2"])
        XCTAssertEqual(HealthHidden().filter(report, repo: "/a").alarm?.id, "S2")
    }

    /// This app's own instruction file is the acceptance case for I3: every path and command in it must exist.
    func testThisAppsOwnInstructionFileHasNoDeadReferences() {
        let repo = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        let report = HealthChecks.run(GitRepoFiles(root: repo))
        XCTAssertEqual(report.result("I3")?.state, .passes, report.result("I3")?.evidence.joined(separator: ", ") ?? "")
        XCTAssertEqual(report.result("I1")?.state, .passes)
        XCTAssertEqual(report.result("F1")?.state, .passes)
        XCTAssertEqual(report.result("F2")?.state, .passes)
        XCTAssertEqual(report.result("S1")?.state, .passes)
        XCTAssertEqual(report.result("S2")?.state, .passes)
    }

    // MARK: Helpers

    private func result(_ id: String, _ options: HealthOptions = HealthOptions()) -> HealthResult {
        HealthChecks.run(GitRepoFiles(root: root), options: options).result(id)!
    }

    private func write(_ path: String, _ text: String) throws {
        let url = root.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private func commit() throws {
        try git(["add", "-A"])
        try git(["-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "x"])
    }

    @discardableResult
    private func git(_ arguments: [String]) throws -> String {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/git")
        process.arguments = arguments
        process.currentDirectoryURL = root
        let output = Pipe()
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        let exited = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in exited.signal() } // waitUntilExit polls, which makes these tests slow
        try process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        exited.wait()
        guard process.terminationStatus == 0 else { throw NSError(domain: "git", code: Int(process.terminationStatus)) }
        return String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

/// A repo held in memory, for the cases a real repo can't produce on demand (a search that times out).
private final class StubFiles: RepoFiles {
    let tracked: [String]
    var contents: [String: String] = [:]
    var searchResult: [SearchHit]? = []

    init(tracked: [String]) { self.tracked = tracked }

    func read(_ path: String) -> String? { contents[path] }
    func exists(_ path: String) -> Bool { contents[path] != nil }
    func isIgnored(_ path: String) -> Bool { false }
    func linkDestination(_ path: String) -> String? { nil }
    var crlfFiles: [String] { [] }
    var remoteURL: String? { nil }
    func search(_ patterns: [String]) -> [SearchHit]? { searchResult }
}
