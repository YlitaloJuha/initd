import XCTest

final class RemoteWebTests: XCTestCase {
    func testReadsEveryFormOfARemoteAddress() {
        let cases: [(String, String)] = [
            ("git@github.com:owner/repo.git", "https://github.com/owner/repo"),
            ("https://github.com/owner/repo.git", "https://github.com/owner/repo"),
            ("https://token@github.com/owner/repo", "https://github.com/owner/repo"),
            ("ssh://git@gitlab.example.com:2222/group/sub/repo.git", "https://gitlab.example.com/group/sub/repo"),
            ("git@bitbucket.org:team/repo.git", "https://bitbucket.org/team/repo"),
            ("git@codeberg.org:me/repo.git", "https://codeberg.org/me/repo"),
            ("git@ssh.dev.azure.com:v3/org/project/repo", "https://dev.azure.com/org/project/_git/repo"),
            ("https://org@dev.azure.com/org/project/_git/repo", "https://dev.azure.com/org/project/_git/repo"),
            ("https://git.example.org/team/repo.git/", "https://git.example.org/team/repo"),
        ]
        for (remote, base) in cases {
            XCTAssertEqual(RemoteWeb(remote: remote)?.base.absoluteString, base, remote)
        }
    }

    func testLocalPathsHaveNoWebPage() {
        for remote in ["/srv/git/repo.git", "file:///srv/repo", "../repo", ""] {
            XCTAssertNil(RemoteWeb(remote: remote), remote)
        }
    }

    func testTellsTheHostsApart() {
        XCTAssertEqual(RemoteWeb(remote: "git@github.com:a/b")?.host, .github)
        XCTAssertEqual(RemoteWeb(remote: "git@github.corp.example:a/b")?.host, .github)
        XCTAssertEqual(RemoteWeb(remote: "git@gitlab.com:a/b")?.host, .gitlab)
        XCTAssertEqual(RemoteWeb(remote: "git@bitbucket.org:a/b")?.host, .bitbucket)
        XCTAssertEqual(RemoteWeb(remote: "git@codeberg.org:a/b")?.host, .gitea)
        XCTAssertEqual(RemoteWeb(remote: "git@ssh.dev.azure.com:v3/o/p/r")?.host, .azure)
        XCTAssertEqual(RemoteWeb(remote: "git@git.example.org:a/b")?.host, .other("git.example.org"))
        XCTAssertEqual(RemoteWeb(remote: "git@gitlab.com:a/b")?.host.pullRequestName, "Merge Request")
    }

    func testCommitPullRequestAndFileLinksFollowEachHostsPaths() {
        let hash = "0bb196b2"
        let github = RemoteWeb(remote: "git@github.com:o/r.git")!
        XCTAssertEqual(github.commit(hash).absoluteString, "https://github.com/o/r/commit/0bb196b2")
        XCTAssertEqual(github.pullRequest(12).absoluteString, "https://github.com/o/r/pull/12")
        XCTAssertEqual(github.file("src/cart.ts", at: hash).absoluteString, "https://github.com/o/r/blob/0bb196b2/src/cart.ts")

        let gitlab = RemoteWeb(remote: "git@gitlab.com:g/s/r.git")!
        XCTAssertEqual(gitlab.commit(hash).absoluteString, "https://gitlab.com/g/s/r/-/commit/0bb196b2")
        XCTAssertEqual(gitlab.pullRequest(12).absoluteString, "https://gitlab.com/g/s/r/-/merge_requests/12")
        XCTAssertEqual(gitlab.file("a.md", at: hash).absoluteString, "https://gitlab.com/g/s/r/-/blob/0bb196b2/a.md")

        let bitbucket = RemoteWeb(remote: "git@bitbucket.org:t/r.git")!
        XCTAssertEqual(bitbucket.commit(hash).absoluteString, "https://bitbucket.org/t/r/commits/0bb196b2")
        XCTAssertEqual(bitbucket.pullRequest(3).absoluteString, "https://bitbucket.org/t/r/pull-requests/3")

        let gitea = RemoteWeb(remote: "git@codeberg.org:m/r.git")!
        XCTAssertEqual(gitea.pullRequest(3).absoluteString, "https://codeberg.org/m/r/pulls/3")
        XCTAssertEqual(gitea.file("a.md", at: hash).absoluteString, "https://codeberg.org/m/r/src/commit/0bb196b2/a.md")

        let azure = RemoteWeb(remote: "git@ssh.dev.azure.com:v3/o/p/r")!
        XCTAssertEqual(azure.commit(hash).absoluteString, "https://dev.azure.com/o/p/_git/r/commit/0bb196b2")
        XCTAssertEqual(azure.pullRequest(7).absoluteString, "https://dev.azure.com/o/p/_git/r/pullrequest/7")
        XCTAssertEqual(azure.file("src/a.ts", at: hash).absoluteString,
                       "https://dev.azure.com/o/p/_git/r?path=/src/a.ts&version=GC0bb196b2")
    }

    func testFindsThePullRequestACommitCameFrom() {
        XCTAssertEqual(RemoteWeb.pullRequestNumber(subject: "Round the cart in cents (#42)"), 42)
        XCTAssertEqual(RemoteWeb.pullRequestNumber(subject: "Merge pull request #7 from aiko/fix-cart"), 7)
        XCTAssertEqual(RemoteWeb.pullRequestNumber(subject: "Merged PR 311: Add the basket"), 311)
        XCTAssertEqual(RemoteWeb.pullRequestNumber(subject: "Merged in fix (pull request #9)"), 9)
        XCTAssertEqual(RemoteWeb.pullRequestNumber(subject: "Merge branch 'fix' into 'main'", body: "Tidy up\n\nSee merge request group/repo!15"), 15)
        XCTAssertNil(RemoteWeb.pullRequestNumber(subject: "Fix issue #12 in the cart"))
        XCTAssertNil(RemoteWeb.pullRequestNumber(subject: "Start the shop back end"))
    }
}
