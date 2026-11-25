import SwiftUI

/// What changed in one repo since you last looked.
struct RepoNews: Identifiable {
    let repo: Repo
    let base: String // e.g. origin/main
    let baseSHA: String
    let newOnBase: Int // commits that landed on the base branch since last seen
    let subjects: [String]
    let behind: Int // how far your branch is behind the base
    let ahead: Int
    let uncommitted: Int

    var id: String { repo.id }
    var onBase: Bool { repo.branch.map { base.hasSuffix($0) } ?? false }
    var needsRebase: Bool { behind > 0 && !onBase }
    var hasNews: Bool { newOnBase > 0 || needsRebase }
}

/// The home screen: what needs you, what is moving and what is done, across every repo.
/// Everything here comes from local git plus one background fetch, the conversations' states and the PR desk; the
/// optional sentence on top is one cached model call.
final class CatchUpStore: ObservableObject {
    @Published private(set) var news: [RepoNews] = []
    /// The triage, decided by `Triage.screen` in Sources/Core and set by the window controller whenever a source changes.
    @Published var triage: Triage.Screen?
    @Published private(set) var summary: String?
    @Published private(set) var isLoading = false
    @Published private(set) var checked: Date?

    @MainActor
    func load(_ repos: [Repo], fetch: Bool = true) async {
        guard !isLoading, !repos.isEmpty else { return }
        isLoading = true
        news = await Self.read(repos) // local state first: instant
        if fetch {
            await withTaskGroup(of: Void.self) { group in
                for repo in repos {
                    group.addTask { _ = await Shell.run("git", ["fetch", "--quiet", "--prune"], in: repo.url, timeout: 20) }
                }
            }
            news = await Self.read(repos)
        }
        checked = Date()
        isLoading = false
        await summarise()
    }

    /// Call when the user has seen the news: next time only newer commits count.
    func markSeen() {
        for item in news where !item.baseSHA.isEmpty { UserDefaults.standard.set(item.baseSHA, forKey: Self.seenKey(item.repo)) }
    }

    private static func seenKey(_ repo: Repo) -> String { "seen:" + repo.id }

    private static func read(_ repos: [Repo]) async -> [RepoNews] {
        await withTaskGroup(of: RepoNews?.self) { group in
            for repo in repos { group.addTask { await read(repo) } }
            var all: [RepoNews] = []
            for await item in group { if let item { all.append(item) } }
            return all.sorted { ($0.hasNews ? 0 : 1, $0.repo.name.lowercased()) < ($1.hasNews ? 0 : 1, $1.repo.name.lowercased()) }
        }
    }

    private static func read(_ repo: Repo) async -> RepoNews? {
        func git(_ arguments: String...) async -> String {
            await Shell.run("git", arguments, in: repo.url).output.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        let base = await BranchController.baseBranch(of: repo)
        let baseSHA = await git("rev-parse", "--verify", "--quiet", base)
        guard !baseSHA.isEmpty else { // no commits yet: still listed, so no repo silently goes missing
            return RepoNews(repo: repo, base: "", baseSHA: "", newOnBase: 0, subjects: [], behind: 0, ahead: 0, uncommitted: 0)
        }

        var newOnBase = 0
        var subjects: [String] = []
        if let seen = UserDefaults.standard.string(forKey: seenKey(repo)), seen != baseSHA {
            newOnBase = Int(await git("rev-list", "--count", "\(seen)..\(base)")) ?? 0
            subjects = await git("log", "--format=%s", "-n", "6", "\(seen)..\(base)").split(separator: "\n").map(String.init)
        } else if UserDefaults.standard.string(forKey: seenKey(repo)) == nil {
            UserDefaults.standard.set(baseSHA, forKey: seenKey(repo)) // first sight: nothing counts as new
        }
        let counts = await git("rev-list", "--left-right", "--count", "HEAD...\(base)").split(separator: "\t").compactMap { Int($0) }
        let status = await git("status", "--porcelain")
        return RepoNews(
            repo: repo, base: base, baseSHA: baseSHA, newOnBase: newOnBase, subjects: subjects,
            behind: counts.count == 2 ? counts[1] : 0, ahead: counts.first ?? 0,
            uncommitted: status.isEmpty ? 0 : status.split(separator: "\n").count
        )
    }

    @MainActor
    private func summarise() async {
        let relevant = news.filter(\.hasNews)
        guard !relevant.isEmpty else {
            summary = nil
            return
        }
        // The key is a hash of the whole request, so it changes whenever anything the sentence is written from changes.
        let request = CatchUpSummary.request(blocks: relevant.map {
            CatchUpSummary.block(repo: $0.repo.name, branch: $0.repo.branch, base: $0.base, behind: $0.behind, subjects: $0.subjects)
        })
        if let cached = OneShotCache.shared.value(for: request.key) {
            summary = cached
            return
        }
        summary = nil // a sentence about older news would be wrong now
        guard case .success(let reply) = await OneShotRunner.run(request), let text = CatchUpSummary.answer(reply.object) else { return }
        OneShotCache.shared.set(text, for: request.key, job: request.job, model: reply.model, costUSD: reply.costUSD)
        summary = text
    }
}

/// Catch-up as triage: "Needs you" first, numbered, each row with what, why and one action; then what is moving and
/// what is done, without buttons that compete; repos with nothing to say collapse into one line.
struct CatchUpView: View {
    @ObservedObject var store: CatchUpStore
    var act: (Triage.Action) -> Void
    var refresh: () -> Void
    @State private var showAll = false
    @State private var showQuiet = false

    private var screen: Triage.Screen? { store.triage }

    private var headline: String {
        guard let screen else { return store.isLoading ? "Checking your repos…" : "Nothing to catch up on." }
        if screen.needsYou.isEmpty && store.news.isEmpty && store.isLoading { return "Checking your repos…" }
        return screen.headline
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .center, spacing: Space.s) {
                    Text(Date(), format: .dateTime.weekday(.wide).day().month(.wide))
                        .textStyle(TextStyle.caption)
                        .foregroundStyle(Color.themeMuted)
                    if store.isLoading { ProgressView().controlSize(.mini) }
                    Spacer()
                    Button("Mark as read") { store.markSeen(); refresh() }
                        .buttonStyle(.flat(.ghost, .compact))
                        .disabled(!store.news.contains { $0.newOnBase > 0 })
                        .padding(.trailing, -Metric.buttonPadCompact) // the label, not the fill, sits on the column edge
                }
                ScreenHeader(headline, subtitle: store.summary)
                    .padding(.top, Space.xs)

                if let screen {
                    sections(screen).padding(.top, Space.xxl)
                }
            }
            .frame(maxWidth: Metric.readingWidth, alignment: .leading)
            .padding(.horizontal, Metric.readingMinSide)
            .padding(.vertical, Space.x3)
            .frame(maxWidth: .infinity)
        }
        .background(Color.themeBackground)
        .tint(Color.themeText)
    }

    // MARK: Sections

    @ViewBuilder private func sections(_ screen: Triage.Screen) -> some View {
        VStack(alignment: .leading, spacing: Space.x4) {
            if !screen.needsYou.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    SectionHeader("Needs you", inset: 0)
                    let items = showAll ? screen.needsYou : screen.shown
                    ForEach(Array(items.enumerated()), id: \.element.id) { index, item in
                        Hairline()
                        needRow(item, number: index + 1)
                    }
                    if screen.more > 0 && !showAll {
                        Hairline()
                        Button("\(screen.more) more") { showAll = true }
                            .buttonStyle(.flat(.ghost, .compact))
                            .padding(.leading, -Metric.buttonPadCompact)
                            .padding(.vertical, Space.s)
                    }
                }
            }
            if !screen.moving.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    SectionHeader("Moving", inset: 0)
                    ForEach(screen.moving) { item in
                        Hairline()
                        quietRow(item)
                    }
                }
            }
            if !screen.done.isEmpty || screen.quietLine != nil || !screen.empty.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    SectionHeader("Done", inset: 0)
                    ForEach(screen.done) { item in
                        Hairline()
                        quietRow(item)
                    }
                    if let quiet = screen.quietLine {
                        Hairline()
                        quietRepos(quiet, names: screen.quiet)
                    }
                    ForEach(screen.empty, id: \.self) { name in
                        Hairline()
                        Text("\(name) has no commits yet")
                            .textStyle(TextStyle.body)
                            .foregroundStyle(Color.themeMuted)
                            .padding(.vertical, Space.l)
                    }
                }
            }
        }
    }

    /// A numbered row: what (strong), why (muted), and one action.
    private func needRow(_ item: Triage.Item, number: Int) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.l) {
            Text("\(number)")
                .textStyle(TextStyle.body.monospaced)
                .foregroundStyle(Color.themeAccent)
                .frame(width: Space.x3, alignment: .leading)
                .accessibilityHidden(true)
            texts(item)
            Spacer(minLength: Space.m)
            if let action = item.action { button(action, for: item) }
        }
        .padding(.vertical, Space.l)
        .accessibilityElement(children: .contain)
    }

    /// A row in Moving or Done: what and why, with a ghost Open that does not compete with Needs you.
    private func quietRow(_ item: Triage.Item) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.l) {
            texts(item)
            Spacer(minLength: Space.m)
            if let action = item.action {
                Button(action.label) { act(action) }
                    .buttonStyle(.flat(.ghost, .compact))
                    .padding(.trailing, -Metric.buttonPadCompact)
                    .accessibilityHint(item.title)
            }
        }
        .padding(.vertical, Space.l)
    }

    private func texts(_ item: Triage.Item) -> some View {
        VStack(alignment: .leading, spacing: Space.xxs) {
            Text(item.title)
                .textStyle(TextStyle.body.weight(.semibold))
                .foregroundStyle(Color.themeText)
                .lineLimit(2)
            if !item.why.isEmpty {
                Text(item.why)
                    .textStyle(TextStyle.callout)
                    .foregroundStyle(Color.themeMuted)
                    .lineLimit(2)
            }
        }
    }

    /// The row's one action. Rebase is Claude's work, so it carries the Claude mark.
    private func button(_ action: Triage.Action, for item: Triage.Item) -> some View {
        Button { act(action) } label: {
            HStack(spacing: Space.xs) {
                if case .rebase = action { ClaudeMark() }
                Text(action.label)
            }
        }
        .buttonStyle(.flat(.secondary, .compact))
        .accessibilityLabel(action.label)
        .accessibilityHint(item.title)
    }

    private func quietRepos(_ line: String, names: [String]) -> some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            Button { showQuiet.toggle() } label: {
                HStack(spacing: Space.s) {
                    Image(systemName: "chevron.right")
                        .font(.system(size: IconSize.small, weight: .semibold))
                        .rotationEffect(.degrees(showQuiet ? 90 : 0))
                        .frame(width: IconSize.small)
                    Text(line).textStyle(TextStyle.body)
                }
                .foregroundStyle(Color.themeMuted)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(showQuiet ? "Hide quiet repos" : "Show quiet repos")
            if showQuiet {
                Text(names.joined(separator: ", "))
                    .textStyle(TextStyle.callout)
                    .foregroundStyle(Color.themeMuted)
                    .padding(.leading, IconSize.small + Space.s)
            }
        }
        .padding(.vertical, Space.l)
    }
}
