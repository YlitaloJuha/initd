import SwiftUI

/// One colleague's branch in one repo.
struct TeamBranch: Identifiable {
    let repo: Repo
    let branch: Branch
    let summary: String
    var id: String { repo.id + branch.ref }
}

/// What teammates are doing: their branches across every repo, each as one line instead of a diff.
final class TeamStore: ObservableObject {
    @Published private(set) var people: [(name: String, branches: [TeamBranch])] = []
    @Published private(set) var isLoading = false
    @Published private(set) var loaded = false

    @MainActor
    func load(_ repos: [Repo]) async {
        guard !isLoading else { return }
        isLoading = true
        var found: [(Repo, [Branch])] = []
        for repo in repos {
            let (_, theirs) = await BranchController.load(repo)
            if !theirs.isEmpty { found.append((repo, theirs)) }
        }
        publish(found, summaries: [:]) // commit subjects first, right away
        loaded = true
        // Summaries by repo, then by branch ref: the same ref can exist in two repos.
        var summaries: [Repo.ID: [String: String]] = [:]
        for (repo, branches) in found { summaries[repo.id] = await BranchController.summarise(branches, in: repo) }
        publish(found, summaries: summaries) // then the written summaries
        isLoading = false
    }

    @MainActor
    private func publish(_ found: [(Repo, [Branch])], summaries: [Repo.ID: [String: String]]) {
        let all = found.flatMap { repo, branches in
            branches.map { TeamBranch(repo: repo, branch: $0, summary: summaries[repo.id]?[$0.ref] ?? $0.subject) }
        }
        people = Dictionary(grouping: all, by: { $0.branch.author })
            .map { (name: $0.key, branches: $0.value) }
            .sorted { $0.name.lowercased() < $1.name.lowercased() }
    }
}

struct TeamView: View {
    @ObservedObject var store: TeamStore
    /// Open a colleague's branch read-only.
    var open: (TeamBranch) -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                ScreenHeader(title: "Team", subtitle: "What colleagues are working on, from their branches on the remotes.") {
                    if store.isLoading { ProgressView().controlSize(.small) }
                }

                if store.loaded, store.people.isEmpty {
                    Text("No branches by other people on any remote. Branches your teammates push appear here, one line each.")
                        .textStyle(TextStyle.body)
                        .foregroundStyle(Color.themeMuted)
                        .padding(.top, Space.x3)
                }

                ForEach(store.people, id: \.name) { person in
                    VStack(spacing: Space.xs) {
                        SectionHeader(person.name, count: person.branches.count, inset: 0)
                        Hairline()
                    }
                    .padding(.top, Space.x3)
                    .padding(.bottom, Space.xs)

                    ForEach(person.branches) { item in
                        Button { open(item) } label: {
                            VStack(alignment: .leading, spacing: Space.xxs) {
                                Text(item.summary)
                                    .textStyle(TextStyle.body)
                                    .foregroundStyle(Color.themeText)
                                    .fixedSize(horizontal: false, vertical: true)
                                HStack(spacing: Space.m) {
                                    Image(systemName: "lock").font(.system(size: IconSize.small))
                                    Text(item.repo.name).textStyle(TextStyle.caption)
                                    Text(item.branch.shortName).textStyle(TextStyle.mono)
                                    Text(item.branch.age).textStyle(TextStyle.caption)
                                }
                                .foregroundStyle(Color.themeMuted)
                            }
                            .padding(.vertical, Space.m)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .flatRow(outdent: Metric.rowOutdent, radius: Radius.m)
                        }
                        .buttonStyle(.plain)
                        .help("Open \(item.branch.shortName) read-only")
                    }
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
}
