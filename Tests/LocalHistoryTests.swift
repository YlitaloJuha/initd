import XCTest

final class LocalHistoryTests: XCTestCase {
    private var folder: URL!
    private let root = "/Users/dev/demo"
    private let now = Date(timeIntervalSince1970: Date().timeIntervalSince1970.rounded(.down))

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("local-history-\(UUID().uuidString)")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: folder)
    }

    private func store(_ limits: LocalHistoryStore.Limits = .init()) -> LocalHistoryStore {
        LocalHistoryStore(folder: folder, limits: limits)
    }

    private func data(_ text: String) -> Data { Data(text.utf8) }

    private func change(in path: String = "src/cart.ts", _ kind: LocalVersion.Kind = .saved, detail: String? = nil, at seconds: TimeInterval = 0,
                        before: String? = nil, beforeAt: TimeInterval? = nil, after: String?) -> LocalChange {
        LocalChange(path: path, kind: kind, detail: detail, date: now.addingTimeInterval(seconds), before: before.map(data),
                    beforeDate: beforeAt.map { now.addingTimeInterval($0) }, after: after.map(data))
    }

    private func utc() -> Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        return calendar
    }

    // MARK: Blobs

    func testContentIsStoredOnceUnderItsHash() throws {
        let history = store()
        let text = data(String(repeating: "let total = lines.reduce(0, +)\n", count: 200))
        let first = try history.put(text)
        let second = try history.put(text)
        XCTAssertEqual(first, second)
        XCTAssertEqual(first, LocalHistory.hash(text))
        XCTAssertEqual(first.count, 64)
        XCTAssertEqual(history.content(first), text)
        let files = try FileManager.default.subpathsOfDirectory(atPath: folder.appendingPathComponent("blobs").path)
            .filter { !$0.hasSuffix("/") && $0.contains("/") }
        XCTAssertEqual(files, [String(first.prefix(2)) + "/" + String(first.dropFirst(2))])
    }

    func testSourceIsCompressedAndTinyFilesAreNot() throws {
        let source = data(String(repeating: "function lineTotal(item) { return item.price * item.quantity }\n", count: 100))
        let packed = LocalHistoryStore.pack(source)
        XCTAssertEqual(packed.first, UInt8(ascii: "z"))
        XCTAssertLessThan(packed.count, source.count / 4)
        XCTAssertEqual(LocalHistoryStore.unpack(packed), source)

        let tiny = data("x")
        XCTAssertEqual(LocalHistoryStore.pack(tiny), data("rx"))
        XCTAssertEqual(LocalHistoryStore.unpack(LocalHistoryStore.pack(tiny)), tiny)
        XCTAssertEqual(LocalHistoryStore.unpack(LocalHistoryStore.pack(Data())), Data())
        XCTAssertNil(LocalHistoryStore.unpack(data("?nonsense")))
    }

    func testBinaryAndHugeFilesAreNotRecorded() throws {
        var limits = LocalHistoryStore.Limits()
        limits.fileSize = 1000
        let history = store(limits)
        XCTAssertFalse(LocalHistory.isRecordable(Data([0x89, 0x50, 0x4e, 0x47, 0, 1]), limit: 1000))
        XCTAssertTrue(LocalHistory.isRecordable(data("plain text\n"), limit: 1000))
        XCTAssertEqual(try history.record(LocalChange(path: "logo.png", kind: .saved, after: Data([1, 0, 2])), root: root), [])
        XCTAssertEqual(try history.record(change(after: String(repeating: "a", count: 1001)), root: root), [])
        XCTAssertTrue(history.log(root).isEmpty)
        // A huge "before" is left out; the change itself is still kept.
        let added = try history.record(change(before: String(repeating: "b", count: 1001), after: "small\n"), root: root)
        XCTAssertEqual(added.map(\.before), [false])
    }

    // MARK: Recording

    func testAFirstSaveKeepsWhatItReplacedThenTheSave() throws {
        let history = store()
        let added = try history.record(change(before: "old\n", after: "new\n"), root: root)
        XCTAssertEqual(added.map(\.before), [true, false])
        XCTAssertEqual(added.map(\.title), ["Before saving", "Saved"])
        XCTAssertLessThan(added[0].date, added[1].date)
        XCTAssertEqual(history.content(added[0].blob!), data("old\n"))
        XCTAssertEqual(history.content(added[1].blob!), data("new\n"))
        XCTAssertEqual(history.versions(of: "src/cart.ts", root: root).map(\.id), [added[1].id, added[0].id])
    }

    func testTheSameContentAgainIsNotANewVersion() throws {
        let history = store()
        try history.record(change(before: "old\n", after: "new\n"), root: root)
        XCTAssertEqual(try history.record(change(.claude, detail: "Fix", at: 60, before: "new\n", after: "new\n"), root: root), [])
        XCTAssertEqual(try history.record(change(.outside, at: 90, after: "new\n"), root: root), [])
        XCTAssertEqual(history.log(root).count, 2)
    }

    func testSavesWithinTheMergeWindowAreOneVersion() throws {
        let history = store()
        try history.record(change(after: "one\n"), root: root)
        let merged = try history.record(change(at: 5, before: "one\n", after: "two\n"), root: root)
        XCTAssertEqual(merged.count, 1)
        XCTAssertEqual(history.versions(of: "src/cart.ts", root: root).count, 1)
        XCTAssertEqual(history.content(history.versions(of: "src/cart.ts", root: root)[0].blob!), data("two\n"))
        try history.record(change(at: 30, before: "two\n", after: "three\n"), root: root)
        XCTAssertEqual(history.versions(of: "src/cart.ts", root: root).count, 2)
        // Claude's edits are never merged: each is a step to go back to.
        try history.record(change(.claude, detail: "Fix", at: 31, after: "four\n"), root: root)
        try history.record(change(.claude, detail: "Fix", at: 32, after: "five\n"), root: root)
        XCTAssertEqual(history.versions(of: "src/cart.ts", root: root).count, 4)
    }

    func testAChangeSeenFromOutsideBecomesClaudesWhenClaudeReportsIt() throws {
        let history = store()
        try history.record(change(.outside, before: "old\n", after: "new\n"), root: root)
        let renamed = try history.record(change(.claude, detail: "Fix rounding", at: 1, after: "new\n"), root: root)
        XCTAssertEqual(renamed.count, 2)
        XCTAssertEqual(history.versions(of: "src/cart.ts", root: root).map(\.title), ["Claude: Fix rounding", "Before Claude: Fix rounding"])
        // Long after, the same content is just the same content: it stays as it was seen.
        try history.record(change(in: "b.ts", .outside, after: "x\n"), root: root)
        XCTAssertEqual(try history.record(change(in: "b.ts", .claude, detail: "Later", at: 600, after: "x\n"), root: root), [])
        XCTAssertEqual(history.versions(of: "b.ts", root: root).map(\.kind), [.outside])
    }

    func testAChangeThatChangedNothingIsNotKept() throws {
        let history = store()
        XCTAssertEqual(try history.record(change(in: "same.ts", before: "as it was\n", after: "as it was\n"), root: root), [])
        XCTAssertTrue(history.log(root).isEmpty)
    }

    func testATurnKeepsTheFileAsItWasAtItsStartOnceThenEachEdit() throws {
        let history = store()
        try history.record(change(after: "saved\n"), root: root)
        // The turn starts at 100; its first edit at 130 knows the file as the turn's snapshot had it.
        try history.record(change(.claude, detail: "Fix", at: 130, before: "edited outside\n", beforeAt: 100, after: "edit 1\n"), root: root)
        try history.record(change(.claude, detail: "Fix", at: 160, before: "edited outside\n", beforeAt: 100, after: "edit 2\n"), root: root)
        // The turn's end has the same content as the last edit: nothing new.
        try history.record(change(.claude, detail: "Fix", at: 200, before: "edited outside\n", beforeAt: 100, after: "edit 2\n"), root: root)
        let versions = history.versions(of: "src/cart.ts", root: root)
        XCTAssertEqual(versions.map(\.title), ["Claude: Fix", "Claude: Fix", "Before Claude: Fix", "Saved"])
        XCTAssertEqual(versions[2].date, now.addingTimeInterval(100))
        XCTAssertEqual(history.content(versions[2].blob!), data("edited outside\n"))
    }

    func testABeforeThatIsAlreadyTheNewestVersionIsNotKeptAgain() throws {
        XCTAssertFalse(LocalHistory.keepsBefore(blob: nil, beforeDate: now, afterBlob: "b", latest: nil))
        XCTAssertFalse(LocalHistory.keepsBefore(blob: "a", beforeDate: now, afterBlob: "a", latest: nil))
        XCTAssertTrue(LocalHistory.keepsBefore(blob: "a", beforeDate: now, afterBlob: "b", latest: nil))
        let latest = LocalVersion(date: now.addingTimeInterval(-60), path: "a", kind: .saved, blob: "a", size: 1)
        XCTAssertFalse(LocalHistory.keepsBefore(blob: "a", beforeDate: now, afterBlob: "b", latest: latest))
        let newer = LocalVersion(date: now.addingTimeInterval(10), path: "a", kind: .claude, blob: "c", size: 1)
        XCTAssertFalse(LocalHistory.keepsBefore(blob: "x", beforeDate: now, afterBlob: "b", latest: newer))
    }

    func testADeletionIsAVersionWithNothingToPutBack() throws {
        let history = store()
        let added = try history.record(change(.claude, detail: "Tidy", before: "gone soon\n", after: nil), root: root)
        XCTAssertEqual(added.count, 2)
        XCTAssertNil(added[1].blob)
        XCTAssertEqual(added[1].caption, "deleted")
        XCTAssertFalse(added[1].canRevert)
        XCTAssertTrue(added[0].canRevert)
        XCTAssertEqual(try history.record(change(.outside, at: 1, after: nil), root: root), [])
    }

    func testTheLogIsReadBackByAnotherStore() throws {
        try store().record(change(.replace, detail: LocalHistory.replaceDetail(find: "total", with: "sum"), before: "a\n", after: "b\n"), root: root)
        let again = store()
        let versions = again.versions(of: "src/cart.ts", root: root)
        XCTAssertEqual(versions.map(\.title), ["Replace in Files: “total” → “sum”", "Before Replace in Files: “total” → “sum”"])
        XCTAssertEqual(versions.map(\.before), [false, true])
        XCTAssertEqual(versions[0].date, now)
        XCTAssertEqual(again.roots(), [root])
        // The CLI's spelling of a temporary folder is the same repo.
        try again.record(change(in: "x.ts", after: "x\n"), root: "/private/var/folders/ab/demo")
        XCTAssertEqual(LocalHistoryStore.key("/private/var/folders/ab/demo"), LocalHistoryStore.key("/var/folders/ab/demo"))
        XCTAssertEqual(again.versions(of: "x.ts", root: "/var/folders/ab/demo").count, 1)
    }

    func testAnUnknownKindFromALaterVersionStillReads() throws {
        let line = #"{"id":"abc","k":"teleport","n":3,"p":"a.ts","t":1700000000}"#
        let version = try JSONDecoder().decode(LocalVersion.self, from: data(line))
        XCTAssertEqual(version.kind, .outside)
        XCTAssertFalse(version.before)
        XCTAssertNil(version.blob)
    }

    func testOutsideChangesDuringATurnBecomeTheTurns() throws {
        let versions = [
            LocalVersion(date: now.addingTimeInterval(-500), path: "a.ts", kind: .outside, blob: "1", size: 1),
            LocalVersion(date: now.addingTimeInterval(20), path: "a.ts", kind: .outside, blob: "2", size: 1),
            LocalVersion(date: now.addingTimeInterval(30), path: "b.ts", kind: .outside, blob: "3", size: 1),
            LocalVersion(date: now.addingTimeInterval(40), path: "a.ts", kind: .saved, blob: "4", size: 1),
        ]
        let (out, changed) = LocalHistory.attributed(versions, paths: ["a.ts"], from: now, to: now.addingTimeInterval(60), kind: .claude, detail: "Fix")
        XCTAssertEqual(changed, 1)
        XCTAssertEqual(out.map(\.kind), [.outside, .claude, .outside, .saved])
        XCTAssertEqual(out[1].detail, "Fix")
        XCTAssertEqual(out[1].id, versions[1].id)

        let history = store()
        try history.record(change(.outside, at: 20, after: "during\n"), root: root)
        XCTAssertEqual(try history.attribute(root: root, paths: ["src/cart.ts"], from: now, to: now.addingTimeInterval(60), kind: .claude, detail: "Fix"), 1)
        XCTAssertEqual(store().versions(of: "src/cart.ts", root: root).map(\.title), ["Claude: Fix"])
    }

    // MARK: Pruning

    func testEachFileKeepsItsLastFiveDaysOfChanges() {
        let calendar = utc()
        let today = calendar.startOfDay(for: now).addingTimeInterval(12 * 3600)
        // A file changed on seven days, two weeks apart at the start: the five newest days stay.
        let days: [Double] = [0, 1, 3, 4, 10, 20, 21]
        var versions = days.map { LocalVersion(date: today.addingTimeInterval(-$0 * 86400), path: "a.ts", kind: .saved, blob: "\($0)", size: 1) }
        versions.append(LocalVersion(date: today.addingTimeInterval(-25 * 86400), path: "b.ts", kind: .saved, blob: "b", size: 1))
        let kept = LocalHistory.kept(versions, now: today, limits: .init(), calendar: calendar)
        XCTAssertEqual(kept.filter { $0.path == "a.ts" }.map(\.blob), ["0.0", "1.0", "3.0", "4.0", "10.0"])
        // A file left alone keeps its last days, up to the most age allowed.
        XCTAssertEqual(kept.filter { $0.path == "b.ts" }.count, 1)
        let later = LocalHistory.kept(versions, now: today.addingTimeInterval(10 * 86400), limits: .init(), calendar: calendar)
        XCTAssertTrue(later.filter { $0.path == "b.ts" }.isEmpty)
    }

    func testAFileKeepsAtMostItsNewestHundred() {
        let versions = (0..<130).map { LocalVersion(date: now.addingTimeInterval(Double($0)), path: "hot.ts", kind: .claude, blob: "\($0)", size: 1) }
        let kept = LocalHistory.kept(versions, now: now.addingTimeInterval(200), limits: .init(), calendar: utc())
        XCTAssertEqual(kept.count, 100)
        XCTAssertEqual(kept.first?.blob, "30")
        XCTAssertEqual(kept.last?.blob, "129")
    }

    func testTheBudgetDropsTheOldestVersionsAcrossRepos() {
        let a = [LocalVersion(date: now.addingTimeInterval(-300), path: "x", kind: .saved, blob: "big", size: 1),
                 LocalVersion(date: now.addingTimeInterval(-100), path: "x", kind: .saved, blob: "shared", size: 1)]
        let b = [LocalVersion(date: now.addingTimeInterval(-200), path: "y", kind: .saved, blob: "old", size: 1),
                 LocalVersion(date: now.addingTimeInterval(-50), path: "y", kind: .saved, blob: "shared", size: 1),
                 LocalVersion(date: now.addingTimeInterval(-10), path: "y", kind: .saved, blob: nil, size: 0)]
        let sizes = ["big": 600, "old": 300, "shared": 200]
        // 1,100 bytes of blobs; "shared" counts once.
        XCTAssertEqual(LocalHistory.withinBudget(["a": a, "b": b], sizes: sizes, budget: 2000)["a"], a)
        let fitted = LocalHistory.withinBudget(["a": a, "b": b], sizes: sizes, budget: 400)
        XCTAssertEqual(fitted["a"]?.map(\.blob), ["shared"])
        XCTAssertEqual(fitted["b"]?.map(\.blob), ["shared", nil])
        // A blob another version still names keeps counting until that version goes too.
        let tight = LocalHistory.withinBudget(["a": a, "b": b], sizes: sizes, budget: 100)
        XCTAssertEqual(tight["a"], [])
        XCTAssertEqual(tight["b"]?.map(\.blob), [nil])
    }

    func testPruningDropsOldVersionsAndTheBlobsNobodyNames() throws {
        let history = store()
        try history.record(change(in: "old.ts", at: -40 * 86400, after: "ancient\n"), root: root)
        try history.record(change(in: "new.ts", after: "fresh\n"), root: root)
        try history.record(change(in: "other.ts", after: "elsewhere\n"), root: "/Users/dev/other")
        XCTAssertEqual(history.usage(), LocalHistoryStore.Usage(versions: 3, blobs: 3, bytes: history.usage().bytes))
        // Blobs written in the last hour are left alone, in case another copy of the app is about to name them.
        XCTAssertEqual(history.prune(now: now).blobs, 0)
        let ancient = history.blobURL(LocalHistory.hash(data("ancient\n")))
        XCTAssertTrue(FileManager.default.fileExists(atPath: ancient.path))
        try FileManager.default.setAttributes([.modificationDate: now.addingTimeInterval(-2 * 3600)], ofItemAtPath: ancient.path)
        let result = history.prune(now: now)
        XCTAssertEqual(result.versions, 0) // the version went in the first pass
        XCTAssertEqual(result.blobs, 1)
        XCTAssertFalse(FileManager.default.fileExists(atPath: ancient.path))
        let fresh = store()
        XCTAssertEqual(fresh.versions(of: "new.ts", root: root).count, 1)
        XCTAssertTrue(fresh.versions(of: "old.ts", root: root).isEmpty)
        XCTAssertEqual(fresh.versions(of: "other.ts", root: "/Users/dev/other").count, 1)
        XCTAssertEqual(fresh.usage().versions, 2)
    }

    func testPruningKeepsAllReposWithinTheBudget() throws {
        var limits = LocalHistoryStore.Limits()
        limits.budget = 250
        let history = store(limits)
        // Three blobs of about 110 bytes each (random text hardly compresses), oldest first, in two repos.
        let texts = (0..<3).map { _ in (0..<3).map { _ in UUID().uuidString }.joined() }
        try history.record(change(in: "a.ts", at: -300, after: texts[0]), root: root)
        try history.record(change(in: "b.ts", at: -200, after: texts[1]), root: "/Users/dev/other")
        try history.record(change(in: "c.ts", at: -100, after: texts[2]), root: root)
        XCTAssertEqual(history.prune(now: now).versions, 1)
        let fresh = store(limits)
        XCTAssertTrue(fresh.versions(of: "a.ts", root: root).isEmpty)
        XCTAssertEqual(fresh.versions(of: "b.ts", root: "/Users/dev/other").count, 1)
        XCTAssertEqual(fresh.versions(of: "c.ts", root: root).count, 1)
    }

    func testARepoWithNothingLeftLosesItsFolder() throws {
        let history = store()
        try history.record(change(at: -40 * 86400, after: "ancient\n"), root: root)
        XCTAssertEqual(history.prune(now: now).versions, 1)
        XCTAssertEqual(history.roots(), [])
    }

    // MARK: Recent changes

    func testRecentChangesGroupATurnsFilesWithWhatTheyWereBefore() throws {
        let history = store()
        try history.record(change(in: "README.md", at: -3600, before: "readme 0\n", after: "readme 1\n"), root: root)
        try history.record(change(in: "src/cart.ts", .claude, detail: "Fix rounding", at: 10, before: "cart 0\n", beforeAt: 0, after: "cart 1\n"), root: root)
        try history.record(change(in: "src/api.ts", .claude, detail: "Fix rounding", at: 20, before: "api 0\n", beforeAt: 0, after: "api 1\n"), root: root)
        try history.record(change(in: "src/cart.ts", .claude, detail: "Fix rounding", at: 30, before: "cart 0\n", beforeAt: 0, after: "cart 2\n"), root: root)
        let groups = LocalHistory.recent(history.log(root))
        XCTAssertEqual(groups.map(\.title), ["Claude: Fix rounding", "Saved"])
        let turn = groups[0]
        XCTAssertEqual(turn.files.map(\.version.path), ["src/cart.ts", "src/api.ts"])
        // The cart's change is from before the turn to its last edit, not just the last step.
        XCTAssertEqual(history.content(turn.files[0].version.blob!), data("cart 2\n"))
        XCTAssertEqual(history.content(turn.files[0].previous!.blob!), data("cart 0\n"))
        XCTAssertEqual(turn.started, now.addingTimeInterval(10))
        XCTAssertEqual(turn.date, now.addingTimeInterval(30))
        XCTAssertEqual(history.content(groups[1].files[0].previous!.blob!), data("readme 0\n"))
    }

    func testRecentChangesSplitOnAnotherKindOrALongGap() {
        func v(_ seconds: Double, _ kind: LocalVersion.Kind, _ detail: String? = nil) -> LocalVersion {
            LocalVersion(date: now.addingTimeInterval(seconds), path: "a.ts", kind: kind, detail: detail, blob: "\(seconds)", size: 1)
        }
        let versions = [v(0, .saved), v(60, .saved), v(4000, .saved), v(4100, .claude, "A"), v(4200, .claude, "B"), v(4300, .claude, "B")]
        let groups = LocalHistory.recent(versions)
        XCTAssertEqual(groups.map(\.title), ["Claude: B", "Claude: A", "Saved", "Saved"])
        XCTAssertEqual(groups.map(\.files.count), [1, 1, 1, 1])
        XCTAssertEqual(groups[0].files[0].previous?.detail, "A")
        XCTAssertEqual(LocalHistory.recent(versions, limit: 2).count, 2)
        XCTAssertNil(groups[3].files[0].previous)
    }

    // MARK: The History tool window

    func testLocalVersionsGoBetweenTheCommitsByTime() {
        func commit(_ hash: String, _ seconds: Double) -> FileLog.Revision {
            FileLog.Revision(hash: hash, author: "Aiko", date: now.addingTimeInterval(seconds), subject: hash, path: "a.ts", oldPath: nil, change: "M")
        }
        func local(_ seconds: Double) -> LocalVersion {
            LocalVersion(date: now.addingTimeInterval(seconds), path: "a.ts", kind: .saved, blob: "\(seconds)", size: 1)
        }
        let timeline = LocalHistory.timeline(local: [local(50), local(-10), local(-500)], commits: [commit("c2", 0), commit("c1", -100)])
        let words = timeline.map { entry -> String in
            switch entry {
            case .local(let v): return "L\(Int(v.date.timeIntervalSince(now)))"
            case .commit(let c): return c.hash
            }
        }
        XCTAssertEqual(words, ["L50", "c2", "L-10", "c1", "L-500"])
        XCTAssertEqual(LocalHistory.timeline(local: [], commits: [commit("c", 0)]).count, 1)
    }

    func testWordsForEachKind() {
        func v(_ kind: LocalVersion.Kind, _ detail: String? = nil, before: Bool = false) -> LocalVersion {
            LocalVersion(date: now, path: "a.ts", kind: kind, detail: detail, blob: "x", size: 1, before: before)
        }
        XCTAssertEqual(v(.saved).title, "Saved")
        XCTAssertEqual(v(.claude, "Fix cart").title, "Claude: Fix cart")
        XCTAssertEqual(v(.claude, "Fix cart", before: true).title, "Before Claude: Fix cart")
        XCTAssertEqual(v(.outside).title, "Changed outside initd")
        XCTAssertEqual(v(.revert, "Reverted a hunk").title, "Reverted a hunk")
        XCTAssertEqual(v(.revert).title, "Reverted")
        XCTAssertEqual([v(.saved), v(.claude), v(.outside), v(.replace), v(.revert)].map(\.who), ["You", "Claude", "Outside", "You", "You"])
        XCTAssertEqual(LocalHistory.replaceDetail(find: String(repeating: "a", count: 40), with: "b\nc"), "“\(String(repeating: "a", count: 29))…” → “b⏎c”")
    }

    func testClockSaysTheDayOnlyWhenNotToday() {
        let calendar = utc()
        let noon = calendar.startOfDay(for: now).addingTimeInterval(12 * 3600 + 2 * 60)
        XCTAssertEqual(LocalHistory.clock(noon, now: noon.addingTimeInterval(3600), calendar: calendar), "12:02")
        let version = LocalVersion(date: noon, path: "a", kind: .saved, blob: "x", size: 1)
        XCTAssertEqual(LocalHistory.revertDetail(to: version, now: noon.addingTimeInterval(86400), calendar: calendar).hasPrefix("Reverted to the version from "), true)
        XCTAssertTrue(LocalHistory.clock(noon, now: noon.addingTimeInterval(86400), calendar: calendar).hasSuffix(" 12:02"))
    }

    // MARK: Reverting into a tab

    func testARevertIntoATabIsOneEditOfJustWhatDiffers() {
        let old = "// head\nlet a = 1\nlet b = 2\n// tail\n"
        let new = "// head\nlet a = 10\n// tail\n"
        let edit = LocalHistory.edit(from: old, to: new)
        XCTAssertEqual(edit?.applied(to: old), new)
        XCTAssertEqual(edit?.range.location, ("// head\nlet a = 1" as NSString).length)
        XCTAssertNil(LocalHistory.edit(from: new, to: new))
        XCTAssertEqual(LocalHistory.edit(from: "", to: "all new\n")?.applied(to: ""), "all new\n")
        XCTAssertEqual(LocalHistory.edit(from: "gone\n", to: "")?.applied(to: "gone\n"), "")
        // Text that only grows or shrinks at one end, and characters made of two UTF-16 units, come out whole.
        XCTAssertEqual(LocalHistory.edit(from: "abc", to: "abcabc")?.applied(to: "abc"), "abcabc")
        let emoji = "x 👍🏽 y"
        let other = "x 👍🏿 y"
        XCTAssertEqual(LocalHistory.edit(from: emoji, to: other)?.applied(to: emoji), other)
        XCTAssertEqual(LocalHistory.edit(from: "a\r\nb", to: "a\nb")?.applied(to: "a\r\nb"), "a\nb")
    }

    // MARK: Git and diffs

    func testCatFileBatchIsReadByteForByte() {
        var output = Data("aaa blob 7\nline 1\n\nbbb:src/x missing\nccc blob 3\n".utf8)
        output.append(contentsOf: [0, 10, 255])
        output.append(contentsOf: Data("\nddd tree 4\nxxxx\n".utf8))
        let found = LocalHistory.batch(output, count: 5)
        XCTAssertEqual(found.count, 5)
        XCTAssertEqual(found[0], data("line 1\n"))
        XCTAssertNil(found[1])
        XCTAssertEqual(found[2], Data([0, 10, 255]))
        XCTAssertNil(found[3]) // a tree is not a file
        XCTAssertNil(found[4]) // never answered
    }

    func testALocalDiffComparesTheWrittenOutVersions() throws {
        let current = DiffSubject(.local(from: "abc", to: nil, title: "Saved, 14:02"), file: "src/cart.ts")
        XCTAssertEqual(current.arguments, ["diff", "--no-color", DiffSubject.wholeFile, "--no-index", "--", LocalHistory.checkoutPath("abc"), "src/cart.ts"])
        XCTAssertEqual(LocalHistory.checkoutPath(""), "/dev/null")
        XCTAssertTrue(LocalHistory.checkoutPath("abc").hasSuffix("/abc"))
        XCTAssertEqual(current.label, "local…now")
        XCTAssertFalse(current.followsDisk)
        XCTAssertTrue(current.succeeded(1))
        XCTAssertFalse(current.succeeded(128))
        XCTAssertFalse(DiffSubject(.workingTree, file: "a").succeeded(1))
        XCTAssertEqual(current.empty, "The file is the same now as in that version.")

        let change = DiffSubject(.local(from: "", to: "def", title: "Claude: Fix"), file: "src/cart.ts")
        XCTAssertEqual(Array(change.arguments.suffix(2)), ["/dev/null", LocalHistory.checkoutPath("def")])
        XCTAssertEqual(change.detail, "local change “Claude: Fix”")
        let decoded = try JSONDecoder().decode(DiffSubject.self, from: JSONEncoder().encode(change))
        XCTAssertEqual(decoded, change)
    }
}
