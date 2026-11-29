import XCTest

/// The editor's unified diff: the whole file with both numbers, changes classified, long unchanged runs folded
/// around them and opened on request, gaps git left out, and moving between changes.
final class DiffLayoutTests: XCTestCase {
    /// A diff of a 20-line file where line 10 changed and a line was added after 18, with the whole file as context.
    private var wholeFile: DiffFile {
        var text = "diff --git a/f.txt b/f.txt\n--- a/f.txt\n+++ b/f.txt\n@@ -1,20 +1,21 @@\n"
        for n in 1...20 {
            if n == 10 { text += "-ten\n+TEN\n" } else { text += " line \(n)\n" }
            if n == 18 { text += "+new\n" }
        }
        return DiffModel.parse(text)[0]
    }

    func testChangedBlocksAreToldFromInsertionsAndDeletions() {
        let lines = DiffModel.parse("""
        diff --git a/f b/f
        --- a/f
        +++ b/f
        @@ -1,5 +1,5 @@
         a
        -b
        +B
         c
        -d
         e
        +f

        """)[0].hunks[0].lines
        XCTAssertEqual(DiffLayout.changes(lines), [.unchanged, .changedBefore, .changedAfter, .unchanged, .deleted, .unchanged, .inserted])
    }

    func testLongUnchangedRunsFoldAroundTheChangesWithContextKept() {
        let layout = DiffLayout(wholeFile, context: 2)
        // Lines 1–7 fold (keeping 8 and 9 above the change) and 13–16 fold between the two changes.
        guard case .fold(let top) = layout.rows[0] else { return XCTFail("the top folds") }
        XCTAssertEqual(top.count, 7)
        XCTAssertEqual(top.oldStart, 1)
        XCTAssertTrue(top.canUnfold)
        XCTAssertEqual(top.title, "7 unchanged lines")
        XCTAssertEqual(layout.rows[1].numbers.old, 8)
        XCTAssertEqual(layout.rows[3].change, .changedBefore)
        XCTAssertEqual(layout.rows[3].numbers.old, 10)
        XCTAssertNil(layout.rows[3].numbers.new)
        XCTAssertEqual(layout.rows[4].change, .changedAfter)
        XCTAssertEqual(layout.rows[4].numbers.new, 10)
        guard case .fold(let middle) = layout.rows[7] else { return XCTFail("the middle folds") }
        XCTAssertEqual(middle.count, 4)
        XCTAssertEqual(middle.newStart, 13)
        XCTAssertEqual(layout.changes, [3, 10])
        XCTAssertEqual(layout.maxOld, 20)
        XCTAssertEqual(layout.maxNew, 21)
        XCTAssertTrue(layout.hasFolds)
    }

    func testAFoldOpensByItsIdAndAllOpenTogether() {
        let folded = DiffLayout(wholeFile, context: 2)
        guard case .fold(let top) = folded.rows[0] else { return XCTFail() }
        let opened = DiffLayout(wholeFile, context: 2, unfolded: [top.id])
        XCTAssertEqual(opened.rows.prefix(7).map(\.numbers.old), [1, 2, 3, 4, 5, 6, 7])
        XCTAssertTrue(opened.hasFolds, "the middle stays folded")
        let all = DiffLayout(wholeFile, context: 2, all: true)
        XCTAssertFalse(all.hasFolds)
        XCTAssertEqual(all.rows.count, 22, "20 lines, one changed into two rows, one added")
    }

    func testShortRunsAreNotFolded() {
        let layout = DiffLayout(wholeFile, context: 4)
        // With four lines of context the two changes keep everything between them; only the top (1–5) folds.
        XCTAssertEqual(layout.rows.filter { if case .fold = $0 { true } else { false } }.count, 1)
    }

    func testLinesGitLeftOutBetweenHunksAreAFoldThatCannotOpen() {
        let file = DiffModel.parse("""
        diff --git a/f b/f
        --- a/f
        +++ b/f
        @@ -1,2 +1,2 @@
        -a
        +A
         b
        @@ -40,2 +40,3 @@
         y
        +z
         w

        """)[0]
        let layout = DiffLayout(file, context: 3)
        guard case .fold(let gap) = layout.rows[3] else { return XCTFail("a gap between the hunks") }
        XCTAssertFalse(gap.canUnfold)
        XCTAssertEqual(gap.count, 37)
        XCTAssertEqual(gap.oldStart, 3)
        XCTAssertEqual(layout.rows[4].numbers.old, 40)
        XCTAssertFalse(DiffLayout(file, all: true).hasFolds, "a gap is never offered as a fold to open")
    }

    func testANewFileIsAllInsertedAndOneChange() {
        let file = DiffModel.parse("diff --git a/n b/n\nnew file mode 100644\n--- /dev/null\n+++ b/n\n@@ -0,0 +1,3 @@\n+a\n+b\n+c\n")[0]
        let layout = DiffLayout(file)
        XCTAssertEqual(layout.rows.map(\.change), [.inserted, .inserted, .inserted])
        XCTAssertEqual(layout.changes, [0])
        XCTAssertEqual(layout.changeSummary, "1 change")
        XCTAssertEqual(layout.maxOld, 0)
    }

    func testTheNoNewlineNoteIsNotALine() {
        let file = DiffModel.parse("diff --git a/n b/n\n--- a/n\n+++ b/n\n@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\n\\ No newline at end of file\n")[0]
        XCTAssertEqual(DiffLayout(file).rows.map(\.change), [.changedBefore, .changedAfter])
    }

    func testMovingBetweenChangesStopsAtTheEnds() {
        let layout = DiffLayout(wholeFile, context: 2)
        XCTAssertEqual(layout.nextChange(after: nil), 3)
        XCTAssertEqual(layout.nextChange(after: 3), 10)
        XCTAssertNil(layout.nextChange(after: 10))
        XCTAssertEqual(layout.previousChange(before: 10), 3)
        XCTAssertNil(layout.previousChange(before: 3))
        XCTAssertEqual(layout.previousChange(before: nil), 10)
        XCTAssertEqual(layout.changeIndex(at: 5), 0)
        XCTAssertEqual(layout.changeIndex(at: 12), 1)
        XCTAssertNil(layout.changeIndex(at: 0))
        XCTAssertEqual(layout.changeSummary, "2 changes")
    }

    func testAPullRequestTabIsNamedByItsRepoAndNumberAndIsNoFile() {
        let path = ReaderPaths.pullRequestPath("example/demo#12")
        XCTAssertEqual(ReaderPaths.pullRequestID(path), "example/demo#12")
        let tab = ReaderTab(kind: .pullRequest, path: path, isPreview: false)
        XCTAssertEqual(tab.name, "demo#12")
        XCTAssertFalse(tab.followsDisk, "nothing on disk to watch")
        XCTAssertFalse(tab.isEditable)
        var state = ReaderState()
        state.open(.pullRequest, path: path, keep: true)
        state.removeMissing { _ in false }
        XCTAssertEqual(state.tabs.count, 1, "a pull request's tab is not closed as a missing file")
    }

    func testEveryDiffAsksGitForTheWholeFile() {
        let subjects = [
            DiffSubject(.workingTree, file: "a"),
            DiffSubject(.commit(hash: "abc", subject: ""), file: "a"),
            DiffSubject(.refs(from: "main", to: "x"), file: "a"),
            DiffSubject(.pullRequest(number: 1, base: "b", head: "h", branches: ""), file: "a"),
        ]
        for subject in subjects { XCTAssertTrue(subject.arguments.contains(DiffSubject.wholeFile), "\(subject.sides)") }
        XCTAssertTrue(DiffSubject(.workingTree, file: "a").fallback?.contains(DiffSubject.wholeFile) == true)
    }
}
