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
                HStack(alignment: .firstTextBaseline) {
                    Text("Team").font(.system(size: 28, weight: .semibold))
                    if store.isLoading { ProgressView().controlSize(.small).padding(.leading, 6) }
                }
                Text("What colleagues are working on, from their branches on the remotes.")
                    .font(.title3)
                    .foregroundStyle(Color.themeMuted)
                    .padding(.top, 4)

                if store.loaded, store.people.isEmpty {
                    Text("No branches by other people on any remote.").foregroundStyle(Color.themeFaint).padding(.top, 24)
                }

                ForEach(store.people, id: \.name) { person in
                    HStack(alignment: .firstTextBaseline) {
                        Text(person.name.uppercased()).font(.system(size: 11, weight: .bold)).kerning(0.3)
                        Text("\(person.branches.count) \(person.branches.count == 1 ? "branch" : "branches")")
                            .font(.system(size: 11))
                            .foregroundStyle(Color.themeMuted)
                    }
                    .padding(.top, 26)
                    .padding(.bottom, 6)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .overlay(alignment: .bottom) { Rectangle().fill(Color.themeBorder).frame(height: 1) }

                    ForEach(person.branches) { item in
                        Button { open(item) } label: {
                            VStack(alignment: .leading, spacing: 3) {
                                Text(item.summary).foregroundStyle(Color.themeText).fixedSize(horizontal: false, vertical: true)
                                HStack(spacing: 8) {
                                    Image(systemName: "lock").font(.system(size: 9))
                                    Text(item.repo.name)
                                    Text(item.branch.shortName).font(.system(size: 11, design: .monospaced))
                                    Text(item.branch.age)
                                }
                                .font(.system(size: 11))
                                .foregroundStyle(Color.themeFaint)
                            }
                            .padding(.vertical, 8)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .frame(maxWidth: 720, alignment: .leading)
            .padding(.horizontal, 28)
            .padding(.vertical, 26)
            .frame(maxWidth: .infinity)
        }
        .background(Color.themeBackground)
        .tint(.themeAccent)
    }
}
