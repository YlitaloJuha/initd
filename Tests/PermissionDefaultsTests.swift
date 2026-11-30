import XCTest

final class PermissionDefaultsTests: XCTestCase {
    private func write(_ json: String, to url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try json.write(to: url, atomically: true, encoding: .utf8)
    }

    func testTheMostSpecificSettingsFileWins() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("perm-defaults-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        let home = root.appendingPathComponent("home"), repo = root.appendingPathComponent("repo")
        XCTAssertNil(PermissionDefaults.mode(folder: repo, home: home))

        try write(#"{"permissions":{"defaultMode":"auto"}}"#, to: home.appendingPathComponent(".claude/settings.json"))
        XCTAssertEqual(PermissionDefaults.mode(folder: repo, home: home), "auto")

        try write(#"{"permissions":{"allow":[]}}"#, to: repo.appendingPathComponent(".claude/settings.json"))
        XCTAssertEqual(PermissionDefaults.mode(folder: repo, home: home), "auto", "a project file without a mode leaves the user's")

        try write(#"{"permissions":{"defaultMode":"default"}}"#, to: repo.appendingPathComponent(".claude/settings.local.json"))
        XCTAssertEqual(PermissionDefaults.mode(folder: repo, home: home), "manual")
    }

    func testSessionsLaunchWithoutAModeUnlessOneWasSet() {
        let inputs = SessionInputs(repoName: "demo", repoPath: "/Users/dev/demo", readOnly: nil)
        XCTAssertFalse(SessionAssembler.launch(inputs, LaunchOptions(permissionMode: "")).arguments.contains("--permission-mode"))
        let plan = SessionAssembler.launch(inputs, LaunchOptions(permissionMode: "plan")).arguments
        XCTAssertEqual(plan[plan.firstIndex(of: "--permission-mode")! + 1], "plan")
    }
}
