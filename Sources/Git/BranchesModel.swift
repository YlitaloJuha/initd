import AppKit

/// The Branches tool window's state for one window: the active repo's branches, remotes and worktrees, what is folded
/// out under which branch, and how the last action went. Git runs here, through `Shell.run`, only on the user's click;
/// the rules and arguments are `BranchList` and `BranchCommand` in Sources/Core.
@MainActor
final class BranchesModel: ObservableObject {
    /// What is folded out under a branch: its commits beyond the current branch, or the files that differ from it.
    enum Detail: Equatable {
        enum Kind: Equatable { case commits, files }

        case loading(Kind)
        case commits([BranchCommit], more: Bool)
        case files([FileDifference])
        case failed(Kind, String)

        var kind: Kind {
            switch self {
            case .loading(let kind), .failed(let kind, _): return kind
            case .commits: return .commits
            case .files: return .files
            }
        }
    }

    enum CommitFiles: Equatable {
        case loading
        case files([FileDifference])
        case failed(String)
    }

    /// How the last action went, in a line or two at the foot of the window.
    struct Note: Equatable {
        let text: String
        var failed = false
    }

    @Published private(set) var refs: [BranchRef] = []
    @Published private(set) var remotes: [String] = []
    @Published private(set) var worktrees: [Worktree] = []
    @Published private(set) var loaded = false
    @Published var filter = ""
    /// The selected row: a branch's ref, or a worktree's path.
    @Published var selection: String?
    /// Folded groups: "local", "remote", "worktrees", and "remote:<name>" for one remote.
    @Published var folded: Set<String> = []
    @Published private(set) var details: [String: Detail] = [:]
    /// The files a commit changed, folded out under its row in a branch's commits, by the commit's hash.
    @Published private(set) var commitFiles: [String: CommitFiles] = [:]
    /// What runs now, as "Checking out main…"; one action at a time.
    @Published private(set) var running: String?
    @Published var note: Note?

    private weak var store: WorkspaceStore?
    /// The working copy the lists were read from, so another repo's folds and notes are not carried over.
    private var shownPlace: Repo.ID?

    private init(store: WorkspaceStore) {
        self.store = store
    }

    private static var models: [ObjectIdentifier: BranchesModel] = [:]

    /// The window's model, found by its workspace: the panel and the launch actions share it.
    static func of(_ store: WorkspaceStore) -> BranchesModel {
        if let model = models[ObjectIdentifier(store)] { return model }
        let model = BranchesModel(store: store)
        models[ObjectIdentifier(store)] = model
        return model
    }

    /// Where git runs: the session's own worktree when it has one, else the repo's folder, as for Commit and Project.
    var place: Repo? { store?.activeWorkingCopy }
    /// The repo itself: whether Claude works in it, and its sessions.
    var repo: Repo? { store?.activeRepo }
    var current: BranchRef? { refs.first { $0.isCurrent } }
    /// The current branch's name, or "HEAD" on a detached one.
    var currentName: String { current?.name ?? "HEAD" }
    var localNames: Set<String> { Set(refs.filter { !$0.isRemote }.map(\.name)) }

    private var controller: MainWindowController? { store.flatMap { MainWindowController.owning(workspace: $0) } }

    /// What waits now, and why (`BranchCommand.reason`).
    func context(activity: ActivityModel? = nil, pushes: PushState = .shared) -> BranchContext {
        let activity = activity ?? controller?.activity
        return BranchContext(claudeWorking: repo.map { activity?.repos[$0.id] != nil } ?? false,
                             sessionWorktree: store?.sessionWorkingCopy != nil,
                             pushing: place.map { pushes.pushing.contains($0.id) } ?? false,
                             place: place?.url.path ?? "")
    }

    // MARK: Loading

    /// Reads branches, remotes and worktrees again, and what is folded out (the current branch may have moved).
    func reload() async {
        guard let place else {
            refs = []
            remotes = []
            worktrees = []
            details = [:]
            loaded = false
            return
        }
        async let refsResult = Shell.run("git", BranchList.refsArguments, in: place.url)
        async let remotesResult = Shell.run("git", BranchList.remotesArguments, in: place.url)
        async let treesResult = Shell.run("git", BranchList.worktreesArguments, in: place.url)
        let (refsOutput, remotesOutput, treesOutput) = await (refsResult, remotesResult, treesResult)
        guard place.id == self.place?.id else { return }
        if shownPlace != place.id {
            shownPlace = place.id
            details = [:]
            commitFiles = [:]
            selection = nil
            note = nil
        }
        remotes = BranchList.remotes(remotesOutput.output)
        refs = BranchList.refs(refsOutput.output, remotes: remotes)
        worktrees = BranchList.worktrees(treesOutput.output)
        loaded = true
        for (id, detail) in details {
            if let ref = refs.first(where: { $0.id == id }), !ref.isCurrent {
                await load(detail.kind, for: ref)
            } else {
                details[id] = nil
            }
        }
    }

    /// Folds a branch's commits or differing files out under its row, or folds them away when they are out already.
    func toggle(_ kind: Detail.Kind, for ref: BranchRef) async {
        if details[ref.id]?.kind == kind {
            details[ref.id] = nil
            return
        }
        details[ref.id] = .loading(kind)
        await load(kind, for: ref)
    }

    func fold(_ ref: BranchRef) {
        details[ref.id] = nil
    }

    private func load(_ kind: Detail.Kind, for ref: BranchRef) async {
        guard let place else { return }
        let arguments = kind == .commits ? BranchCommand.commits(of: ref.ref) : BranchCommand.compare(with: ref.ref)
        let result = await Shell.run("git", arguments, in: place.url)
        guard details[ref.id]?.kind == kind else { return } // folded away meanwhile
        guard result.ok else {
            details[ref.id] = .failed(kind, BranchList.message(result.error))
            return
        }
        switch kind {
        case .commits:
            let commits = BranchCommits.parse(result.output)
            details[ref.id] = .commits(Array(commits.prefix(BranchCommand.commitLimit)), more: commits.count > BranchCommand.commitLimit)
        case .files:
            details[ref.id] = .files(BranchList.differences(result.output))
        }
    }

    // MARK: Diffs

    /// Folds a commit's changed files out under its row, or away again. A commit never changes, so files once read
    /// are kept.
    func toggleFiles(of commit: BranchCommit) async {
        switch commitFiles[commit.hash] {
        case .files?, .loading?:
            folded.formSymmetricDifference(["commit:" + commit.hash])
            return
        case .failed?, nil:
            break
        }
        folded.remove("commit:" + commit.hash)
        commitFiles[commit.hash] = .loading
        guard let place else { return }
        let result = await Shell.run("git", BranchCommand.commitFiles(commit.hash), in: place.url)
        commitFiles[commit.hash] = result.ok ? .files(BranchList.differences(result.output)) : .failed(BranchList.message(result.error))
    }

    /// True while the commit's files are folded out.
    func showsFiles(of commit: BranchCommit) -> Bool {
        commitFiles[commit.hash] != nil && !folded.contains("commit:" + commit.hash)
    }

    /// A file as a commit changed it, against the commit's parent, in the editor.
    func openDiff(_ file: FileDifference, in commit: BranchCommit) {
        selection = "commit:\(commit.hash):\(file.path)"
        open(DiffSubject(.commit(hash: commit.hash, subject: commit.subject), file: file.path, oldFile: file.oldPath))
    }

    /// A file as the branch has it against the current branch, in the editor.
    func openDiff(_ file: FileDifference, comparing ref: BranchRef) {
        selection = "compare:\(ref.id):\(file.path)"
        open(DiffSubject(.refs(from: currentName, to: ref.name), file: file.path, oldFile: file.oldPath))
    }

    private func open(_ subject: DiffSubject) {
        guard let place else { return }
        controller?.openRevisionDiff(subject, in: place)
    }

    // MARK: Actions

    /// True when the action can run now; otherwise the foot says why it waits ("Checkout: waits while Claude works
    /// in this repo."). Double-clicking the current branch does nothing, as in JetBrains.
    private func allowed(_ action: BranchAction, _ ref: BranchRef) -> Bool {
        guard let reason = BranchCommand.reason(action, for: ref, in: context()) else { return true }
        if !(action == .checkout && ref.isCurrent) {
            note = Note(text: action.title.replacingOccurrences(of: "…", with: "") + ": " + reason.prefix(1).lowercased() + reason.dropFirst() + ".")
        }
        return false
    }

    /// A row's action, from its menu, a double-click or VoiceOver.
    func run(_ action: BranchAction, on ref: BranchRef) {
        guard allowed(action, ref) else { return }
        switch action {
        case .checkout: Task { await checkout(ref) }
        case .newBranch: askNewBranch(from: ref)
        case .showCommits: Task { await toggle(.commits, for: ref) }
        case .compare: Task { await toggle(.files, for: ref) }
        case .update: Task { await update() }
        case .push: Task { await push(ref) }
        case .rename: askRename(ref)
        case .delete: Task { await askDelete(ref) }
        }
    }

    /// Runs one git action: says it is running, then how it went, then reads everything again. `switches`: the
    /// working copy may now be on another branch (or the same one under a new name).
    private func perform(_ doing: String, switches: Bool = false, _ work: (Repo) async -> Note) async {
        guard running == nil, let place else { return }
        running = doing
        note = nil
        let outcome = await work(place)
        running = nil
        note = outcome
        await reload()
        // The toolbar's branch, the branch menu, Commit and the status bar catch up.
        controller?.branchesChanged(switched: switches && !outcome.failed)
    }

    func checkout(_ ref: BranchRef) async {
        guard allowed(.checkout, ref) else { return }
        let arguments = BranchCommand.checkout(ref, localNames: localNames)
        let target = ref.shortName // a remote branch is checked out as the local branch of its name
        await perform("Checking out \(ref.name)…", switches: true) { place in
            let result = await Shell.run("git", arguments, in: place.url)
            // git refuses when local changes are in the way; its own words say which files. Never forced.
            guard result.ok else { return Note(text: "Git didn't check out \(ref.name):\n" + BranchList.message(result.error), failed: true) }
            return Note(text: ref.isRemote && arguments.contains("--track") ? "Switched to \(target), which tracks \(ref.name)." : "Switched to \(target).")
        }
    }

    func create(_ name: String, from start: String, checkout: Bool) async {
        let checkout = checkout && newBranchCheckoutReason == nil
        await perform("Creating \(name)…", switches: checkout) { place in
            let result = await Shell.run("git", BranchCommand.create(name, from: start, checkout: checkout), in: place.url)
            guard result.ok else { return Note(text: "Git didn't create \(name):\n" + BranchList.message(result.error), failed: true) }
            return Note(text: checkout ? "Created \(name) from \(start) and switched to it." : "Created \(name) from \(start).")
        }
    }

    func rename(_ ref: BranchRef, to name: String) async {
        guard allowed(.rename, ref) else { return }
        await perform("Renaming \(ref.name)…", switches: ref.isCurrent) { place in
            let result = await Shell.run("git", BranchCommand.rename(ref.name, to: name), in: place.url)
            guard result.ok else { return Note(text: "Git didn't rename \(ref.name):\n" + BranchList.message(result.error), failed: true) }
            return Note(text: "Renamed \(ref.name) to \(name).")
        }
    }

    /// `force` only counts for an unmerged branch whose box the user ticked (`BranchCommand.delete`).
    func delete(_ ref: BranchRef, unmerged: Int, force: Bool) async {
        guard allowed(.delete, ref) else { return }
        await perform("Deleting \(ref.name)…") { place in
            let result = await Shell.run("git", BranchCommand.delete(ref.name, unmerged: unmerged, force: force), in: place.url)
            guard result.ok else { return Note(text: "Git didn't delete \(ref.name):\n" + BranchList.message(result.error), failed: true) }
            return Note(text: "Deleted \(ref.name).")
        }
        details[ref.id] = nil
    }

    /// The current branch with plain git (`GitPush`); another local branch to its upstream, without checking it out.
    func push(_ ref: BranchRef) async {
        guard allowed(.push, ref), let place, PushState.shared.begin(place.id) else { return }
        await perform("Pushing \(ref.name)…") { place in
            let outcome = ref.isCurrent ? await GitPush.run(in: place.url) : await GitPush.run(branch: ref.name, in: place.url)
            return Note(text: outcome.text, failed: !outcome.ok)
        }
        PushState.shared.end(place.id)
    }

    /// `git pull --ff-only` for the current branch: it moves on to its upstream, or git says why it can't.
    func update() async {
        guard let ref = current, allowed(.update, ref) else { return }
        await perform("Updating \(ref.name)…") { place in
            let result = await Shell.run("git", BranchCommand.update, in: place.url, timeout: 60)
            guard result.ok else { return Note(text: "Git didn't update \(ref.name):\n" + BranchList.message(result.error), failed: true) }
            return Note(text: result.output.contains("Already up to date") ? "\(ref.name) is up to date." : "Updated \(ref.name) from \(ref.upstream ?? "its upstream").")
        }
    }

    /// Fetches every remote; nothing local moves.
    func fetch() async {
        let names = remotes
        await perform("Fetching…") { place in
            let result = await Shell.run("git", BranchCommand.fetch, in: place.url, timeout: 60)
            guard result.ok else {
                await IntentFeedback.failed(.fetch)
                return Note(text: "Git didn't fetch:\n" + BranchList.message(result.error), failed: true)
            }
            return Note(text: names.isEmpty ? "This repo has no remotes to fetch from." : "Fetched from \(ListFormatter.localizedString(byJoining: names)).")
        }
    }

    // MARK: Sheets

    /// Why a new branch can't be checked out now, if it can't: it is made, and stays where it is.
    var newBranchCheckoutReason: String? {
        let context = context()
        if context.sessionWorktree { return "This session's worktree stays on its own branch." }
        return context.claudeWorking ? "Claude is working in this repo, so the branch isn't checked out." : nil
    }

    /// New branch…: from a branch's row, or from the current branch (the toolbar).
    func askNewBranch(from ref: BranchRef?) {
        guard let window = controller?.window else { return }
        let start = ref?.name ?? currentName
        let sheet = BranchSheetModel(.create(start: start), name: "", taken: localNames, checkoutReason: newBranchCheckoutReason)
        BranchSheets.present(sheet, in: window) { [weak self] sheet in
            Task { await self?.create(sheet.trimmedName, from: start, checkout: sheet.checkout) }
        }
    }

    func askRename(_ ref: BranchRef) {
        guard let window = controller?.window else { return }
        let sheet = BranchSheetModel(.rename(ref), name: ref.name, taken: localNames.subtracting([ref.name]))
        BranchSheets.present(sheet, in: window) { [weak self] sheet in
            Task { await self?.rename(ref, to: sheet.trimmedName) }
        }
    }

    /// Always asks. An unmerged branch shows the box that allows a force delete, unticked.
    func askDelete(_ ref: BranchRef) async {
        guard let window = controller?.window, let place else { return }
        let count = await Shell.run("git", BranchCommand.unmerged(ref.ref), in: place.url)
        let unmerged = Int(count.output.trimmingCharacters(in: .whitespacesAndNewlines)) ?? 0
        let sheet = BranchSheetModel(.delete(ref, unmerged: unmerged, current: currentName), name: ref.name, taken: [])
        BranchSheets.present(sheet, in: window) { [weak self] sheet in
            Task { await self?.delete(ref, unmerged: unmerged, force: sheet.force) }
        }
    }

    // MARK: Launch actions

    private var launches: Task<Void, Never>?

    /// Runs launch actions one after another: each waits for the git of the one before it.
    func enqueue(_ work: @escaping @MainActor () async -> Void) {
        let previous = launches
        launches = Task { @MainActor in
            await previous?.value
            await work()
        }
    }

    /// `-open "branchaction:<branch>|<action>"`, as the row's menu would: checkout, new (the sheet) or new=<name>
    /// (made and checked out) or branch=<name> (made only), commits, compare, rename or rename=<name>, delete (the
    /// sheet), delete=go (Delete pressed, box unticked) or delete=force (box ticked), push, update, select. Diffs:
    /// commit=<hash or n> folds a commit's files out (n counts from the newest, 1), commitfile=<hash or n>:<path>
    /// opens that file's diff in the commit, comparefile=<path> its diff against the current branch.
    func launch(_ action: String, on name: String) async {
        if !loaded { await reload() }
        guard let ref = refs.first(where: { $0.name == name }) else {
            note = Note(text: "No branch called \(name).", failed: true)
            return
        }
        let parts = action.split(separator: "=", maxSplits: 1).map(String.init)
        let value = parts.count > 1 ? parts[1] : nil
        selection = ref.id
        switch parts.first ?? "" {
        case "checkout": await checkout(ref)
        case "new": if let value { await create(value, from: ref.name, checkout: true) } else { askNewBranch(from: ref) }
        case "branch": if let value { await create(value, from: ref.name, checkout: false) } // the sheet with its box unticked
        case "commits": await toggle(.commits, for: ref)
        case "compare": await toggle(.files, for: ref)
        case "rename": if let value { await rename(ref, to: value) } else { askRename(ref) }
        case "delete":
            guard let value else { await askDelete(ref); return }
            let count = await Shell.run("git", BranchCommand.unmerged(ref.ref), in: place?.url)
            await delete(ref, unmerged: Int(count.output.trimmingCharacters(in: .whitespacesAndNewlines)) ?? 0, force: value == "force")
        case "push": await push(ref)
        case "update": await update()
        case "select": break
        case "commit": // commit=<hash, or 1 for the newest>: its files folded out under it
            if let value, let commit = await commit(value, of: ref) { await toggleFiles(of: commit) }
        case "commitfile": // commitfile=<hash or n>:<path>: that file's diff in the commit
            let bits = (value ?? "").split(separator: ":", maxSplits: 1).map(String.init)
            guard bits.count == 2, let commit = await commit(bits[0], of: ref) else { return }
            if !showsFiles(of: commit) { await toggleFiles(of: commit) }
            guard case .files(let files)? = commitFiles[commit.hash], let file = files.first(where: { $0.path == bits[1] }) else {
                note = Note(text: "\(bits[1]) isn't among commit \(commit.hash)'s files.", failed: true)
                return
            }
            openDiff(file, in: commit)
        case "comparefile": // comparefile=<path>: that file's diff, the branch against the current one
            if details[ref.id]?.kind != .files { await toggle(.files, for: ref) }
            guard case .files(let files)? = details[ref.id], let path = value, let file = files.first(where: { $0.path == path }) else {
                note = Note(text: "\(value ?? "That file") doesn't differ from \(currentName).", failed: true)
                return
            }
            openDiff(file, comparing: ref)
        default: run(BranchAction(rawValue: parts.first ?? "") ?? .checkout, on: ref)
        }
    }

    /// One of the branch's commits for a launch action, by its hash or its place (1 is the newest); its commits are
    /// folded out first.
    private func commit(_ key: String, of ref: BranchRef) async -> BranchCommit? {
        if details[ref.id]?.kind != .commits { await toggle(.commits, for: ref) }
        guard case .commits(let commits, _)? = details[ref.id] else { return nil }
        if key.count < 4, let place = Int(key), commits.indices.contains(place - 1) { return commits[place - 1] }
        if let found = commits.first(where: { $0.hash.hasPrefix(key) || key.hasPrefix($0.hash) }) { return found }
        note = Note(text: "No commit \(key) among \(ref.name)'s.", failed: true)
        return nil
    }

    /// `-open branchreport:<file>`: the groups, folds and the last note as text, for checking without a picture.
    func report() -> String {
        let groups = BranchList.groups(refs, worktrees: worktrees, remotes: remotes, filter: filter)
        var lines = ["filter: \(filter)", "local:"]
        for ref in groups.local {
            lines.append("  \(ref.isCurrent ? "*" : " ") \(ref.name) \(BranchList.aheadBehind(ref))".trimmingCharacters(in: .whitespaces))
            lines += detailLines(ref)
        }
        for remote in groups.remotes {
            lines.append("remote \(remote.name):")
            for ref in remote.branches { lines.append("    \(ref.shortName)"); lines += detailLines(ref) }
        }
        lines.append("worktrees:")
        for tree in groups.worktrees { lines.append("    \(tree.path) [\(tree.branch ?? "detached")]") }
        if let note { lines.append("note\(note.failed ? " (failed)" : ""): \(note.text)") }
        return lines.joined(separator: "\n") + "\n"
    }

    private func detailLines(_ ref: BranchRef) -> [String] {
        switch details[ref.id] {
        case .commits(let commits, _):
            return commits.flatMap { commit -> [String] in
                var lines = ["      commit \(commit.hash) \(commit.subject)"]
                if showsFiles(of: commit), case .files(let files)? = commitFiles[commit.hash] {
                    lines += files.map { "        file \($0.status) \($0.path)" }
                }
                return lines
            }
        case .files(let files): return files.map { "      file \($0.status) \($0.path)" }
        case .failed(_, let text): return ["      failed: \(text)"]
        case .loading: return ["      loading"]
        case nil: return []
        }
    }
}
