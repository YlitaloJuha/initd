import XCTest

/// The diff reader's model: numbering, renames, binaries, the no-newline marker, untracked files, changed words,
/// one-hunk patches and the gutter's marks.
final class DiffModelTests: XCTestCase {
    private let twoHunks = """
    diff --git a/src/cart.ts b/src/cart.ts
    index 1111111..2222222 100644
    --- a/src/cart.ts
    +++ b/src/cart.ts
    @@ -1,3 +1,3 @@ export function lineTotal
     export function lineTotal(price: number, quantity: number): number {
    -  return Math.round(price * quantity * 100) / 100;
    +  return Math.round(price * quantity);
     }
    @@ -10,2 +10,3 @@
     a
    +b
     c

    """

    func testNumbersBothSidesAcrossTwoHunks() {
        let files = DiffModel.parse(twoHunks)
        XCTAssertEqual(files.count, 1)
        let file = files[0]
        XCTAssertEqual(file.path, "src/cart.ts")
        XCTAssertEqual(file.status, .modified)
        XCTAssertEqual(file.hunks.count, 2)
        let first = file.hunks[0]
        XCTAssertEqual(first.context, "export function lineTotal")
        XCTAssertEqual(first.lines.map(\.oldNumber), [1, 2, nil, 3])
        XCTAssertEqual(first.lines.map(\.newNumber), [1, nil, 2, 3])
        let second = file.hunks[1]
        XCTAssertEqual(second.lines.map(\.newNumber), [10, 11, 12])
        XCTAssertEqual(second.lines.map(\.oldNumber), [10, nil, 11])
        XCTAssertEqual(file.added, 2)
        XCTAssertEqual(file.removed, 1)
        XCTAssertEqual(second.title, "Lines 10–12")
    }

    func testAPatchForOneHunkCarriesTheFileHeader() {
        let file = DiffModel.parse(twoHunks)[0]
        let patch = file.patch(for: file.hunks[1])
        XCTAssertEqual(patch, """
        diff --git a/src/cart.ts b/src/cart.ts
        index 1111111..2222222 100644
        --- a/src/cart.ts
        +++ b/src/cart.ts
        @@ -10,2 +10,3 @@
         a
        +b
         c

        """)
    }

    func testRename() {
        let text = """
        diff --git a/old.txt b/new.txt
        similarity index 90%
        rename from old.txt
        rename to new.txt
        index 1..2 100644
        --- a/old.txt
        +++ b/new.txt
        @@ -1 +1 @@
        -x
        +y

        """
        let file = DiffModel.parse(text)[0]
        XCTAssertEqual(file.status, .renamed)
        XCTAssertEqual(file.oldPath, "old.txt")
        XCTAssertEqual(file.newPath, "new.txt")
        XCTAssertEqual(file.letter, "R")
    }

    func testBinary() {
        let text = """
        diff --git a/logo.png b/logo.png
        index 1..2 100644
        Binary files a/logo.png and b/logo.png differ

        """
        let file = DiffModel.parse(text)[0]
        XCTAssertTrue(file.binary)
        XCTAssertEqual(file.path, "logo.png")
        XCTAssertTrue(file.hunks.isEmpty)
    }

    func testNoNewlineMarkerIsItsOwnLineWithNoNumbers() {
        let text = """
        diff --git a/a.txt b/a.txt
        --- a/a.txt
        +++ b/a.txt
        @@ -1 +1 @@
        -old
        \\ No newline at end of file
        +new
        \\ No newline at end of file

        """
        let hunk = DiffModel.parse(text)[0].hunks[0]
        XCTAssertEqual(hunk.lines.map(\.kind), [.removed, .noNewline, .added, .noNewline])
        XCTAssertNil(hunk.lines[1].oldNumber)
        XCTAssertTrue(hunk.patchText.contains("\\ No newline at end of file\n+new"))
    }

    func testUntrackedAgainstDevNullIsAdded() {
        let text = """
        diff --git a/notes.md b/notes.md
        new file mode 100644
        index 0000000..1111111
        --- /dev/null
        +++ b/notes.md
        @@ -0,0 +1,2 @@
        +one
        +two

        """
        let file = DiffModel.parse(text)[0]
        XCTAssertEqual(file.status, .added)
        XCTAssertNil(file.oldPath)
        XCTAssertEqual(file.path, "notes.md")
        XCTAssertEqual(file.hunks[0].lines.map(\.newNumber), [1, 2])
        XCTAssertEqual(file.hunks[0].title, "Lines 1–2")
    }

    func testDeletedFile() {
        let text = """
        diff --git a/gone.txt b/gone.txt
        deleted file mode 100644
        --- a/gone.txt
        +++ /dev/null
        @@ -1 +0,0 @@
        -bye

        """
        let file = DiffModel.parse(text)[0]
        XCTAssertEqual(file.status, .deleted)
        XCTAssertEqual(file.path, "gone.txt")
        XCTAssertEqual(file.hunks[0].title, "Line 1")
    }

    func testChangedWordsArePairedForSimilarLines() {
        let (old, new) = DiffModel.wordChanges(#"print("a")"#, #"print("b")"#)!
        XCTAssertEqual(old, [NSRange(location: 7, length: 1)])
        XCTAssertEqual(new, [NSRange(location: 7, length: 1)])
        let hunk = DiffModel.parse(twoHunks)[0].hunks[0]
        XCTAssertEqual(hunk.lines[1].words.count, 2, "the removed line is paired with the added one: ` * 100` and `/ 100` went")
        XCTAssertTrue(hunk.lines[2].words.isEmpty, "nothing was added on the new side")
    }

    func testUnrelatedLinesAreNotPaired() {
        XCTAssertNil(DiffModel.wordChanges("let total = 0", "func render() -> View { body }"))
    }

    // MARK: Gutter

    func testGutterMarksPureAddPureDeleteAndMixed() {
        let diff = """
        @@ -3,0 +4,2 @@
        +a
        +b
        @@ -10,2 +11,0 @@
        -x
        -y
        @@ -20,1 +19,1 @@
        -old
        +new
        """
        let marks = GutterMarks.parse(diff)
        XCTAssertEqual(marks.lines[4], .added)
        XCTAssertEqual(marks.lines[5], .added)
        XCTAssertEqual(marks.lines[19], .modified)
        XCTAssertEqual(marks.deletedAfter, [11])
        XCTAssertEqual(marks.added, 3)
        XCTAssertEqual(marks.removed, 3)
        XCTAssertEqual(marks.summary, "+3 −3")
    }

    func testGutterUntrackedAndEmpty() {
        let all = GutterMarks.allAdded(lines: 3)
        XCTAssertEqual(all.lines.count, 3)
        XCTAssertEqual(all.summary, "+3 −0")
        XCTAssertTrue(GutterMarks.parse("").isEmpty)
        XCTAssertNil(GutterMarks.parse("").summary)
    }
}
