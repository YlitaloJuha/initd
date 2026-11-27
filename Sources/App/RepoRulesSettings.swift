import SwiftUI

/// Settings ▸ Repos: the home repo's rules for the repos (`RepoPolicy`, in `home/initd.json`), for all repos or one.
/// A repo's own entry replaces the defaults once it is saved. Saving writes the file and leaves it uncommitted, as
/// anything else in the home repo; what every session then starts with is shown below.
struct RepoRulesSettings: View {
    @ObservedObject var store: WorkspaceStore
    /// The repo being edited; empty is the defaults for every repo.
    @State private var repoName = ""
    @State private var policy = RepoPolicy()
    @State private var forbidden = ""
    @State private var saved: String?
    @State private var seenBy: Repo.ID?

    private var file: URL? { store.home?.url.appendingPathComponent(RepoPolicy.fileName) }

    private var skillNames: [String] { store.home.map { HomeRepo.skills(in: $0.url).map(\.name) } ?? [] }

    /// Folders in the home repo, two levels down, that could be a wiki.
    private var folders: [String] {
        guard let home = store.home?.url else { return [] }
        func isFolder(_ url: URL) -> Bool { (try? url.resourceValues(forKeys: [.isDirectoryKey]))?.isDirectory == true }
        return HomeRepo.entries(in: home).filter(isFolder).flatMap { folder -> [String] in
            [folder.lastPathComponent] + HomeRepo.entries(in: folder).filter(isFolder).map { folder.lastPathComponent + "/" + $0.lastPathComponent }
        }
    }

    var body: some View {
        if let home = store.home {
            VStack(alignment: .leading, spacing: Space.l) {
                HStack(spacing: Space.s) {
                    Text("Rules for").textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                    SettingsMenu(selection: $repoName, options: [("", "All repos")] + store.repos.filter { $0.id != home.id }.map { ($0.name, $0.name) })
                        .accessibilityLabel("Rules for")
                    Spacer()
                }
                Text(repoName.isEmpty ? "Every repo follows these unless it has its own." : "Saving gives \(repoName) its own rules in place of the defaults.")
                    .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)

                group {
                    VStack(alignment: .leading, spacing: Space.xs) {
                        Text("Files no session may create or edit").textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                        TextField("", text: $forbidden, prompt: Text("For example AGENTS.md, *.local.json").foregroundStyle(Color.themeFaint))
                            .textFieldStyle(.plain)
                            .textStyle(TextStyle.mono)
                            .padding(.horizontal, Space.m)
                            .frame(height: Metric.field)
                            .background(RoundedRectangle(cornerRadius: Radius.s).fill(Color.themeBackground))
                            .overlay(RoundedRectangle(cornerRadius: Radius.s).strokeBorder(Color.themeInputBorder, lineWidth: Stroke.hairline))
                            .accessibilityLabel("Files no session may create or edit")
                        Text("Names match in any folder; a path with a slash matches from the repo's root. Refused without asking, in every permission mode.")
                            .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.horizontal, Space.l).padding(.vertical, Space.s)
                    Hairline().padding(.leading, Space.l)
                    toggle("Commit messages are short summaries", isOn: $policy.commitSummaries,
                           note: "A subject and a few plain sentences on what changed and why, no file lists. Checked after each turn; Claude rewords the last commit once if it doesn't follow.")
                }

                group {
                    VStack(alignment: .leading, spacing: Space.xs) {
                        Text("Skills sessions are told about").textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                        Toggle(isOn: Binding(get: { policy.skills == nil }, set: { policy.skills = $0 ? nil : [] })) {
                            Text("All of the home repo's skills").textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                        }
                        .toggleStyle(.checkbox)
                        if policy.skills != nil {
                            ForEach(skillNames, id: \.self) { name in
                                Toggle(isOn: Binding(get: { policy.skills?.contains(name) == true }, set: { on in
                                    var chosen = Set(policy.skills ?? [])
                                    if on { chosen.insert(name) } else { chosen.remove(name) }
                                    policy.skills = chosen.sorted()
                                })) { Text(name).textStyle(TextStyle.mono).foregroundStyle(Color.themeText) }
                                    .toggleStyle(.checkbox)
                                    .padding(.leading, Space.xl)
                            }
                        }
                        Text("From \(home.name)/skills. Skills in \(home.name)/.claude/skills reach every session through Claude Code itself.")
                            .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.horizontal, Space.l).padding(.vertical, Space.s)
                }

                group {
                    HStack {
                        Text("Wiki").textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                        Spacer()
                        SettingsMenu(selection: Binding(get: { policy.wiki ?? "" }, set: { policy.wiki = $0.isEmpty ? nil : $0 }),
                                     options: [("", "None")] + folders.map { ($0, $0) })
                            .accessibilityLabel("Wiki")
                    }
                    .padding(.horizontal, Space.l).frame(minHeight: Metric.row)
                    Hairline().padding(.leading, Space.l)
                    toggle("Sessions keep the wiki up", isOn: $policy.keepWikiUp,
                           note: "They add what they learn about the repo, a line or two at a time.")
                        .disabled(policy.wiki == nil)
                }

                HStack(spacing: Space.m) {
                    Button("Save") { save() }.buttonStyle(.flat(.primary))
                    if let saved { Text(saved).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted) }
                }

                HomeStartsWith(home: home.url, repos: store.repos, seenBy: $seenBy)
                    .padding(.top, Space.l)
            }
            .onAppear(perform: load)
            .onChange(of: repoName) { _, _ in load() }
        } else {
            VStack(alignment: .leading, spacing: Space.s) {
                Text("Repo rules live in the home repo.").textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                HomeSetupView(workspace: store)
            }
        }
    }

    private func load() {
        policy = RepoPolicy.load(file.flatMap { try? Data(contentsOf: $0) }, repo: repoName.isEmpty ? "\u{0}" : repoName)
        forbidden = policy.forbiddenFiles.joined(separator: ", ")
        saved = nil
        if seenBy == nil { seenBy = store.repos.first { $0.name == repoName }?.id }
    }

    private func save() {
        guard let file else { return }
        var policy = policy
        policy.forbiddenFiles = forbidden.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        guard let data = RepoPolicy.updating(try? Data(contentsOf: file), repo: repoName.isEmpty ? nil : repoName, with: policy) else { return }
        do {
            try data.write(to: file, options: .atomic)
            self.policy = policy
            saved = "Saved to \(store.home?.name ?? "home")/\(RepoPolicy.fileName), not committed. New sessions follow it."
        } catch {
            saved = "Couldn't save: \(error.localizedDescription)"
        }
    }

    private func group<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 0) { content() }
            .padding(.vertical, Space.xs)
            .background(RoundedRectangle(cornerRadius: Radius.l).fill(Color.themeRaised))
    }

    private func toggle(_ label: String, isOn: Binding<Bool>, note: String) -> some View {
        VStack(alignment: .leading, spacing: Space.xxs) {
            Toggle(isOn: isOn) { Text(label).textStyle(TextStyle.body).foregroundStyle(Color.themeText) }
                .toggleStyle(.checkbox)
                .frame(minHeight: Metric.row)
            Text(note).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
                .padding(.leading, Space.xl + Space.xs)
        }
        .padding(.horizontal, Space.l)
        .padding(.vertical, Space.s)
    }
}
