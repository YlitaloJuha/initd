import AppKit
import SwiftUI

/// The Pull Requests tool window's actions: showing it, a pull request's details, a changed file as a diff in the
/// editor, Check out, the conversation as a page in the editor, Claude's look at it, publishing a review, and the
/// create form. The views reach them through `MainWindowController.owning(workspace:)`. The rules (which git, which
/// `gh`, what is checked first) are in Sources/Core: `PRGit`, `PRReview`, `PRCreate`.
///
///   -open prs                   show the tool window (as `tool:pullRequests` does)
///   -open prfilter:<name>       open, merged, closed, mine or review (the last two toggle)
///   -open prsearch:<text>       type in the search field
///   -open pr:<id>               a pull request as a tab in the editor, by `demo#12` or `example/demo#12`
///   -open prfile:<file>         that pull request's file as a diff in the editor (fetches what it needs): its path,
///                               its name, or its place in the list from 1
///   -open prconversation        its conversation as a page in the editor
///   -open prcheckout            presses Check out (git only: it fetches and switches the repo's branch)
///   -open prreview:<text>       type in its review box (nothing is published)
///   -open prcreate              the create form; `prdraft` presses ✦ Write with Claude
///
/// With `-prFixture YES` everything reads the fixture files and nothing is ever published: Approve, Request changes,
/// Comment and Create say so instead of calling `gh`, and ✦ Write with Claude reads a recorded answer.
extension MainWindowController {
    /// Go ▸ Pull Requests (⇧⌘P), the palette and Glim: the tool window, with its list read if it is not yet.
    @objc func showPullRequests(_ sender: Any?) {
        showTool(.pullRequests)
        Task { await pullRequests.load(pullRequests.filter.state) }
    }

    /// A pull request's details as a tab in the editor, read in full; the list stays in the tool window with its row
    /// marked. It opens among the tabs of the repo that holds it when that repo is cloned here.
    func showPullRequest(_ id: String) {
        pullRequests.note = nil
        pullRequests.selected = id
        guard let repo = pullRequests.request(id: id).flatMap({ localRepo(for: $0.repo) }) ?? store.activeWorkingCopy else { return }
        if store.selectedID != repo.id, store.repos.contains(where: { $0.id == repo.id }) { store.selectedID = repo.id }
        main.reveal(.reader)
        reader.open(.pullRequest, path: ReaderPaths.pullRequestPath(id), in: repo, keep: true)
        Task { await pullRequests.loadDetails(id: id) }
    }

    /// The editor draws a pull request's tab with the details page, and names it in its tooltip.
    func wirePullRequestTabs() {
        reader.document.pullRequestView = { [weak self] id in
            guard let self else { return nil }
            let page = NSHostingView(rootView: PullRequestDetailsPage(model: self.pullRequests, workspace: self.store, id: id))
            page.sizingOptions = []
            return page
        }
        reader.pullRequestTitle = { [weak self] id in
            self?.pullRequests.request(id: id).map { "#\($0.number) \($0.title)" }
        }
    }

    /// The repo in this workspace that holds a pull request, by the repo's name.
    func localRepo(for repo: String) -> Repo? {
        let name = repo.split(separator: "/").last.map(String.init) ?? repo
        return store.repos.first { $0.name == name }
    }

    // MARK: A file's diff

    /// The pull request's version of a file in the editor: its diff from where the branch left its base, after
    /// fetching whichever side is not here yet. A repo not cloned here shows the file on GitHub instead.
    @MainActor
    func openPullRequestFile(_ details: PRDetails, path: String) async {
        guard let repo = localRepo(for: details.repo) else {
            NSWorkspace.shared.open(details.gitHubURL(for: path))
            return
        }
        if pullRequests.note?.working == true { return }
        pullRequests.note = .init(text: "Fetching the pull request…", working: true)
        switch await pullRequestRange(details, in: repo) {
        case .failure(let problem):
            pullRequests.note = .init(text: problem.text, failed: true)
        case .success(let range):
            pullRequests.note = nil
            let subject = DiffSubject(.pullRequest(number: details.number, base: range.base, head: range.head, branches: details.branches), file: path)
            openRevisionDiff(subject, in: repo)
        }
    }

    private struct Problem: Error {
        let text: String
    }

    /// The two commits a pull request's diffs run between, fetched when they are not here. Remembered per head,
    /// so the next file opens at once.
    @MainActor
    private func pullRequestRange(_ details: PRDetails, in repo: Repo) async -> Result<(base: String, head: String), Problem> {
        let key = details.id + "@" + details.headOid
        if !details.headOid.isEmpty, let known = pullRequests.ranges[key] { return .success(known) }
        func present(_ oid: String) async -> Bool {
            guard !oid.isEmpty else { return false }
            return await Shell.run("git", PRGit.hasCommit(oid), in: repo.url).ok
        }
        func resolve(_ source: PRGit.Source) async -> String? {
            switch source {
            case .commit(let oid):
                return oid
            case .fetch(let attempts):
                for attempt in attempts {
                    guard await Shell.run("git", attempt, in: repo.url, timeout: 60).ok else { continue }
                    let fetched = await Shell.run("git", PRGit.fetched, in: repo.url)
                    let oid = fetched.output.trimmingCharacters(in: .whitespacesAndNewlines)
                    if fetched.ok, !oid.isEmpty { return oid }
                }
                return nil
            }
        }
        let headPresent = await present(details.headOid)
        guard let head = await resolve(PRGit.headSource(number: details.number, head: details.head, oid: details.headOid, present: headPresent)) else {
            return .failure(Problem(text: "Couldn't fetch #\(details.number) from origin in \(repo.name)."))
        }
        let basePresent = await present(details.baseOid)
        guard let base = await resolve(PRGit.baseSource(base: details.base, oid: details.baseOid, present: basePresent)) else {
            return .failure(Problem(text: "Couldn't fetch \(details.base) from origin in \(repo.name)."))
        }
        pullRequests.ranges[key] = (base, head)
        return .success((base, head))
    }

    // MARK: Check out

    /// Check out: the pull request's branch in the repo's own folder, as a branch of yours that tracks it. It waits
    /// while Claude works there, so a turn never finds itself on another branch.
    @MainActor
    func checkOutPullRequest(_ details: PRDetails) async {
        guard let repo = localRepo(for: details.repo) else {
            pullRequests.note = .init(text: "\(details.repoName) is not cloned in this workspace.", failed: true)
            return
        }
        guard activity.repos[repo.id] == nil else {
            pullRequests.note = .init(text: "Claude is working in \(repo.name). Check out when the turn ends.", failed: true)
            return
        }
        let local = PRGit.localBranch(number: details.number, head: details.head, crossRepository: details.crossRepository)
        let exists = await Shell.run("git", PRGit.branchExists(local), in: repo.url).ok
        pullRequests.note = .init(text: "Checking out \(local)…", working: true)
        for step in PRGit.checkout(number: details.number, head: details.head, crossRepository: details.crossRepository, existsLocally: exists) {
            let result = await Shell.run("git", step, in: repo.url, timeout: 60)
            guard result.ok else {
                pullRequests.note = .init(text: PRGit.problem(result.error, branch: local), failed: true)
                return
            }
        }
        pullRequests.note = .init(text: "On \(local) in \(repo.name) now.")
        // As the branch menu does after a switch: the repo's branches read again, and its conversation shown afresh.
        store.refresh()
        if store.selected?.id == repo.id { chat.showRepo(repo) }
        refreshChanges()
    }

    // MARK: Claude, and the conversation

    /// ✦ Review with Claude: a turn in the pull request's repo that reads it with gh. Nothing is published. A repo
    /// not cloned here opens the pull request on GitHub instead.
    func discussPullRequest(_ details: PRDetails) {
        guard let repo = localRepo(for: details.repo) else {
            NSWorkspace.shared.open(details.url)
            return
        }
        store.selectedID = repo.id
        main.reveal(.conversation)
        DispatchQueue.main.async {
            self.chat.send("Look at pull request #\(details.number) (\(details.title)) with gh. Tell me what it changes, any risks, and what I should check before it merges.")
        }
    }

    /// The description, comments and reviews as one markdown page in the editor, written where the app keeps its
    /// data. A snapshot: opening it again writes it afresh.
    func openPullRequestConversation(_ details: PRDetails) {
        let folder = AppSupport.folder.appendingPathComponent("pull-requests").appendingPathComponent(details.repo)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appendingPathComponent("#\(details.number) conversation.md")
        do {
            try details.conversationPage(now: pullRequests.now).write(to: file, atomically: true, encoding: .utf8)
        } catch {
            pullRequests.note = .init(text: "Couldn't write the conversation: \(error.localizedDescription)", failed: true)
            return
        }
        reader.forgetLoaded(file.path)
        openInReader(.file, path: file.path, keep: false)
    }

    // MARK: Publishing

    /// Approve, Request changes or Comment, after the view's confirmation. Fixture data is never published.
    @MainActor
    func publishReview(_ kind: PRReview.Kind, on details: PRDetails) async {
        let body = pullRequests.reviewText[details.id] ?? ""
        guard PRReview.problem(kind, body: body, isAuthor: details.author.caseInsensitiveCompare(pullRequests.viewer) == .orderedSame,
                               isOpen: details.state == .open) == nil, !pullRequests.publishing else { return }
        guard !PullRequestStore.Source.isFake else {
            pullRequests.note = .init(text: "Not published: this is fixture data.", failed: true)
            return
        }
        pullRequests.publishing = true
        let result = await Shell.run("gh", PRReview.arguments(kind, number: details.number, repo: details.repo, body: body), timeout: 60)
        pullRequests.publishing = false
        guard result.ok else {
            pullRequests.note = .init(text: "GitHub didn't take it: \(Self.firstLine(result.error))", failed: true)
            return
        }
        pullRequests.reviewText[details.id] = nil
        pullRequests.note = .init(text: kind == .approve ? "Approved on GitHub." : kind == .comment ? "Comment published." : "Change request published.")
        await pullRequests.loadDetails(id: details.id, force: true)
    }

    /// The create form: the active repo's branches, your branch as the head and the remote's default as the base.
    @MainActor
    func preparePullRequestForm() async {
        guard let repo = store.activeWorkingCopy else { return }
        let locals = await Shell.run("git", ["for-each-ref", "--format=%(refname:short)", "refs/heads"], in: repo.url)
        let remotes = await Shell.run("git", ["for-each-ref", "--format=%(refname:short)", "refs/remotes/origin"], in: repo.url)
        let current = await Shell.run("git", ["rev-parse", "--abbrev-ref", "HEAD"], in: repo.url).output.trimmingCharacters(in: .whitespacesAndNewlines)
        let heads = locals.output.split(whereSeparator: \.isNewline).map(String.init).sorted()
        let bases = PRCreate.bases(fromRemote: remotes.output)
        let preferred = await BranchController.baseBranch(of: repo)
        let base = preferred.hasPrefix("origin/") ? String(preferred.dropFirst("origin/".count)) : preferred
        pullRequests.heads = heads
        pullRequests.bases = bases.isEmpty ? [base] : bases
        if pullRequests.form.head.isEmpty || !heads.contains(pullRequests.form.head) { pullRequests.form.head = heads.contains(current) ? current : heads.first ?? "" }
        if pullRequests.form.base.isEmpty || !pullRequests.bases.contains(pullRequests.form.base) {
            pullRequests.form.base = pullRequests.bases.contains(base) ? base : pullRequests.bases.first ?? ""
        }
        await checkHeadPushed()
    }

    /// Whether the head branch is on the remote: GitHub can only open a pull request for a pushed branch.
    @MainActor
    func checkHeadPushed() async {
        guard let repo = store.activeWorkingCopy, !pullRequests.form.head.isEmpty else { return }
        pullRequests.headPushed = await Shell.run("git", ["rev-parse", "--verify", "--quiet", "refs/remotes/origin/" + pullRequests.form.head], in: repo.url).ok
    }

    /// ✦ Write with Claude: one model call that writes the title and description from the branch's commits. With
    /// `-prFixture YES` the answer is the recorded `pull-requests/draft.json`.
    @MainActor
    func draftPullRequest() async {
        let form = pullRequests.form
        guard let repo = store.activeWorkingCopy, !form.head.isEmpty, !form.base.isEmpty, !pullRequests.drafting else { return }
        pullRequests.drafting = true
        defer { pullRequests.drafting = false }
        let answer: (title: String, body: String)?
        if case .files(let root) = PullRequestStore.Source.current {
            let data = (try? Data(contentsOf: root.appendingPathComponent("pull-requests/draft.json"))) ?? Data()
            answer = ((try? JSONSerialization.jsonObject(with: data)) as? [String: Any]).flatMap(PRCreate.draftAnswer)
        } else {
            let base = "origin/" + form.base
            let log = await Shell.run("git", ["log", "--format=%s%n%n%b", "\(base)..\(form.head)"], in: repo.url)
            let stat = await Shell.run("git", ["diff", "--stat", "\(base)...\(form.head)"], in: repo.url)
            guard log.ok else {
                pullRequests.note = .init(text: "Couldn't compare \(form.head) with \(base): \(Self.firstLine(log.error))", failed: true)
                return
            }
            guard !log.output.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                pullRequests.note = .init(text: "\(form.head) has no commits that \(base) lacks.", failed: true)
                return
            }
            let request = PRCreate.draftRequest(base: form.base, head: form.head, commits: log.output, files: stat.output)
            answer = await Self.draft(request)
        }
        guard let answer else {
            pullRequests.note = .init(text: "Claude couldn't write it this time. Try again, or write it yourself.", failed: true)
            return
        }
        pullRequests.note = nil
        pullRequests.form.title = answer.title
        pullRequests.form.body = answer.body
    }

    /// The model's answer for a request, from the cache when this branch was asked about before.
    @MainActor
    private static func draft(_ request: OneShotRequest) async -> (title: String, body: String)? {
        if let cached = OneShotCache.shared.value(for: request.key), let data = cached.data(using: .utf8),
           let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] {
            return PRCreate.draftAnswer(object)
        }
        guard case .success(let reply) = await OneShotRunner.run(request), let answer = PRCreate.draftAnswer(reply.object) else { return nil }
        if let data = try? JSONSerialization.data(withJSONObject: ["title": answer.title, "body": answer.body], options: [.sortedKeys]) {
            OneShotCache.shared.set(String(decoding: data, as: UTF8.self), for: request.key, job: request.job, model: reply.model, costUSD: reply.costUSD)
        }
        return answer
    }

    /// Create, after the view's confirmation: `gh pr create` in the repo. Fixture data is never published.
    @MainActor
    func createPullRequest() async {
        let form = pullRequests.form
        guard let repo = store.activeWorkingCopy, PRCreate.problem(form) == nil, !pullRequests.publishing else { return }
        guard !PullRequestStore.Source.isFake else {
            pullRequests.note = .init(text: "Not created: this is fixture data.", failed: true)
            return
        }
        pullRequests.publishing = true
        let result = await Shell.run("gh", PRCreate.arguments(form), in: repo.url, timeout: 90)
        pullRequests.publishing = false
        guard result.ok else {
            pullRequests.note = .init(text: "GitHub didn't take it: \(Self.firstLine(result.error))", failed: true)
            return
        }
        let link = result.output.split(whereSeparator: \.isNewline).last.map(String.init) ?? ""
        pullRequests.form = PRCreate.Form()
        pullRequests.filter.state = .open
        pullRequests.page = .list
        pullRequests.note = .init(text: link.isEmpty ? "Pull request created." : "Created \(link)")
        await pullRequests.load(.open, force: true)
    }

    private static func firstLine(_ text: String) -> String {
        text.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.first { !$0.isEmpty } ?? "no reason given"
    }

    // MARK: Launch actions

    func pullRequestsLaunchAction(_ name: String, _ argument: String) -> Bool {
        let model = pullRequests
        switch name {
        case "prfilter":
            showTool(.pullRequests)
            switch argument {
            case "mine": model.filter.mine.toggle()
            case "review": model.filter.reviewRequested.toggle()
            default: if let state = PullRequest.State.allCases.first(where: { $0.title.lowercased() == argument }) { model.filter.state = state }
            }
            Task { await model.load(model.filter.state) }
        case "prsearch":
            showTool(.pullRequests)
            model.filter.search = argument
        case "pr":
            // After the list has been read: the id may be short ("demo#12").
            Task { @MainActor in
                await model.load(model.filter.state)
                let all = PullRequest.State.allCases.flatMap(model.requests)
                guard let found = all.first(where: { $0.id == argument || "\($0.repoName)#\($0.number)" == argument }) else { return }
                self.showPullRequest(found.id)
            }
        case "prfile", "prconversation", "prreview", "prcheckout":
            Task { @MainActor in
                guard let details = await self.pullRequestInFront() else { return }
                switch name {
                case "prcheckout": await self.checkOutPullRequest(details)
                case "prfile":
                    // A path, a file's name, or its place in the list from 1.
                    let file = details.files.first { $0.path == argument } ?? details.files.first { ($0.path as NSString).lastPathComponent == argument }
                        ?? Int(argument).flatMap { details.files.indices.contains($0 - 1) ? details.files[$0 - 1] : nil }
                    if let file { await self.openPullRequestFile(details, path: file.path) }
                case "prconversation": self.openPullRequestConversation(details)
                default:
                    model.reviewText[details.id] = argument
                    model.scrollTarget = PullRequestStore.reviewBox
                }
            }
        case "prcreate":
            showTool(.pullRequests)
            model.note = nil
            model.page = .create
            Task { await self.preparePullRequestForm() }
        case "prdraft":
            Task { @MainActor in
                await self.preparePullRequestForm()
                await self.draftPullRequest()
            }
        default:
            return false
        }
        return true
    }

    /// The pull request last opened in the editor, once it has been read in full (launch actions wait for it).
    @MainActor
    private func pullRequestInFront() async -> PRDetails? {
        for _ in 0..<50 {
            if let id = pullRequests.selected, let details = pullRequests.details[id] { return details }
            try? await Task.sleep(nanoseconds: 100_000_000)
        }
        return nil
    }
}
