import XCTest

final class UnsavedBackupTests: XCTestCase {
    private var folder: URL!
    private var store: UnsavedBackupStore { UnsavedBackupStore(folder: folder) }

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("unsaved-\(UUID().uuidString)")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: folder)
    }

    /// Saved dates are kept to the second (ISO 8601), so the default is a whole second.
    private func backup(_ path: String, base: String? = "old\n", edited: String = "new\n",
                        saved: Date = Date(timeIntervalSince1970: Date().timeIntervalSince1970.rounded(.down))) -> UnsavedBackup {
        UnsavedBackup(path: path, base: base.map { Data($0.utf8) }, edited: Data(edited.utf8), saved: saved)
    }

    func testABackupComesBackAsItWasWritten() throws {
        let written = backup("/repo/src/cart.ts")
        try store.write(written)
        XCTAssertEqual(store.backup(for: "/repo/src/cart.ts"), written)
        XCTAssertEqual(store.all(), [written])
    }

    func testAKeptOverDeletionBackupHasNoBase() throws {
        let written = backup("/repo/gone.ts", base: nil)
        try store.write(written)
        XCTAssertEqual(store.backup(for: "/repo/gone.ts")?.base, nil)
    }

    func testWritingAgainReplacesTheFilesOneBackup() throws {
        try store.write(backup("/repo/a.ts", edited: "first\n"))
        try store.write(backup("/repo/a.ts", edited: "second\n"))
        XCTAssertEqual(store.all().count, 1)
        XCTAssertEqual(store.backup(for: "/repo/a.ts")?.edited, Data("second\n".utf8))
    }

    func testRemovingLetsTheBackupGo() throws {
        try store.write(backup("/repo/a.ts"))
        store.remove(path: "/repo/a.ts")
        XCTAssertNil(store.backup(for: "/repo/a.ts"))
        store.remove(path: "/repo/never.ts") // nothing there: no error
    }

    func testBackupsUnderARepoAreOnlyItsOwn() throws {
        for path in ["/work/demo/b.ts", "/work/demo/src/a.ts", "/work/demo-2/c.ts", "/work/other/d.ts"] { try store.write(backup(path)) }
        XCTAssertEqual(store.backups(under: "/work/demo").map(\.path), ["/work/demo/b.ts", "/work/demo/src/a.ts"])
        XCTAssertEqual(store.backups(under: "/work/demo/").map(\.path), ["/work/demo/b.ts", "/work/demo/src/a.ts"])
    }

    func testOldBackupsAreLetGo() throws {
        let now = Date()
        try store.write(backup("/repo/old.ts", saved: now.addingTimeInterval(-UnsavedBackupStore.maxAge - 60)))
        try store.write(backup("/repo/recent.ts", saved: now.addingTimeInterval(-60)))
        store.removeOld(now: now)
        XCTAssertEqual(store.all().map(\.path), ["/repo/recent.ts"])
    }

    func testNamesAreStableAndDiffer() {
        XCTAssertEqual(UnsavedBackupStore.name(for: "/a/b.ts"), UnsavedBackupStore.name(for: "/a/b.ts"))
        XCTAssertNotEqual(UnsavedBackupStore.name(for: "/a/b.ts"), UnsavedBackupStore.name(for: "/a/c.ts"))
        XCTAssertEqual(UnsavedBackupStore.name(for: "/a/b.ts").count, 64)
    }

    func testAnEmptyOrMissingFolderHasNoBackups() {
        XCTAssertEqual(store.all(), [])
        XCTAssertEqual(store.backups(under: "/repo"), [])
    }

    /// What a restored backup becomes is the editor's usual rule, with the backup's base and edits.
    func testRestoreFollowsTheDiskChangeRule() {
        let old = Data("old\n".utf8), edited = Data("new\n".utf8)
        XCTAssertEqual(DiskChange.decide(base: old, disk: old, edited: edited), .none, "unchanged since: simply unsaved")
        XCTAssertEqual(DiskChange.decide(base: old, disk: edited, edited: edited), .adopt, "saved elsewhere since: nothing to bring back")
        XCTAssertEqual(DiskChange.decide(base: old, disk: Data("other\n".utf8), edited: edited), .ask, "changed since: the user chooses")
        XCTAssertEqual(DiskChange.decide(base: old, disk: nil, edited: edited), .ask, "deleted since: the user chooses")
    }
}
