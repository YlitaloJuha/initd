import SwiftUI

struct PullRequest: Identifiable, Hashable {
    let number: Int
    let title: String
    let repo: String // owner/name
    let author: String
    let url: URL
    let updated: Date
    let body: String
    let isDraft: Bool
    let isMine: Bool

    var id: String { "\(repo)#\(number)" }
    var repoName: String { repo.split(separator: "/").last.map(String.init) ?? repo }
}

/// Open pull requests that involve you, across every repo, each with a short written summary.
/// Lists come from `gh`; summaries come from one small model call and are cached per PR update.
final class PullRequestStore: ObservableObject {
    @Published private(set) var requests: [PullRequest] = []
    @Published private(set) var overview: String?
    @Published private(set) var summaries: [String: String] = [:]
    @Published private(set) var isLoading = false
    @Published private(set) var problem: String?

    private let cache = SummaryCache.shared

    @MainActor
    func load() async {
        guard !isLoading else { return }
        isLoading = true
        problem = nil
        defer { isLoading = false }

        async let loginResult = Shell.run("gh", ["api", "user", "-q", ".login"])
        // `-prState closed` shows recently closed ones instead (useful when nothing is open).
        let state = UserDefaults.standard.string(forKey: "prState") ?? "open"
        async let listResult = Shell.run("gh", [
            "search", "prs", "--state", state, "--involves", "@me", "--limit", state == "open" ? "40" : "6",
            "--json", "number,title,repository,author,url,updatedAt,body,isDraft",
        ])
        let (login, list) = await (loginResult, listResult)
        guard list.ok, let data = list.output.data(using: .utf8),
              let rows = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]]
        else {
            problem = list.error.isEmpty ? "Could not read pull requests from gh." : list.error.trimmingCharacters(in: .whitespacesAndNewlines)
            return
        }
        let me = login.output.trimmingCharacters(in: .whitespacesAndNewlines)
        let dates = ISO8601DateFormatter()
        requests = rows.compactMap { row in
            guard let number = row["number"] as? Int, let title = row["title"] as? String,
                  let urlString = row["url"] as? String, let url = URL(string: urlString)
            else { return nil }
            let author = (row["author"] as? [String: Any])?["login"] as? String ?? ""
            let repo = (row["repository"] as? [String: Any])?["nameWithOwner"] as? String ?? ""
            return PullRequest(
                number: number, title: title, repo: repo, author: author, url: url,
                updated: (row["updatedAt"] as? String).flatMap(dates.date) ?? .distantPast,
                body: row["body"] as? String ?? "", isDraft: row["isDraft"] as? Bool ?? false, isMine: author == me
            )
        }
        .sorted { $0.updated > $1.updated }

        for request in requests { summaries[request.id] = cache.value(for: key(request)) }
        overview = cache.value(for: overviewKey)
        await summarise()
    }

    private func key(_ request: PullRequest) -> String { "pr:\(request.id)@\(request.updated.timeIntervalSince1970)" }
    private var overviewKey: String { "pr-overview:" + requests.map { key($0) }.joined(separator: ",").hashValue.description }

    @MainActor
    private func summarise() async {
        let missing = requests.filter { summaries[$0.id] == nil }.prefix(15)
        guard !missing.isEmpty || (overview == nil && !requests.isEmpty) else { return }

        let sections = requests.prefix(20).map { request in
            "### \(request.id)\nTitle: \(request.title)\nAuthor: \(request.author)\(request.isMine ? " (the reader)" : "")\(request.isDraft ? " · draft" : "")\nDescription:\n\(request.body.prefix(1200))"
        }
        let prompt = """
        Summarise these open pull requests for the person involved in them. Reply with only a JSON object. \
        For each key like "owner/repo#12", give at most two plain sentences (30 words) on what the PR changes; \
        never restate the title. Also add a key "_overview": at most two sentences on which ones need the reader first and why.

        \(sections.joined(separator: "\n\n"))
        """
        guard let answers = await Summariser.json(prompt) else { return }
        for request in requests {
            if let text = answers[request.id] as? String {
                summaries[request.id] = text
                cache.set(text, for: key(request))
            }
        }
        if let text = answers["_overview"] as? String {
            overview = text
            cache.set(text, for: overviewKey)
        }
    }
}

struct PullRequestDesk: View {
    @ObservedObject var store: PullRequestStore
    /// Start a conversation about a PR in its local repo, when there is one.
    var discuss: (PullRequest) -> Void

    @State private var filter = 0

    private var visible: [PullRequest] {
        switch filter {
        case 1: return store.requests.filter(\.isMine)
        case 2: return store.requests.filter { !$0.isMine }
        default: return store.requests
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .firstTextBaseline) {
                    Text("Pull requests").font(.title2.weight(.semibold))
                    if store.isLoading { ProgressView().controlSize(.small).padding(.leading, 4) }
                    Spacer()
                    Picker("", selection: $filter) {
                        Text("All \(store.requests.count)").tag(0)
                        Text("Yours").tag(1)
                        Text("To review").tag(2)
                    }
                    .pickerStyle(.segmented)
                    .fixedSize()
                }
                .padding(.bottom, 14)

                if let problem = store.problem {
                    Text(problem).foregroundStyle(.red).textSelection(.enabled)
                } else if let overview = store.overview {
                    Label { Text(overview).lineSpacing(3) } icon: { Image(systemName: "sparkle").foregroundStyle(.tint) }
                        .padding(12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
                        .padding(.bottom, 8)
                } else if !store.isLoading, store.requests.isEmpty {
                    Text("Nothing open that involves you.").foregroundStyle(.secondary)
                }

                ForEach(visible) { request in
                    Divider()
                    row(request)
                }
            }
            .frame(maxWidth: 760, alignment: .leading)
            .padding(.horizontal, 28)
            .padding(.vertical, 22)
            .frame(maxWidth: .infinity)
        }
        .background(Color.themeBackground)
        .tint(.themeAccent)
        .task { await store.load() }
    }

    private func row(_ request: PullRequest) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text("#\(request.number)")
                .font(.caption.monospaced())
                .foregroundStyle(.tertiary)
                .frame(width: 46, alignment: .leading)
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(request.title).fontWeight(.medium).lineLimit(1)
                    Text(request.repoName).font(.caption.monospaced()).foregroundStyle(.tertiary)
                    Text(request.isMine ? "you" : request.author).font(.caption).foregroundStyle(.secondary)
                    if request.isDraft { Text("draft").font(.caption).foregroundStyle(.secondary) }
                }
                Text(store.summaries[request.id] ?? "Summarising…")
                    .foregroundStyle(.secondary)
                    .lineSpacing(2)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            Text(request.updated, format: .relative(presentation: .named))
                .font(.caption)
                .foregroundStyle(.tertiary)
            Menu {
                Button("Open on GitHub") { NSWorkspace.shared.open(request.url) }
                Button("Ask Claude About It") { discuss(request) }
            } label: {
                Image(systemName: "ellipsis")
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
        }
        .padding(.vertical, 12)
        .contentShape(Rectangle())
        .onTapGesture(count: 2) { NSWorkspace.shared.open(request.url) }
    }
}
