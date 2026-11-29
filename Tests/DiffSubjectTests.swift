import XCTest

/// What a diff compares, and the git and words it turns into: one path for the working tree, a commit, two branches
/// and a pull request.
final class DiffSubjectTests: XCTestCase {
    func testWorkingTreeDiffsAgainstHeadAndFallsBackForAnUntrackedFile() {
        let subject = DiffSubject(.workingTree, file: "src/cart.ts")
        XCTAssertEqual(subject.arguments, ["diff", "--no-color", DiffSubject.wholeFile, "HEAD", "--", "src/cart.ts"])
        XCTAssertEqual(subject.fallback, ["diff", "--no-color", DiffSubject.wholeFile, "--no-index", "--", "/dev/null", "src/cart.ts"])
        XCTAssertEqual(subject.label, "diff")
        XCTAssertEqual(subject.detail, "changes since the last commit")
        XCTAssertTrue(subject.followsDisk)
    }

    func testACommitIsShownAgainstItsFirstParent() {
        let subject = DiffSubject(.commit(hash: "a1b2c3d4e5f6", subject: "Round each line"), file: "src/cart.ts")
        XCTAssertEqual(subject.arguments, ["show", "--format=", "--no-color", DiffSubject.wholeFile, "-M", "--diff-merges=first-parent", "a1b2c3d4e5f6", "--", "src/cart.ts"])
        XCTAssertNil(subject.fallback, "a commit's diff never falls back to the disk")
        XCTAssertEqual(subject.label, "a1b2c3d")
        XCTAssertEqual(subject.detail, "commit a1b2c3d: Round each line")
        XCTAssertEqual(subject.empty, "No changes to this file in the commit.")
        XCTAssertFalse(subject.followsDisk)
    }

    func testARenamedFileNamesBothPathsSoGitPairsThem() {
        let subject = DiffSubject(.commit(hash: "abc", subject: ""), file: "docs/new.md", oldFile: "docs/old.md")
        XCTAssertEqual(Array(subject.arguments.suffix(3)), ["--", "docs/old.md", "docs/new.md"])
        XCTAssertEqual(subject.detail, "commit abc", "no subject, no colon")
        XCTAssertNil(DiffSubject(.workingTree, file: "a", oldFile: "a").oldFile, "the same name twice is not a rename")
    }

    func testComparingBranchesIsTheBranchAgainstTheCurrentOne() {
        let subject = DiffSubject(.refs(from: "feat/readme-steps", to: "main"), file: "config/settings.yml")
        XCTAssertEqual(subject.arguments, ["diff", "--no-color", DiffSubject.wholeFile, "-M", "feat/readme-steps", "main", "--", "config/settings.yml"])
        XCTAssertEqual(subject.label, "main")
        XCTAssertEqual(subject.detail, "main compared with feat/readme-steps")
        XCTAssertEqual(subject.empty, "This file is the same in main and feat/readme-steps.")
        XCTAssertEqual(subject.failure, "git couldn't compare main with feat/readme-steps")
    }

    func testAPullRequestIsTheThreeDotDiff() {
        let subject = DiffSubject(.pullRequest(number: 12, base: "b1", head: "h1", branches: "main ← chore/ci-cache"), file: "ci.yml")
        XCTAssertEqual(subject.arguments, ["diff", "--no-color", DiffSubject.wholeFile, "-M", "b1...h1", "--", "ci.yml"])
        XCTAssertEqual(subject.label, "#12")
        XCTAssertEqual(subject.detail, "pull request #12, main ← chore/ci-cache")
    }

    func testOnlyAFileTabTakesEditsAndOnlyTheDiskFollowingTabsAreWatched() {
        let commit = DiffSubject(.commit(hash: "abc", subject: "x"), file: "a")
        let tabs = [ReaderTab(kind: .file, path: "/r/a", isPreview: false), ReaderTab(kind: .diff, path: "/r/a", isPreview: false),
                    ReaderTab(kind: .compare, path: "/r/a", isPreview: false, compare: commit), ReaderTab(kind: .review, path: "/r", isPreview: false)]
        XCTAssertEqual(tabs.map(\.isEditable), [true, false, false, false])
        XCTAssertEqual(tabs.map(\.followsDisk), [true, true, false, false])
    }

    func testEverySubjectSurvivesBeingSaved() throws {
        let subjects = [
            DiffSubject(.workingTree, file: "a"),
            DiffSubject(.commit(hash: "abc", subject: "Fix it"), file: "b", oldFile: "c"),
            DiffSubject(.refs(from: "main", to: "origin/x"), file: "d"),
            DiffSubject(.pullRequest(number: 3, base: "b", head: "h", branches: "main ← x"), file: "e"),
        ]
        for subject in subjects {
            XCTAssertEqual(try JSONDecoder().decode(DiffSubject.self, from: JSONEncoder().encode(subject)), subject)
        }
    }

    func testAPullRequestTabSavedBeforeThereWereOtherKindsStillOpens() throws {
        let saved = #"{"tabs":[{"kind":"compare","path":"/r/ci.yml","isPreview":false,"topLine":1,"#
            + ##""compare":{"base":"b1","head":"h1","file":"ci.yml","label":"#12","detail":"pull request #12, main ← chore/ci-cache"}}],"##
            + #""activeIndex":0,"back":[],"forward":[],"closed":[]}"#
        let state = try JSONDecoder().decode(ReaderState.self, from: Data(saved.utf8))
        XCTAssertEqual(state.active?.compare, DiffSubject(.pullRequest(number: 12, base: "b1", head: "h1", branches: "main ← chore/ci-cache"), file: "ci.yml"))
    }

    func testACommitsFilesAreListedAsItsDiffShowsThem() {
        XCTAssertEqual(BranchCommand.commitFiles("abc"), ["show", "--format=", "--name-status", "-z", "-M", "--diff-merges=first-parent", "abc", "--"])
    }
}
