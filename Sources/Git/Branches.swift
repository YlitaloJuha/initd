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

/// The branch dropdown in the toolbar: your branches on top, colleagues' below as read-only.
@MainActor
final class BranchController: NSObject, NSMenuDelegate {
    var onSwitched: (() -> Void)?
    var onViewReadOnly: ((Branch) -> Void)?
    var onViewOwn: (() -> Void)?

    let toolbarItem: NSMenuToolbarItem
    private var repo: Repo?
    private var mine: [Branch] = []
    private var theirs: [Branch] = []
    private var viewing: Branch?
    private let summaries = SummaryCache.shared

    init(identifier: NSToolbarItem.Identifier) {
        toolbarItem = NSMenuToolbarItem(itemIdentifier: identifier)
        super.init()
        toolbarItem.label = "Branch"
        toolbarItem.toolTip = "Switch branch, or look at a colleague's"
        toolbarItem.image = NSImage(systemSymbolName: "arrow.triangle.branch", accessibilityDescription: "Branch")
        toolbarItem.showsIndicator = true
        toolbarItem.isBordered = false
        let menu = NSMenu()
        menu.delegate = self
        menu.autoenablesItems = false
        toolbarItem.menu = menu
        updateTitle()
    }

    func show(_ repo: Repo?) {
        guard repo?.id != self.repo?.id || repo?.branch != self.repo?.branch else { return }
        self.repo = repo
        viewing = nil
        mine = []
        theirs = []
        updateTitle()
        reload()
    }

    /// Call after leaving a read-only branch by other means.
    func clearViewing() {
        viewing = nil
        updateTitle()
    }

    private func updateTitle() {
        toolbarItem.title = viewing?.shortName ?? repo?.branch ?? "No branch"
        toolbarItem.image = NSImage(systemSymbolName: viewing == nil ? "arrow.triangle.branch" : "lock", accessibilityDescription: nil)
        toolbarItem.isEnabled = repo != nil
    }

    func popUp(in window: NSWindow?) {
        guard let view = window?.contentView else { return }
        toolbarItem.menu.popUp(positioning: nil, at: NSPoint(x: 250, y: view.bounds.height - 44), in: view)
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
            await Self.summarise(theirs, in: repo)
            if repo.id == self.repo?.id { self.rebuild() }
        }
    }

    static func load(_ repo: Repo) async -> ([Branch], [Branch]) {
        let format = ["%(refname)", "%(authorname)", "%(authoremail:trim)", "%(committerdate:relative)", "%(subject)", "%(objectname:short)", "%(HEAD)"].joined(separator: "%09")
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
        let menu = toolbarItem.menu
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
            let summary = summaries.value(for: summaryKey(branch)) ?? branch.subject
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
        guard let item = toolbarItem.menu.items.first(where: { ($0.representedObject as? Branch)?.shortName == name }), let action = item.action else { return }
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

    nonisolated static func summaryKey(_ branch: Branch, in repo: Repo) -> String {
        "branch:\(repo.id):\(branch.name)@\(branch.sha)"
    }

    private func summaryKey(_ branch: Branch) -> String {
        "branch:\(repo?.id ?? ""):\(branch.name)@\(branch.sha)"
    }

    /// One short model call for all colleague branches that have no cached summary yet.
    static func summarise(_ branches: [Branch], in repo: Repo) async {
        let summaries = SummaryCache.shared
        let missing = branches.filter { summaries.value(for: summaryKey($0, in: repo)) == nil }.prefix(8)
        guard !missing.isEmpty else { return }

        let base = await baseBranch(of: repo)
        var sections: [String] = []
        for branch in missing {
            let log = await Shell.run("git", ["log", "--format=%s", "-n", "12", "\(base)..\(branch.name)"], in: repo.url)
            let stat = await Shell.run("git", ["diff", "--stat", "\(base)...\(branch.name)"], in: repo.url)
            let files = stat.output.split(separator: "\n").suffix(12).joined(separator: "\n")
            sections.append("### \(branch.shortName)\nCommits:\n\(log.output)\nFiles:\n\(files)")
        }
        let prompt = """
        For each git branch below, write one plain sentence (max 14 words) saying what the branch does, for a teammate \
        skimming a list. Do not repeat the branch name inside the sentence. Reply with only a JSON object whose keys are the branch names exactly as given in the headings.

        \(sections.joined(separator: "\n\n"))
        """
        guard let answers = await Summariser.json(prompt) else { return }
        for branch in missing {
            // Be lenient about how the model spelled the key.
            let match = answers.first { $0.key == branch.shortName || $0.key.hasSuffix(branch.shortName) }
            if let text = match?.value as? String { summaries.set(text, for: summaryKey(branch, in: repo)) }
        }
    }

    static func baseBranch(of repo: Repo) async -> String {
        let head = await Shell.run("git", ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"], in: repo.url)
        let name = head.output.trimmingCharacters(in: .whitespacesAndNewlines)
        if head.ok, !name.isEmpty { return name }
        let main = await Shell.run("git", ["rev-parse", "--verify", "--quiet", "main"], in: repo.url)
        return main.ok ? "main" : "master"
    }
}

/// Small, cheap model calls for summaries. Results are cached on disk so nothing is asked twice.
enum Summariser {
    static func text(_ prompt: String) async -> String? {
        // No tools, no MCP servers, no skills: a plain text-in, text-out call that cannot stall on a permission.
        let arguments = [
            "-p", "--model", "haiku", "--tools", "", "--strict-mcp-config", "--disable-slash-commands",
            "--system-prompt", "You write short, plain summaries for a developer. Reply with only what is asked for.",
        ]
        let result = await Shell.run("claude", arguments, in: FileManager.default.temporaryDirectory, input: prompt, timeout: 90)
        let text = result.output.trimmingCharacters(in: .whitespacesAndNewlines)
        return result.ok && !text.isEmpty ? text : nil
    }

    static func json(_ prompt: String) async -> [String: Any]? {
        guard let text = await text(prompt),
              let start = text.firstIndex(of: "{"), let end = text.lastIndex(of: "}"),
              let data = String(text[start...end]).data(using: .utf8)
        else { return nil }
        return try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    }
}

final class SummaryCache {
    static let shared = SummaryCache()

    private var values: [String: String]
    private let url: URL

    private init() {
        let folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("initd")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        url = folder.appendingPathComponent("summaries.json")
        values = (try? JSONDecoder().decode([String: String].self, from: Data(contentsOf: url))) ?? [:]
    }

    func value(for key: String) -> String? { values[key] }

    func set(_ value: String, for key: String) {
        values[key] = value
        if let data = try? JSONEncoder().encode(values) { try? data.write(to: url, options: .atomic) }
    }
}
