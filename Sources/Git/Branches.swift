import AppKit

struct Branch: Hashable {
    let ref: String // refs/heads/x or refs/remotes/origin/x
    let author: String
    let authorEmail: String
    let age: String
    let subject: String
    let sha: String
    let isCurrent: Bool

    var isRemote: Bool { ref.hasPrefix("refs/remotes/") }
    /// `feat/x` for a local branch, `origin/feat/x` for a remote one.
    var name: String { String(ref.dropFirst(isRemote ? "refs/remotes/".count : "refs/heads/".count)) }
    /// The name without the remote, used to match a remote branch to its local copy.
    var shortName: String { isRemote ? name.split(separator: "/", maxSplits: 1).dropFirst().joined(separator: "/") : name }
}

/// The branch menu, opened from the status bar: your branches on top, colleagues' below as read-only.
@MainActor
final class BranchController: NSObject, NSMenuDelegate {
    var onSwitched: (() -> Void)?
    var onViewReadOnly: ((Branch) -> Void)?
    var onViewOwn: (() -> Void)?
    /// The branch on show changed, or you started or stopped looking at a colleague's: the status bar redraws.
    var onChange: (() -> Void)?

    let menu = NSMenu()
    private var repo: Repo?
    private var mine: [Branch] = []
    private var theirs: [Branch] = []
    private var viewing: Branch?
    /// Written summaries of colleagues' branches, by ref, for the repo on show.
    private var summaries: [String: String] = [:]

    /// What the status bar shows: the colleague's branch you are looking at, else the repo's own; nil without a repo.
    var title: String? { viewing?.shortName ?? repo?.branch }
    var isViewingReadOnly: Bool { viewing != nil }

    override init() {
        super.init()
        menu.delegate = self
        menu.autoenablesItems = false
    }

    func show(_ repo: Repo?) {
        guard repo?.id != self.repo?.id || repo?.branch != self.repo?.branch else { return }
        self.repo = repo
        viewing = nil
        mine = []
        theirs = []
        summaries = [:]
        updateTitle()
        reload()
    }

    /// Call after leaving a read-only branch by other means.
    func clearViewing() {
        viewing = nil
        updateTitle()
    }

    private func updateTitle() {
        onChange?()
    }

    /// Opens the menu above a status bar item.
    func popUp(above view: NSView) {
        guard repo != nil else { return }
        rebuild()
        menu.popUp(above: view)
    }

    /// Opens the menu below the toolbar's branch widget.
    func popUp(below view: NSView) {
        guard repo != nil else { return }
        rebuild()
        menu.popUp(below: view)
    }

    /// Opens the menu near the bottom left of the window, where the status bar's branch item is.
    func popUp(in window: NSWindow?) {
        guard repo != nil, let view = window?.contentView else { return }
        rebuild()
        menu.popUp(positioning: nil, at: NSPoint(x: Space.m, y: Metric.statusBar + menu.size.height), in: view)
    }

    // MARK: Loading

    func reload() {
        guard let repo else { return }
        Task { @MainActor in
            let (mine, theirs) = await Self.load(repo)
            guard repo.id == self.repo?.id else { return }
            self.mine = mine
            self.theirs = theirs
            self.rebuild()
            let summaries = await Self.summarise(theirs, in: repo)
            guard repo.id == self.repo?.id else { return }
            self.summaries = summaries
            self.rebuild()
        }
    }

    static func load(_ repo: Repo) async -> ([Branch], [Branch]) {
        // The full SHA: a short one can become ambiguous, and summaries are looked up by what the branch holds.
        let format = ["%(refname)", "%(authorname)", "%(authoremail:trim)", "%(committerdate:relative)", "%(subject)", "%(objectname)", "%(HEAD)"].joined(separator: "%09")
        async let refsResult = Shell.run("git", ["for-each-ref", "--sort=-committerdate", "--format=\(format)", "refs/heads", "refs/remotes"], in: repo.url)
        async let emailResult = Shell.run("git", ["config", "user.email"], in: repo.url)
        let (refs, email) = await (refsResult, emailResult)
        let myEmail = email.output.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()

        let all: [Branch] = refs.output.split(separator: "\n").compactMap { line in
            let f = line.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
            guard f.count >= 7, !f[0].hasSuffix("/HEAD") else { return nil }
            return Branch(ref: f[0], author: f[1], authorEmail: f[2].lowercased(), age: f[3], subject: f[4], sha: f[5], isCurrent: f[6] == "*")
        }
        let local = all.filter { !$0.isRemote }
        let localNames = Set(local.map(\.name))
        let remoteOnly = all.filter { $0.isRemote && !localNames.contains($0.shortName) }
        let mine = local + remoteOnly.filter { !myEmail.isEmpty && $0.authorEmail == myEmail }
        let theirs = remoteOnly.filter { myEmail.isEmpty || $0.authorEmail != myEmail }
        return (mine, Array(theirs.prefix(30)))
    }

    // MARK: Menu

    func menuNeedsUpdate(_ menu: NSMenu) {
        rebuild()
        reload() // refresh in the background; the menu shows what is cached right away
    }

    private func rebuild() {
        menu.removeAllItems()

        menu.addItem(.sectionHeader(title: "Yours"))
        for branch in mine {
            let item = NSMenuItem(title: branch.name, action: #selector(pickOwn(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = branch
            item.state = branch.isCurrent && viewing == nil ? .on : .off
            item.subtitle = branch.isRemote ? "On the remote only · \(branch.age)" : "\(branch.age) · \(branch.subject)"
            menu.addItem(item)
        }
        if mine.isEmpty { menu.addItem(disabled("Loading…")) }

        menu.addItem(.separator())
        menu.addItem(.sectionHeader(title: "Colleagues · read-only"))
        for branch in theirs {
            let item = NSMenuItem(title: branch.shortName, action: #selector(pickTheirs(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = branch
            item.image = NSImage(systemSymbolName: "lock", accessibilityDescription: "Read-only")
            item.state = viewing == branch ? .on : .off
            let summary = summaries[branch.ref] ?? branch.subject
            item.subtitle = "\(branch.author) · \(branch.age) · \(summary)"
            menu.addItem(item)
        }
        if theirs.isEmpty { menu.addItem(disabled("No other branches on the remote")) }
    }

    private func disabled(_ title: String) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.isEnabled = false
        return item
    }

    /// Picks a branch by name, as if chosen from the menu (launch option `-open switch:<branch>`).
    func pick(named name: String) {
        guard let item = menu.items.first(where: { ($0.representedObject as? Branch)?.shortName == name }), let action = item.action else { return }
        NSApp.sendAction(action, to: self, from: item)
    }

    @objc private func pickOwn(_ sender: NSMenuItem) {
        guard let branch = sender.representedObject as? Branch, let repo else { return }
        if branch.isCurrent {
            viewing = nil
            updateTitle()
            onViewOwn?()
            return
        }
        Task { @MainActor in
            let result = await Shell.run("git", ["switch", branch.shortName], in: repo.url)
            if result.ok {
                self.viewing = nil
                self.onSwitched?()
                self.onViewOwn?()
            } else {
                let alert = NSAlert()
                alert.messageText = "Could not switch to \(branch.shortName)"
                alert.informativeText = result.error.trimmingCharacters(in: .whitespacesAndNewlines)
                alert.runModal()
            }
        }
    }

    @objc private func pickTheirs(_ sender: NSMenuItem) {
        guard let branch = sender.representedObject as? Branch else { return }
        viewing = branch
        updateTitle()
        onViewReadOnly?(branch)
    }

    // MARK: Summaries

    /// Each branch's data for the model, by repo, branch, branch SHA and base SHA. The data follows from those
    /// alone, so git is asked for it once per launch.
    private static var items: [String: ItemsJob.Item] = [:]

    /// Written summaries of colleagues' branches, by ref. A branch whose data was summarised before is answered from
    /// the cache; the rest (up to eight) share one model call. An answer only ever goes to the branch it names exactly.
    static func summarise(_ branches: [Branch], in repo: Repo) async -> [String: String] {
        guard !branches.isEmpty else { return [:] }
        let base = await baseBranch(of: repo)
        let baseSHA = await Shell.run("git", ["rev-parse", "--verify", "--quiet", base + "^{commit}"], in: repo.url)
            .output.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !baseSHA.isEmpty else { return [:] }

        let job = BranchSummaries.job
        var found: [String: String] = [:]
        var missing: [(ref: String, item: ItemsJob.Item, key: String)] = []
        for branch in branches {
            guard let item = await item(for: branch, base: baseSHA, in: repo) else { continue }
            let key = job.key(item)
            if let text = OneShotCache.shared.value(for: key) {
                found[branch.ref] = text
            } else if !OneShotRunner.recentlyFailed(key) {
                missing.append((branch.ref, item, key))
            }
        }
        let batch = Array(missing.prefix(8))
        guard !batch.isEmpty, case .success(let reply) = await OneShotRunner.run(job.request(batch.map(\.item))) else { return found }

        let answers = job.answers(reply.object, for: batch.map(\.item))
        let share = reply.costUSD.map { $0 / Double(batch.count) }
        for entry in batch {
            if let text = answers[entry.item.name] {
                OneShotCache.shared.set(text, for: entry.key, job: job.job, model: reply.model, costUSD: share)
                found[entry.ref] = text
            } else {
                OneShotRunner.markFailed(entry.key) // left out of the answer: not asked for again straight away
            }
        }
        return found
    }

    private static func item(for branch: Branch, base: String, in repo: Repo) async -> ItemsJob.Item? {
        let memo = [repo.id, branch.name, branch.sha, base].joined(separator: "\u{1F}")
        if let item = items[memo] { return item }
        // By SHA, not by name: the data must be exactly what the memo says it is.
        let log = await Shell.run("git", ["log", "--format=%s", "-n", "12", "\(base)..\(branch.sha)"], in: repo.url)
        let stat = await Shell.run("git", ["diff", "--stat", "\(base)...\(branch.sha)"], in: repo.url)
        guard log.ok, stat.ok else { return nil }
        let files = stat.output.split(separator: "\n").suffix(12).joined(separator: "\n")
        let item = BranchSummaries.item(name: branch.name, commits: log.output, files: files)
        items[memo] = item
        return item
    }

    static func baseBranch(of repo: Repo) async -> String {
        let head = await Shell.run("git", ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"], in: repo.url)
        let name = head.output.trimmingCharacters(in: .whitespacesAndNewlines)
        if head.ok, !name.isEmpty { return name }
        let main = await Shell.run("git", ["rev-parse", "--verify", "--quiet", "main"], in: repo.url)
        return main.ok ? "main" : "master"
    }
}
