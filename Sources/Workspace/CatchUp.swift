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

/// The home screen: what landed while you were away and what that means for your work.
/// Everything here comes from local git plus one background fetch; the optional sentence on top is one cached model call.
final class CatchUpStore: ObservableObject {
    @Published private(set) var news: [RepoNews] = []
    @Published private(set) var summary: String?
    @Published private(set) var isLoading = false
    @Published private(set) var checked: Date?

    private let cache = SummaryCache.shared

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
        let key = "catchup:" + relevant.map { "\($0.repo.name)@\($0.baseSHA):\($0.behind)" }.joined(separator: ",")
        if let cached = cache.value(for: key) {
            summary = cached
            return
        }
        let sections = relevant.map { item in
            "### \(item.repo.name) (your branch: \(item.repo.branch ?? "?"), \(item.behind) behind \(item.base))\nNew on \(item.base):\n" + item.subjects.joined(separator: "\n")
        }
        let prompt = """
        A developer just opened their workspace. In at most two plain sentences (40 words), say what landed while they were \
        away and what it means for their own branches. No lists, no preamble.

        \(sections.joined(separator: "\n\n"))
        """
        if let text = await Summariser.text(prompt) {
            cache.set(text, for: key)
            summary = text
        }
    }
}

struct CatchUpView: View {
    @ObservedObject var store: CatchUpStore
    @ObservedObject var activity: ActivityModel
    var open: (Repo) -> Void
    var rebase: (RepoNews) -> Void
    var refresh: () -> Void

    private var waiting: Int { activity.repos.values.filter { $0 }.count }
    private var needing: Int { store.news.filter(\.needsRebase).count + waiting }

    private var headline: String {
        if store.news.isEmpty { return store.isLoading ? "Checking your repos…" : "Nothing to catch up on." }
        switch needing {
        case 0: return "All quiet. Nothing needs you."
        case 1: return "One thing needs you."
        default: return "\(needing) things need you."
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .firstTextBaseline) {
                    Text(Date(), format: .dateTime.weekday(.wide).day().month(.wide))
                        .font(.caption)
                        .textCase(.uppercase)
                        .foregroundStyle(.secondary)
                    if store.isLoading { ProgressView().controlSize(.mini).padding(.leading, 4) }
                    Spacer()
                    Button("Mark as Read") { store.markSeen(); refresh() }
                        .buttonStyle(.plain)
                        .foregroundStyle(Color.themeMuted)
                        .disabled(!store.news.contains { $0.newOnBase > 0 })
                }
                Text(headline)
                    .font(.system(size: 28, weight: .semibold))
                    .padding(.top, 6)
                if let summary = store.summary {
                    Text(summary)
                        .font(.title3)
                        .foregroundStyle(.secondary)
                        .lineSpacing(4)
                        .padding(.top, 8)
                }

                VStack(spacing: 0) {
                    ForEach(store.news) { item in
                        Divider()
                        row(item)
                    }
                }
                .padding(.top, 20)
            }
            .frame(maxWidth: 720, alignment: .leading)
            .padding(.horizontal, 28)
            .padding(.vertical, 26)
            .frame(maxWidth: .infinity)
        }
        .background(Color.themeBackground)
        .tint(.themeAccent)
    }

    private func detail(_ item: RepoNews) -> String {
        if item.baseSHA.isEmpty { return "No commits yet" }
        var parts: [String] = []
        if item.newOnBase > 0 { parts.append("\(item.newOnBase) new on \(item.base)") }
        if item.needsRebase { parts.append("\(item.repo.branch ?? "your branch") is \(item.behind) behind") }
        if item.ahead > 0, !item.onBase { parts.append("\(item.ahead) of yours not merged") }
        if item.uncommitted > 0 { parts.append("\(item.uncommitted) uncommitted") }
        return parts.isEmpty ? "Up to date" : parts.joined(separator: " · ")
    }

    private func row(_ item: RepoNews) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Circle()
                .fill(item.needsRebase ? Color.themeAccent : Color.clear)
                .frame(width: 6, height: 6)
            Text(item.repo.name)
                .fontWeight(.medium)
                .frame(width: 170, alignment: .leading)
                .lineLimit(1)
            VStack(alignment: .leading, spacing: 3) {
                Text(detail(item)).foregroundStyle(item.hasNews ? .primary : .secondary)
                if activity.repos[item.repo.id] == true {
                    Text("Claude is waiting for you").font(.callout).foregroundStyle(.tint)
                }
                ForEach(item.subjects.prefix(3), id: \.self) { subject in
                    Text(subject).font(.callout).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            Spacer(minLength: 8)
            if item.needsRebase {
                Button("Rebase") { rebase(item) }
            }
            Button("Open") { open(item.repo) }
                .buttonStyle(.borderless)
        }
        .padding(.vertical, 11)
    }
}
