import CryptoKit
import XCTest

/// The symbol index saved between launches: what is kept, what is read again, and what is never trusted.
final class SymbolIndexArchiveTests: XCTestCase {
    private var root: URL!
    /// Where the indexes are saved, as the app's data folder would be.
    private var folder: URL!
    private typealias Archive = SymbolIndexArchive

    override func setUpWithError() throws {
        let base = FileManager.default.temporaryDirectory.appendingPathComponent("symbol-archive-\(UUID().uuidString)")
        root = base.appendingPathComponent("repo")
        folder = base.appendingPathComponent("saved")
        try write("src/cart.ts", "export function lineTotal(price: number, quantity: number): number {\n  return price * quantity;\n}\nexport const VAT = 0.24;\n")
        try write("src/components/Cart.tsx", "export function Cart({ items }) {\n  return null;\n}\n")
        try write("mac/Totals.swift", "struct Totals {\n    func grand() -> Int { 0 }\n    var ünïcödé = \"€\"\n}\n")
        try write("scripts/seed_db.py", "def seed(region):\n    pass\n")
        try write("README.md", "# lineTotal\n")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root.deletingLastPathComponent())
    }

    private func write(_ path: String, _ text: String) throws {
        let url = root.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private var paths: [String] { ["src/cart.ts", "src/components/Cart.tsx", "mac/Totals.swift", "scripts/seed_db.py", "README.md"] }

    private func rejection(_ work: () throws -> Any) -> Archive.Rejection? {
        do {
            _ = try work()
            return nil
        } catch {
            return error as? Archive.Rejection
        }
    }

    // MARK: The format

    func testRoundTripKeepsEveryField() throws {
        let index = SymbolIndex.build(root: root, paths: paths)
        let data = Archive.encode(index, skipping: ["node_modules", "build"])
        let decoded = try Archive.decode(data, root: root, skipping: ["build", "node_modules"])
        XCTAssertEqual(decoded.files, index.files, "paths, languages, sizes, exact dates and every symbol")
        XCTAssertTrue(decoded.files.contains { $0.symbols.contains { $0.container == "Totals" } }, "containers too")
        XCTAssertTrue(decoded.files.contains { $0.symbols.contains { $0.name == "ünïcödé" } })
        XCTAssertLessThan(abs(decoded.savedAt.timeIntervalSinceNow), 60)
    }

    func testAnotherScannerFormatOrFolderIsIgnored() throws {
        let index = SymbolIndex.build(root: root, paths: paths)
        let data = Archive.encode(index, skipping: [], scanner: "1-aaaa")
        XCTAssertEqual(rejection { try Archive.decode(data, root: self.root, skipping: [], scanner: "2-bbbb") }, .scanner)
        XCTAssertEqual(rejection { try Archive.decode(data, root: self.root.appendingPathComponent("src"), skipping: [], scanner: "1-aaaa") }, .otherFolder)
        XCTAssertEqual(rejection { try Archive.decode(data, root: self.root, skipping: ["node_modules"], scanner: "1-aaaa") }, .otherFolder)
        var newer = data
        newer[Archive.magic.count] &+= 1
        XCTAssertEqual(rejection { try Archive.decode(newer, root: self.root, skipping: [], scanner: "1-aaaa") }, .format)
        XCTAssertNil(rejection { try Archive.decode(data, root: self.root, skipping: [], scanner: "1-aaaa") })
    }

    func testScannerKeyChangesWithWhatTheScannerFinds() {
        let scan: (String, String) -> [CodeSymbol] = { CodeSymbols.symbols(in: $0, fileName: $1) }
        let key = Archive.scannerKey
        XCTAssertTrue(key.hasPrefix("\(CodeSymbols.version)-"))
        XCTAssertEqual(key, Archive.makeScannerKey(version: CodeSymbols.version, scan: scan), "the same scanner, the same key")
        XCTAssertNotEqual(key, Archive.makeScannerKey(version: CodeSymbols.version + 1, scan: scan), "a new version")
        let other = Archive.makeScannerKey(version: CodeSymbols.version) { Array(scan($0, $1).dropLast()) }
        XCTAssertNotEqual(key, other, "a scanner that finds something else, with the version left as it was")
    }

    func testTheSamplesCoverEveryLanguage() {
        XCTAssertEqual(Set(Archive.samples.compactMap { CodeLanguage.of(fileName: $0.fileName) }), Set(CodeLanguage.allCases))
        for sample in Archive.samples {
            XCTAssertFalse(CodeSymbols.symbols(in: sample.text, fileName: sample.fileName).isEmpty, sample.fileName)
        }
    }

    func testDamagedBytesAreRejectedNeverTrusted() throws {
        let index = SymbolIndex.build(root: root, paths: paths)
        let data = Archive.encode(index, skipping: [])
        XCTAssertEqual(rejection { try Archive.decode(Data(), root: self.root, skipping: []) }, .damaged)
        XCTAssertEqual(rejection { try Archive.decode(Data("not an index at all".utf8), root: self.root, skipping: []) }, .damaged)
        // Cut short anywhere (a write that never finished) or a byte changed anywhere: the checksum says so.
        for cut in 0..<data.count {
            XCTAssertEqual(rejection { try Archive.decode(data.prefix(cut), root: self.root, skipping: []) }, .damaged, "cut at \(cut)")
        }
        for at in Archive.magic.count + 4..<data.count {
            var bad = data
            bad[at] ^= 0x5A
            XCTAssertEqual(rejection { try Archive.decode(bad, root: self.root, skipping: []) }, .damaged, "byte \(at) changed")
        }
    }

    func testNonsenseWithAValidChecksumNeverTraps() throws {
        let index = SymbolIndex.build(root: root, paths: paths)
        let data = Archive.encode(index, skipping: [])
        let body = data.count - Archive.checksumLength
        // Every byte after the format changed in turn, the checksum made right again: the reader meets nonsense it
        // cannot tell by the checksum. It must refuse it or read it, and never trap or allocate without bound.
        for at in Archive.magic.count + 4..<body {
            for flip: UInt8 in [0x01, 0x80, 0xFF] {
                var bad = Data(data.prefix(body))
                bad[at] ^= flip
                bad.append(contentsOf: SHA256.hash(data: bad).prefix(Archive.checksumLength))
                _ = try? Archive.decode(bad, root: root, skipping: [])
            }
        }
    }

    // MARK: On disk

    func testASavedIndexIsCheckedAgainstTheDisk() throws {
        let disk = SymbolIndexDisk(folder: folder)
        XCTAssertNil(disk.save(SymbolIndex.build(root: root, paths: paths), skipping: []).failure)
        // While the app was closed: one file edited, one deleted, one added, one edited without changing its size.
        try write("src/cart.ts", "export function grandTotal() {}\n")
        try FileManager.default.removeItem(at: root.appendingPathComponent("scripts/seed_db.py"))
        try write("src/new.ts", "export function freshOne() {}\n")
        let tsx = root.appendingPathComponent("src/components/Cart.tsx")
        try write("src/components/Cart.tsx", "export function Shop({ items }) {\n  return null;\n}\n")
        try FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSinceNow: 10)], ofItemAtPath: tsx.path)

        let loaded = disk.load(root: root, skipping: [])
        XCTAssertNil(loaded.rejection)
        let saved = try XCTUnwrap(loaded.index)
        XCTAssertTrue(saved.hasDefinition("lineTotal"), "as it was saved, until checked")
        XCTAssertEqual(saved.builtAt, .distantPast, "so the store checks it at once")

        let listed = paths.filter { $0 != "scripts/seed_db.py" } + ["src/new.ts"]
        let checked = SymbolIndex.build(root: root, paths: listed, previous: saved)
        XCTAssertEqual(checked.filesRead, 3, "the two edited files and the new one; the unchanged Swift file is not read")
        XCTAssertEqual(checked.changes, SymbolIndex.Changes(reused: 1, changed: 2, added: 1, dropped: 1))
        XCTAssertTrue(checked.hasDefinition("grandTotal"))
        XCTAssertTrue(checked.hasDefinition("Shop"), "an edit of the same size is seen by its date")
        XCTAssertFalse(checked.hasDefinition("lineTotal"))
        XCTAssertFalse(checked.hasDefinition("seed"), "a deleted file's symbols go")
        XCTAssertTrue(checked.hasDefinition("freshOne"))
        XCTAssertTrue(checked.hasDefinition("grand"), "the unchanged file keeps its symbols")

        // A file list from before the delete still drops the file: it is not there to check.
        let stale = SymbolIndex.build(root: root, paths: paths + ["src/new.ts"], previous: saved)
        XCTAssertFalse(stale.hasDefinition("seed"))
        XCTAssertEqual(stale.changes.dropped, 1)

        let unchanged = SymbolIndex.build(root: root, paths: listed, previous: checked)
        XCTAssertEqual(unchanged.filesRead, 0)
        XCTAssertTrue(unchanged.changes.none)
    }

    func testWhatCannotBeUsedIsDeleted() throws {
        let disk = SymbolIndexDisk(folder: folder)
        XCTAssertEqual(disk.load(root: root, skipping: []).rejection, .missing)
        let index = SymbolIndex.build(root: root, paths: paths)
        let url = disk.url(root: root, skipping: [])

        XCTAssertNil(disk.save(index, skipping: [], scanner: "0-old").failure)
        let old = disk.load(root: root, skipping: [])
        XCTAssertEqual(old.rejection, .scanner)
        XCTAssertNil(old.index)
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.path))

        XCTAssertNil(disk.save(index, skipping: []).failure)
        var bytes = try Data(contentsOf: url)
        bytes[bytes.count / 2] ^= 0xFF
        try bytes.write(to: url)
        XCTAssertEqual(disk.load(root: root, skipping: []).rejection, .damaged)
        XCTAssertFalse(FileManager.default.fileExists(atPath: url.path))
    }

    func testEachRepoAndSkippedSetHasItsOwnFile() {
        let disk = SymbolIndexDisk(folder: folder)
        let a = disk.url(root: root, skipping: [])
        XCTAssertEqual(a, disk.url(root: URL(fileURLWithPath: root.path + "/src/.."), skipping: []), "the folder however it is spelt")
        XCTAssertNotEqual(a, disk.url(root: root, skipping: ["node_modules"]))
        XCTAssertNotEqual(a, disk.url(root: root.appendingPathComponent("src"), skipping: []))
        XCTAssertEqual(a.deletingLastPathComponent().standardizedFileURL.path, folder.standardizedFileURL.path)
        XCTAssertEqual(a.deletingPathExtension().lastPathComponent.count, 16)
    }

    func testSizeIsBounded() throws {
        let index = SymbolIndex.build(root: root, paths: paths)
        let tiny = SymbolIndexDisk(folder: folder, fileLimit: 100)
        XCTAssertNotNil(tiny.save(index, skipping: []).failure, "an index over the limit is not saved")
        XCTAssertFalse(FileManager.default.fileExists(atPath: tiny.url(root: root, skipping: []).path))

        // Four repos' indexes of one size; the budget holds two and a half: those used longest ago go.
        let roots = ["a", "b", "c", "d"].map { root.appendingPathComponent($0) }
        func small(_ other: URL) throws -> SymbolIndex {
            try FileManager.default.createDirectory(at: other, withIntermediateDirectories: true)
            try "func f() {}\n".write(to: other.appendingPathComponent("f.swift"), atomically: true, encoding: .utf8)
            return SymbolIndex.build(root: other, paths: ["f.swift"])
        }
        let probe = SymbolIndexDisk(folder: root.deletingLastPathComponent().appendingPathComponent("probe"))
        let size = probe.save(try small(roots[0]), skipping: []).bytes
        let disk = SymbolIndexDisk(folder: folder, budget: size * 5 / 2)
        func exists(_ other: URL) -> Bool { FileManager.default.fileExists(atPath: disk.url(root: other, skipping: []).path) }
        func used(_ other: URL, secondsAgo: TimeInterval) throws {
            try FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSinceNow: -secondsAgo)], ofItemAtPath: disk.url(root: other, skipping: []).path)
        }
        XCTAssertNil(disk.save(try small(roots[0]), skipping: []).failure)
        try used(roots[0], secondsAgo: 300)
        XCTAssertNil(disk.save(try small(roots[1]), skipping: []).failure)
        try used(roots[1], secondsAgo: 200)
        XCTAssertNil(disk.save(try small(roots[2]), skipping: []).failure)
        XCTAssertFalse(exists(roots[0]), "over the budget: the one used longest ago goes")
        XCTAssertTrue(exists(roots[1]) && exists(roots[2]))
        try used(roots[2], secondsAgo: 100)
        // Reading one counts as using it.
        XCTAssertNotNil(disk.load(root: roots[1], skipping: []).index)
        XCTAssertNil(disk.save(try small(roots[3]), skipping: []).failure)
        XCTAssertFalse(exists(roots[2]))
        XCTAssertTrue(exists(roots[1]) && exists(roots[3]))
    }

    func testSavesWaitToSettleThenComeAtMostOnceAMinute() {
        XCTAssertEqual(SymbolIndexSaving.delay(sinceLastSave: nil), SymbolIndexSaving.settle, "the first save once a build settles")
        XCTAssertEqual(SymbolIndexSaving.delay(sinceLastSave: 5), SymbolIndexSaving.gap - 5)
        XCTAssertEqual(SymbolIndexSaving.delay(sinceLastSave: 600), SymbolIndexSaving.settle)
    }

    // MARK: The store

    func testTheStoreUsesTheSavedIndexAtOnceThenChecksIt() async throws {
        let disk = SymbolIndexDisk(folder: folder)
        // The first launch builds from nothing and saves.
        let first = SymbolIndexStore(disk: disk)
        let built = await first.index(for: root, skipping: [], maxAge: 60)
        XCTAssertTrue(built.hasDefinition("lineTotal"))
        await first.saveNow(root: root, skipping: [])
        let firstReport = await first.report(for: root, skipping: [])
        XCTAssertEqual(firstReport?.load?.rejection, .missing)
        XCTAssertEqual(firstReport?.readyFromDisk, false)
        XCTAssertEqual(firstReport?.saves, 1)
        XCTAssertEqual(firstReport?.unsaved, false)
        XCTAssertTrue(FileManager.default.fileExists(atPath: disk.url(root: root, skipping: []).path))

        // While closed, a file is added. The next launch has the saved index at once, as it was saved.
        try write("src/new.ts", "export function freshOne() {}\n")
        let second = SymbolIndexStore(disk: disk)
        let available = await second.available(for: root, skipping: [])
        let saved = try XCTUnwrap(available)
        XCTAssertTrue(saved.hasDefinition("lineTotal"))
        XCTAssertFalse(saved.hasDefinition("freshOne"))
        let loadedReport = await second.report(for: root, skipping: [])
        XCTAssertEqual(loadedReport?.readyFromDisk, true)
        XCTAssertNil(loadedReport?.load?.rejection)
        XCTAssertNil(loadedReport?.load?.index, "the report keeps timings, not a second index")
        // Its refresh reads only the new file, and the index is saved again.
        let checked = await second.refresh(root, []).value
        XCTAssertEqual(checked.filesRead, 1)
        XCTAssertTrue(checked.hasDefinition("freshOne"))
        let cached = await second.cached(for: root, skipping: [])
        XCTAssertTrue(cached === checked)
        await second.saveNow(root: root, skipping: [])
        let secondSaves = await second.report(for: root, skipping: [])?.saves
        XCTAssertEqual(secondSaves, 1)

        // The launch after that: nothing changed, nothing read, nothing written.
        let third = SymbolIndexStore(disk: disk)
        let again = await third.index(for: root, skipping: [], maxAge: 60)
        XCTAssertTrue(again.hasDefinition("freshOne"))
        let unchanged = await third.refresh(root, []).value
        XCTAssertEqual(unchanged.filesRead, 0)
        XCTAssertTrue(unchanged.changes.none)
        await third.saveNow(root: root, skipping: [])
        let thirdReport = await third.report(for: root, skipping: [])
        XCTAssertEqual(thirdReport?.saves, 0)
        XCTAssertEqual(thirdReport?.firstRefresh?.filesRead, 0)

        // An edit (a save in the editor, Claude's change) marks it for saving.
        try write("src/new.ts", "export function freshTwo() {}\n")
        await third.update(root: root, skipping: [], files: [root.appendingPathComponent("src/new.ts").standardizedFileURL.path])
        let edited = await third.report(for: root, skipping: [])
        XCTAssertEqual(edited?.unsaved, true)
        await third.saveNow(root: root, skipping: [])
        let afterEdit = await third.report(for: root, skipping: [])?.saves
        XCTAssertEqual(afterEdit, 1)
    }

    func testAColdStoreNeverReadsTheSavedIndex() async throws {
        let disk = SymbolIndexDisk(folder: folder)
        XCTAssertNil(disk.save(SymbolIndex.build(root: root, paths: paths), skipping: []).failure)
        let cold = SymbolIndexStore(disk: disk, readsSaved: false)
        let none = await cold.available(for: root, skipping: [])
        XCTAssertNil(none)
        let built = await cold.index(for: root, skipping: [], maxAge: 60)
        XCTAssertEqual(built.filesRead, 4, "built from nothing")
        // Still saved afterwards, for the next launch.
        await cold.saveNow(root: root, skipping: [])
        let report = await cold.report(for: root, skipping: [])
        XCTAssertNil(report?.load)
        XCTAssertEqual(report?.readyFromDisk, false)
        XCTAssertEqual(report?.saves, 1)
    }

    func testAStoreWithoutADiskSavesNothing() async {
        let store = SymbolIndexStore()
        _ = await store.index(for: root, skipping: [], maxAge: 60)
        await store.saveNow(root: root, skipping: [])
        let report = await store.report(for: root, skipping: [])
        XCTAssertNil(report?.load)
        XCTAssertEqual(report?.saves, 0)
        XCTAssertEqual(report?.unsaved, false)
        XCTAssertFalse(FileManager.default.fileExists(atPath: folder.path))
    }
}
