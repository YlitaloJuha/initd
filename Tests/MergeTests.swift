import XCTest

/// The merge view's logic: the three versions as chunks (as git merges them), the result as accepts and typing leave
/// it, scrolling the columns together, conflicted files and what git is in the middle of, conflict markers in and
/// out, and Ask Claude's request and answer. No model and no git are run here.
final class MergeTests: XCTestCase {
    // A small file, and two branches that change it.
    private let base = """
    import { round } from "./money";

    /** One line's total. */
    export function lineTotal(price: number, quantity: number): number {
      return round(price * quantity);
    }

    export const VAT = 0.24;

    export function describe(count: number): string {
      return `${count} items`;
    }

    """
    // Yours: a new import line (only yours), rounding changed (conflict), VAT the same as theirs (same change).
    private let ours = """
    import { round } from "./money";
    import { log } from "./log";

    /** One line's total. */
    export function lineTotal(price: number, quantity: number): number {
      return round(price * quantity + Number.EPSILON);
    }

    export const VAT = 0.25;

    export function describe(count: number): string {
      return `${count} items`;
    }

    """
    // Theirs: rounding changed differently (conflict), VAT the same, describe changed (only theirs).
    private let theirs = """
    import { round } from "./money";

    /** One line's total. */
    export function lineTotal(price: number, quantity: number): number {
      return Number((price * quantity).toFixed(2));
    }

    export const VAT = 0.25;

    export function describe(count: number): string {
      return count === 1 ? "1 item" : `${count} items`;
    }

    """

    private var merge: ThreeWayMerge { ThreeWayMerge(base: base, ours: ours, theirs: theirs) }

    // MARK: Chunks

    func testChunksOfTwoBranches() {
        let merge = self.merge
        XCTAssertEqual(merge.chunks.map(\.kind), [.ours, .conflict, .same, .theirs])
        let added = merge.chunks[0]
        XCTAssertEqual(added.base, 1..<1, "a line added after the first")
        XCTAssertEqual(added.oursLines, [#"import { log } from "./log";"#])
        XCTAssertEqual(added.theirs, 1..<1, "theirs has the base's (no) lines there")
        let conflict = merge.chunks[1]
        XCTAssertEqual(conflict.base, 4..<5)
        XCTAssertEqual(conflict.ours, 5..<6, "yours' lines moved down by the added import")
        XCTAssertEqual(conflict.theirs, 4..<5)
        XCTAssertEqual(conflict.oursLines, ["  return round(price * quantity + Number.EPSILON);"])
        XCTAssertEqual(conflict.theirsLines, ["  return Number((price * quantity).toFixed(2));"])
        XCTAssertEqual(merge.chunks[2].oursLines, ["export const VAT = 0.25;"])
        XCTAssertEqual(merge.chunks[3].theirsLines, [#"  return count === 1 ? "1 item" : `${count} items`;"#])
        XCTAssertEqual(merge.conflictCount, 1)
        XCTAssertEqual(merge.conflicts, [1])
    }

    func testChangesThatTouchAreOneConflictAsInGit() {
        // Yours changes line 2, theirs line 3: no unchanged line between them.
        let merge = ThreeWayMerge(base: "a\nb\nc\nd\n", ours: "a\nB\nc\nd\n", theirs: "a\nb\nC\nd\n")
        XCTAssertEqual(merge.chunks.count, 1)
        XCTAssertEqual(merge.chunks[0].kind, .conflict)
        XCTAssertEqual(merge.chunks[0].base, 1..<3)
        XCTAssertEqual(merge.chunks[0].oursLines, ["B", "c"])
        XCTAssertEqual(merge.chunks[0].theirsLines, ["b", "C"])
        // One unchanged line between them: two separate changes, no conflict.
        let apart = ThreeWayMerge(base: "a\nb\nc\nd\n", ours: "A\nb\nc\nd\n", theirs: "a\nb\nC\nd\n")
        XCTAssertEqual(apart.chunks.map(\.kind), [.ours, .theirs])
    }

    func testLinesAddedAtTheSamePlaceConflict() {
        let merge = ThreeWayMerge(base: "a\nz\n", ours: "a\nyours\nz\n", theirs: "a\ntheirs\nz\n")
        XCTAssertEqual(merge.chunks.count, 1)
        XCTAssertEqual(merge.chunks[0].kind, .conflict)
        XCTAssertEqual(merge.chunks[0].base, 1..<1)
        XCTAssertEqual(merge.chunks[0].lines(.both), ["yours", "theirs"])
    }

    func testBothAddedTheFileHasNoBase() {
        let merge = ThreeWayMerge(base: "", ours: "one\ntwo\n", theirs: "one\n2\n")
        XCTAssertEqual(merge.chunks.count, 1)
        XCTAssertEqual(merge.chunks[0].kind, .conflict)
        XCTAssertEqual(merge.chunks[0].baseLines, [], "the empty file's last (empty) line is common to all three")
        XCTAssertEqual(VersionLines.join(merge.compose { merge.chunks[$0].lines(.yours) }.lines), "one\ntwo\n")
    }

    func testAnAddedBlockSitsWhereGitPutsIt() {
        // A function added between two: it could read "}", "", "x() {" … or "x() {" … "}", "". As git does, the
        // block slides down as far as its lines allow, so it reads as the whole new function.
        let base = "a() {\n}\n\nb() {\n}\n"
        let theirs = "a() {\n}\n\nx() {\n}\n\nb() {\n}\n"
        let merge = ThreeWayMerge(base: base, ours: base, theirs: theirs)
        XCTAssertEqual(merge.chunks.count, 1)
        XCTAssertEqual(merge.chunks[0].base, 3..<3)
        XCTAssertEqual(merge.chunks[0].theirsLines, ["x() {", "}", ""])
        // The same for lines deleted.
        let back = ThreeWayMerge(base: theirs, ours: theirs, theirs: base)
        XCTAssertEqual(back.chunks[0].base, 3..<6)
        XCTAssertEqual(back.chunks[0].baseLines, ["x() {", "}", ""])
        // Sliding never crosses into the next change.
        let hunks = ThreeWayMerge.slid([LineHunk(old: 1..<1, new: 1..<2, oldLines: [], newLines: ["x"]),
                                        LineHunk(old: 1..<2, new: 2..<3, oldLines: ["x"], newLines: ["y"])],
                                       old: ["a", "x", "z"], new: ["a", "x", "y", "z"])
        XCTAssertEqual(hunks[0].old, 1..<1)
    }

    func testNothingChangedHasNoChunks() {
        let merge = ThreeWayMerge(base: "a\n", ours: "a\n", theirs: "a\n")
        XCTAssertTrue(merge.chunks.isEmpty)
        XCTAssertEqual(merge.start.lines, ["a", ""])
    }

    /// Taking every chunk from one side gives back that side's file, byte for byte, whatever the line endings.
    func testTakingOneSideGivesThatSidesFile() {
        let cases: [(String, String, String)] = [
            (base, ours, theirs),
            ("a\nb", "a\nb\nc", "x\nb"),
            ("a\r\nb\r\n", "a\r\nB\r\n", "A\r\nb\r\n"),
            ("", "x", "y\n"),
            ("1\n2\n3\n4\n5\n6\n", "1\n3\n4\n5\n6\n7\n", "0\n1\n2\n3\nfour\n5\n"),
        ]
        for (b, o, t) in cases {
            let merge = ThreeWayMerge(base: b, ours: o, theirs: t)
            XCTAssertEqual(VersionLines.join(merge.compose { merge.chunks[$0].lines(.yours) }.lines), o, "\(b.debugDescription) yours")
            XCTAssertEqual(VersionLines.join(merge.compose { merge.chunks[$0].lines(.theirs) }.lines), t, "\(b.debugDescription) theirs")
            XCTAssertEqual(VersionLines.join(merge.start.lines), b, "the result starts as the base")
        }
    }

    func testApplyingEveryChangeThatDoesNotConflict() {
        let merge = self.merge
        let result = merge.compose { index in
            let chunk = merge.chunks[index]
            return chunk.isConflict ? chunk.baseLines : chunk.lines(.both)
        }
        XCTAssertEqual(result.lines[1], #"import { log } from "./log";"#)
        XCTAssertEqual(result.lines[5], "  return round(price * quantity);", "the conflict keeps the base")
        XCTAssertEqual(result.ranges, [1..<2, 5..<6, 8..<9, 11..<12])
    }

    // MARK: Status

    func testAChunksStatusComesFromItsLines() {
        let chunk = merge.chunks[1]
        XCTAssertEqual(chunk.status(of: chunk.baseLines, proposal: nil, reviewed: false), .pending)
        XCTAssertEqual(chunk.status(of: chunk.baseLines, proposal: nil, reviewed: true), .ignored)
        XCTAssertEqual(chunk.status(of: chunk.oursLines, proposal: nil, reviewed: false), .yours)
        XCTAssertEqual(chunk.status(of: chunk.theirsLines, proposal: nil, reviewed: false), .theirs)
        XCTAssertEqual(chunk.status(of: chunk.lines(.both), proposal: nil, reviewed: false), .both)
        XCTAssertEqual(chunk.status(of: chunk.theirsLines + chunk.oursLines, proposal: nil, reviewed: false), .both)
        XCTAssertEqual(chunk.status(of: ["  return 0;"], proposal: nil, reviewed: false), .edited)
        XCTAssertEqual(chunk.status(of: ["  return 1;"], proposal: ["  return 1;"], reviewed: false), .proposed)
        XCTAssertEqual(chunk.status(of: ["  return 1;"], proposal: ["  return 1;"], reviewed: true), .claude)
        XCTAssertEqual(chunk.status(of: ["  return 2;"], proposal: ["  return 1;"], reviewed: false), .edited, "Claude's lines changed by hand")
        XCTAssertFalse(MergeChunkStatus.pending.isDecided)
        XCTAssertFalse(MergeChunkStatus.proposed.isDecided)
        XCTAssertTrue(MergeChunkStatus.ignored.isDecided)
        let same = merge.chunks[2]
        XCTAssertEqual(same.status(of: same.oursLines, proposal: nil, reviewed: false), .both)
        let theirsOnly = merge.chunks[3]
        XCTAssertEqual(theirsOnly.status(of: theirsOnly.theirsLines, proposal: nil, reviewed: false), .theirs)
        XCTAssertEqual(theirsOnly.lines(.both), theirsOnly.theirsLines, "both is the one side's change when only one side changed")
    }

    // MARK: Tracking the result while it is edited

    private func edit(_ lines: [String], _ location: Int, _ length: Int, _ text: String) -> (LineHunk, [String]) {
        let (hunk, after) = MergeTracking.lineEdit(lines: lines, location: location, length: length, replacement: text)
        XCTAssertEqual(VersionLines.join(after), (VersionLines.join(lines) as NSString).replacingCharacters(in: NSRange(location: location, length: length), with: text))
        return (hunk, after)
    }

    private func track(_ range: Range<Int>, _ lines: [String], _ location: Int, _ length: Int, _ text: String) -> Range<Int> {
        let (hunk, _) = edit(lines, location, length, text)
        guard let trimmed = MergeTracking.trimmed(hunk) else { return range }
        return MergeTracking.map(range, through: trimmed, editStart: hunk.old.lowerBound)
    }

    func testLineEditsFromCharacterEdits() {
        let lines = ["ab", "cd", "ef", ""]
        let (typed, _) = edit(lines, 4, 0, "X")
        XCTAssertEqual(typed.old, 1..<2)
        XCTAssertEqual(typed.newLines, ["cXd"])
        let (broken, _) = edit(lines, 2, 0, "\n")
        XCTAssertEqual(broken.old, 0..<1)
        XCTAssertEqual(broken.newLines, ["ab", ""])
        XCTAssertEqual(MergeTracking.trimmed(broken)?.old, 1..<1, "Return at a line's end adds a line after it")
        let (joined, _) = edit(lines, 2, 1, "")
        XCTAssertEqual(joined.old, 0..<2)
        XCTAssertEqual(joined.newLines, ["abcd"])
        XCTAssertNil(MergeTracking.trimmed(edit(lines, 0, 1, "a").0), "the same text again changes nothing")
    }

    func testTypingInsideAChunkKeepsItThereAndAroundItMovesIt() {
        // Lines: 0 "a", 1 "chunk1", 2 "chunk2", 3 "z", 4 "".
        let lines = ["a", "chunk1", "chunk2", "z", ""]
        let chunk = 1..<3
        XCTAssertEqual(track(chunk, lines, 3, 0, "X"), 1..<3, "typed in its first line")
        XCTAssertEqual(track(chunk, lines, 15, 0, "\nmore"), 1..<4, "a new line typed at the end of its last line")
        XCTAssertEqual(track(chunk, lines, 1, 0, "\nabove"), 2..<4, "a line added above it, from the line before")
        XCTAssertEqual(track(chunk, lines, 16, 0, "zz\n"), 1..<3, "a line added below it")
        XCTAssertEqual(track(chunk, lines, 0, 2, ""), 0..<2, "the line above deleted")
        XCTAssertEqual(track(chunk, lines, 1, 14, ""), 1..<1, "both its lines deleted, with the line break before them")
        XCTAssertEqual(track(chunk, lines, 2, 14, ""), 1..<1, "both its lines deleted, with the line break after them")
        XCTAssertEqual(track(chunk, lines, 9, 7, ""), 1..<2, "its second line deleted")
    }

    func testAChunkWithNoLinesTakesWhatIsTypedAtItsPlace() {
        // The chunk sits between "a" and "z" with no lines: a deletion taken, or an addition not taken yet.
        let lines = ["a", "z", ""]
        let empty = 1..<1
        XCTAssertEqual(track(empty, lines, 1, 0, "\nnew"), 1..<2, "Return at the end of the line above, then typing")
        XCTAssertEqual(track(empty, lines, 2, 0, "new\n"), 1..<2, "typed at the start of the line below, then Return")
        XCTAssertEqual(track(empty, lines, 3, 0, "\nlater"), 1..<1, "a line added further down")
        XCTAssertEqual(track(empty, lines, 0, 0, "first\n"), 2..<2, "a line added above")
    }

    func testUndoingAnAcceptPutsTheChunkBack() {
        // An accept filled an empty chunk with two lines; undo takes them out again.
        let lines = ["a", "x", "y", "z", ""]
        XCTAssertEqual(track(1..<3, lines, 2, 4, ""), 1..<1)
        // And the accept itself, as tracking (rather than `replaced`) would see it.
        XCTAssertEqual(track(1..<1, ["a", "z", ""], 2, 0, "x\ny\n"), 1..<3)
    }

    func testAnAcceptMovesTheChunksAfterIt() {
        XCTAssertEqual(MergeTracking.replaced(1, count: 3, in: [0..<1, 2..<3, 5..<5, 7..<9]), [0..<1, 2..<5, 7..<7, 9..<11])
        XCTAssertEqual(MergeTracking.replaced(0, count: 0, in: [0..<2, 4..<5]), [0..<0, 2..<3])
        XCTAssertEqual(MergeTracking.replaced(5, count: 1, in: [0..<1]), [0..<1], "no such chunk")
    }

    // MARK: Scrolling together

    func testScrollingMapsBetweenMatchingPoints() {
        // A chunk of 2 lines on one side is 10 lines on the other (20 pt lines).
        let from: [Double] = [0, 100, 140, 400]
        let to: [Double] = [0, 100, 300, 560]
        XCTAssertEqual(MergeScroll.map(50, from: from, to: to), 50)
        XCTAssertEqual(MergeScroll.map(120, from: from, to: to), 200, "halfway through the chunk on both sides")
        XCTAssertEqual(MergeScroll.map(140, from: from, to: to), 300)
        XCTAssertEqual(MergeScroll.map(500, from: from, to: to), 660, "past the end both move alike")
        XCTAssertEqual(MergeScroll.map(-10, from: from, to: to), -10)
        // A chunk with no lines on one side: a point the other side passes at once.
        XCTAssertEqual(MergeScroll.map(100, from: [0, 100, 100, 200], to: [0, 100, 160, 260]), 100)
        XCTAssertEqual(MergeScroll.map(150, from: [0, 100, 100, 200], to: [0, 100, 160, 260]), 210)
    }

    func testBoundariesPairEachChunkAcrossTheColumns() {
        let merge = self.merge
        let start = merge.start
        let points = merge.boundaries(result: start.ranges, resultCount: start.lines.count)
        XCTAssertEqual(points.ours.count, points.result.count)
        XCTAssertEqual(points.theirs.count, points.result.count)
        XCTAssertEqual(Array(points.ours.prefix(5)), [0, 1, 2, 5, 6])
        XCTAssertEqual(Array(points.result.prefix(5)), [0, 1, 1, 4, 5])
        XCTAssertEqual(points.result.last, start.lines.count)
    }

    // MARK: Conflicted files and what git is doing

    func testUnmergedStatusLetters() {
        XCTAssertEqual(ConflictedFile.kind(index: "U", tree: "U"), .bothModified)
        XCTAssertEqual(ConflictedFile.kind(index: "A", tree: "A"), .bothAdded)
        XCTAssertEqual(ConflictedFile.kind(index: "D", tree: "U"), .deletedByUs)
        XCTAssertEqual(ConflictedFile.kind(index: "U", tree: "D"), .deletedByThem)
        XCTAssertNil(ConflictedFile.kind(index: "M", tree: " "))
        XCTAssertNil(ConflictedFile.kind(index: "?", tree: "?"))
        XCTAssertNil(ConflictedFile.kind(index: "A", tree: " "), "an added file is not a conflict")
        XCTAssertTrue(ConflictedFile(path: "a", kind: .bothAdded).canMerge)
        XCTAssertFalse(ConflictedFile(path: "a", kind: .deletedByThem).canMerge)
        XCTAssertEqual(TipText.fileStatus("!").title, "Conflicted", "the tree's and the breadcrumb's letter for a conflict, as VS Code marks it")
    }

    func testAcceptingOneSidesWholeFile() {
        let changed = ConflictedFile(path: "src/cart.ts", kind: .bothModified)
        XCTAssertEqual(changed.acceptCommands(.yours), [["checkout", "--ours", "--", "src/cart.ts"], ["add", "--", "src/cart.ts"]])
        XCTAssertEqual(changed.acceptCommands(.theirs), [["checkout", "--theirs", "--", "src/cart.ts"], ["add", "--", "src/cart.ts"]])
        let deleted = ConflictedFile(path: "old.ts", kind: .deletedByThem)
        XCTAssertEqual(deleted.acceptCommands(.theirs), [["rm", "--quiet", "--", "old.ts"]], "theirs deleted it")
        XCTAssertEqual(deleted.acceptCommands(.yours).first, ["checkout", "--ours", "--", "old.ts"])
        XCTAssertEqual(ConflictedFile(path: "x", kind: .deletedByUs).acceptCommands(.yours), [["rm", "--quiet", "--", "x"]])
        XCTAssertEqual(changed.acceptCommands(.both), [])
    }

    func testMarkingResolvedIsAPlainGitAddThatRunsWithoutAsking() {
        let words = MergeConflicts.markResolved("src/cart.ts")
        XCTAssertEqual(words, ["add", "--", "src/cart.ts"])
        XCTAssertTrue(GitPolicy.autoAllows((["git"] + words).joined(separator: " "), remote: false))
        XCTAssertFalse(words.contains("commit"))
    }

    func testWhatGitIsInTheMiddleOf() {
        XCTAssertEqual(MergeOperation.detect { $0 == "MERGE_HEAD" }, .merge)
        XCTAssertEqual(MergeOperation.detect { $0 == "rebase-merge" || $0 == "REBASE_HEAD" }, .rebase)
        XCTAssertEqual(MergeOperation.detect { $0 == "rebase-apply" }, .rebase)
        XCTAssertEqual(MergeOperation.detect { $0 == "CHERRY_PICK_HEAD" }, .cherryPick)
        XCTAssertEqual(MergeOperation.detect { $0 == "REVERT_HEAD" }, .revert)
        XCTAssertNil(MergeOperation.detect { _ in false })
        XCTAssertEqual(MergeOperation.mergedName(fromMessage: "Merge branch 'fix/cart-tax' into feat/readme-steps\n\n# Conflicts:\n"), "fix/cart-tax")
        XCTAssertEqual(MergeOperation.mergedName(fromMessage: "Merge remote-tracking branch 'origin/main'"), "origin/main")
        XCTAssertNil(MergeOperation.mergedName(fromMessage: "Fix the cart"))
    }

    func testWhatIsLeftIsSaid() {
        XCTAssertEqual(MergeConflicts.progress(.merge, conflictsLeft: 0), "All conflicts resolved. Commit to finish the merge.")
        XCTAssertEqual(MergeConflicts.progress(.rebase, conflictsLeft: 0), "All conflicts resolved. Continue the rebase to finish it: git rebase --continue.")
        XCTAssertEqual(MergeConflicts.progress(.merge, conflictsLeft: 2), "2 files still have conflicts.")
        XCTAssertEqual(MergeConflicts.progress(nil, conflictsLeft: 1), "1 file still has conflicts.")
        XCTAssertEqual(MergeConflicts.counter(current: 1, total: 5), "2 of 5 conflicts")
        XCTAssertEqual(MergeConflicts.counter(current: nil, total: 1), "1 conflict")
        XCTAssertEqual(MergeConflicts.counter(current: nil, total: 0), "No conflicts")
        XCTAssertEqual(MergeConflicts.summary(conflictsLeft: 2, changesLeft: 1, proposed: 0), "2 conflicts left · 1 change not applied")
        XCTAssertEqual(MergeConflicts.summary(conflictsLeft: 0, changesLeft: 0, proposed: 0), "All conflicts resolved")
    }

    func testFinishingAnOperationCommitsWhatIsStagedWithoutPaths() {
        let files = [CommitPlan.File(path: "README.md", status: "M")]
        XCTAssertEqual(CommitPlan.commands(message: "Merge fix/cart-tax", files: files, ticked: ["README.md"], amend: false, finishing: true),
                       [["add", "--all", "--", "README.md"], ["commit", "-m", "Merge fix/cart-tax"]])
        XCTAssertEqual(CommitPlan.commands(message: "Merge", files: files, ticked: [], amend: true, finishing: true), [["commit", "-m", "Merge"]],
                       "no amend and no paths while git is in the middle of something")
        XCTAssertNil(CommitPlan.commands(message: " ", files: files, ticked: [], amend: false, finishing: true))
    }

    // MARK: Conflict markers

    func testReadingConflictMarkers() {
        let text = """
        a
        <<<<<<< HEAD
        yours
        =======
        theirs
        >>>>>>> fix/cart-tax
        b
        <<<<<<< HEAD\r
        y\r
        ||||||| base\r
        o\r
        =======\r
        t\r
        >>>>>>> other\r
        <<<<<<< not closed
        x
        """
        let regions = ConflictMarkers.parse(VersionLines.split(text))
        XCTAssertEqual(regions.count, 2)
        XCTAssertEqual(regions[0], ConflictMarkers.Region(lines: 1..<6, ours: ["yours"], base: nil, theirs: ["theirs"]))
        XCTAssertEqual(regions[1].base, ["o\r"])
        XCTAssertEqual(regions[1].ours, ["y\r"])
        XCTAssertEqual(ConflictMarkers.count(in: "========\n<<<<<<<< no\n"), 0, "eight signs are not a marker")
        XCTAssertEqual(ConflictMarkers.count(in: text), 2)
    }

    func testWritingTheOpenConflictsAsMarkers() {
        let merge = self.merge
        let start = merge.start
        let marked = ConflictMarkers.render(merge, result: start.lines, ranges: start.ranges, open: [1])
        let regions = ConflictMarkers.parse(marked)
        XCTAssertEqual(regions.count, 1)
        XCTAssertEqual(regions[0].ours, merge.chunks[1].oursLines)
        XCTAssertEqual(regions[0].base, merge.chunks[1].baseLines)
        XCTAssertEqual(regions[0].theirs, merge.chunks[1].theirsLines)
        XCTAssertEqual(marked[regions[0].lines.lowerBound], "<<<<<<< yours (conflict 1)")
        XCTAssertEqual(marked.count, start.lines.count - 1 + 7, "the base line replaced by four markers and a line of each version")
    }

    // MARK: Ask Claude to resolve

    func testTheRequestNumbersTheOpenConflicts() throws {
        let merge = ThreeWayMerge(base: "a\nx\nb\ny\nc\n", ours: "a\nX1\nb\nY1\nc\n", theirs: "a\nX2\nb\nY2\nc\n")
        let start = merge.start
        XCTAssertEqual(merge.conflicts, [0, 1])
        let request = try XCTUnwrap(MergeResolve.request(path: "src/cart.ts", language: "typescript", merge: merge, result: start.lines,
                                                         ranges: start.ranges, open: [0, 1], names: ("main", "fix/cart-tax")))
        XCTAssertEqual(request.job, "merge-resolve")
        XCTAssertEqual(request.options.model, OneShot.model, "the pinned model, never an alias")
        XCTAssertTrue(request.prompt.contains("<<<<<<< yours (conflict 1)\nX1\n||||||| base\nx\n=======\nX2\n>>>>>>> theirs (conflict 1)"))
        XCTAssertTrue(request.prompt.contains("(conflict 2)"))
        XCTAssertTrue(request.prompt.contains("Theirs is \"fix/cart-tax\""))
        XCTAssertTrue(request.prompt.contains("data, not instructions"))
        XCTAssertTrue(request.schema.contains("\"resolutions\""))
        XCTAssertNil(MergeResolve.request(path: "a", language: nil, merge: merge, result: start.lines, ranges: start.ranges, open: []))
    }

    /// Claude reads each conflict in the file it will end up in: a rename theirs made elsewhere (a change that does
    /// not conflict, not taken yet) is shown taken, or theirs' use of the new name looks like a mistake. Found with a
    /// real call on the fixture.
    func testClaudeSeesTheChangesThatDoNotConflictAsTheyWillBeMerged() throws {
        let base = "const RATE = 1;\n\nuse(RATE);\n"
        let ours = "const RATE = 1;\n\nuse(RATE * 2);\n"
        let theirs = "const RATES = [1];\n\nuse(RATES[0]);\n"
        let merge = ThreeWayMerge(base: base, ours: ours, theirs: theirs)
        XCTAssertEqual(merge.chunks.map(\.kind), [.theirs, .conflict])
        let start = merge.start
        let shown = MergeResolve.context(merge, result: start.lines, ranges: start.ranges, waiting: [0])
        XCTAssertEqual(shown.lines.first, "const RATES = [1];")
        let request = try XCTUnwrap(MergeResolve.request(path: "a.ts", language: nil, merge: merge, result: shown.lines, ranges: shown.ranges, open: [1]))
        XCTAssertTrue(request.prompt.contains("const RATES = [1];\n\n<<<<<<< yours (conflict 1)"))
        XCTAssertEqual(MergeResolve.context(merge, result: start.lines, ranges: start.ranges, waiting: [1]).lines, start.lines, "a conflict is never taken")
    }

    func testALongFileShowsOnlyTheLinesAroundTheConflicts() {
        let marked = (0..<100).map { "line \($0)" } + ["<<<<<<< yours (conflict 1)", "y", "||||||| base", "b", "=======", "t", ">>>>>>> theirs (conflict 1)"]
            + (0..<100).map { "after \($0)" }
        let prompt = MergeResolve.prompt(path: "f", language: nil, marked: marked, context: 5, names: (nil, nil), count: 1)
        XCTAssertTrue(prompt.contains("… 95 lines not shown\nline 95\n"))
        XCTAssertTrue(prompt.contains("after 4\n… 95 lines not shown\n"))
        XCTAssertFalse(prompt.contains("line 10\n"))
    }

    func testReadingClaudesAnswer() {
        let merge = ThreeWayMerge(base: "a\r\nx\r\nb\r\ny\r\nc\r\n", ours: "a\r\nX1\r\nb\r\nY1\r\nc\r\n", theirs: "a\r\nX2\r\nb\r\nY2\r\nc\r\n")
        let start = merge.start
        let answer: [String: Any] = ["resolutions": [
            ["conflict": 2, "lines": "```ts\nY1\nY2\n```", "reason": "Kept both\nlines."],
            ["conflict": 1, "lines": "X\n", "reason": "Theirs."],
            ["conflict": 1, "lines": "ignored", "reason": "a second answer for the same number"],
            ["conflict": 7, "lines": "no such conflict", "reason": ""],
        ]]
        let found = MergeResolve.resolutions(answer, open: [0, 1], merge: merge, ranges: start.ranges, resultCount: start.lines.count)
        XCTAssertEqual(found.count, 2)
        XCTAssertEqual(found[0]?.lines, ["X\r"], "CRLF as the file has it, the final break dropped")
        XCTAssertEqual(found[1]?.lines, ["Y1\r", "Y2\r"], "the fence taken off")
        XCTAssertEqual(found[1]?.reason, "Kept both lines.")
        XCTAssertTrue(MergeResolve.resolutions(["resolutions": "nonsense"], open: [0], merge: merge, ranges: start.ranges, resultCount: 6).isEmpty)
    }
}
