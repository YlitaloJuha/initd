import SwiftUI

/// What the home repo holds. What each session is given from it is decided in one place, `SessionAssembler`.
///
///     home/
///       house-rules.md        given to every session
///       projects/<repo>.md    given to sessions in that repo
///       skills/…              listed to every session, read on demand
///       wiki/…                reference notes, read when asked, never loaded
///       wiki/learned.md       lessons you asked to remember, waiting for review (never loaded)
enum HomeRepo {
    static func projectNotes(in home: URL, for repo: String) -> URL { home.appendingPathComponent("projects/\(repo).md") }
    static func learned(in home: URL) -> URL { home.appendingPathComponent("wiki/learned.md") }

    static func entries(in folder: URL) -> [URL] {
        let items = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles])) ?? []
        return items.sorted { $0.lastPathComponent.lowercased() < $1.lastPathComponent.lowercased() }
    }

    /// A skill is a markdown file, or a folder with a SKILL.md inside.
    static func skills(in home: URL) -> [(name: String, file: URL)] {
        entries(in: home.appendingPathComponent("skills")).compactMap { item in
            if item.pathExtension == "md" { return (item.deletingPathExtension().lastPathComponent, item) }
            let inner = item.appendingPathComponent("SKILL.md")
            return FileManager.default.fileExists(atPath: inner.path) ? (item.lastPathComponent, inner) : nil
        }
    }
}

/// The home repo at a glance: what every session starts with, lessons to review, skills, reference notes and
/// per-project notes.
struct HomeView: View {
    @ObservedObject var store: WorkspaceStore
    @State private var reload = 0
    @State private var seenBy: Repo.ID?

    var body: some View {
        ScrollView {
            if let home = store.home {
                content(home.url)
                    .frame(maxWidth: Metric.readingWidth, alignment: .leading)
                    .padding(.horizontal, Metric.readingMinSide)
                    .padding(.vertical, Space.x3)
                    .frame(maxWidth: .infinity)
                    .id(reload)
            } else {
                VStack(spacing: Space.x4) {
                    HomeSetupView(workspace: store)
                        .frame(maxWidth: Metric.readingWidth, alignment: .leading)
                    VStack(alignment: .leading, spacing: 0) {
                        HomeLessons(home: nil) { reload += 1 }
                        HomeRetro(home: nil, repos: store.repos, defaultRepo: store.activeRepo?.id)
                    }
                    .frame(maxWidth: Metric.readingWidth, alignment: .leading)
                    .id(reload)
                }
                .padding(.horizontal, Metric.readingMinSide)
                .padding(.top, Space.x5)
                .frame(maxWidth: .infinity)
            }
        }
        .background(Color.themeBackground)
        .tint(Color.themeText)
        .onAppear { reload += 1 }
        .onReceive(NotificationCenter.default.publisher(for: .lessonsChanged)) { _ in reload += 1 }
    }

    /// The repos a session can start in, other than home itself, which is listed last.
    private var sessionRepos: [Repo] {
        let others = store.repos.filter { $0.id != store.home?.id }
        return others + (store.home.map { [$0] } ?? [])
    }

    @ViewBuilder
    private func content(_ home: URL) -> some View {
        let skills = HomeRepo.skills(in: home)
        let wiki = HomeRepo.entries(in: home.appendingPathComponent("wiki")).filter { $0.pathExtension == "md" && $0.lastPathComponent != "learned.md" }

        VStack(alignment: .leading, spacing: 0) {
            ScreenHeader("Home repo", subtitle: "What every Claude session in your repos is given, and what it can look up.")

            HomeStartsWith(home: home, repos: sessionRepos,
                           seenBy: Binding(get: { seenBy ?? defaultSeenBy }, set: { seenBy = $0 }))
            if HouseRules.file(in: home) == nil {
                create("house-rules.md", home.appendingPathComponent("house-rules.md"), "# House rules\n\n- \n")
            }

            HomeLessons(home: home) { reload += 1 }
            HomeRetro(home: home, repos: sessionRepos, defaultRepo: defaultSeenBy)

            section("Skills", count: skills.count)
            // A skill is Claude's own file whether it is a SKILL.md in a folder or a single markdown file.
            ForEach(skills, id: \.file) { skill in file(skill.name, skill.file, kind: FileKind.skill) }
            if skills.isEmpty { hint("Add markdown files to home/skills.") }

            section("Reference", count: wiki.count, detail: "Claude reads these when asked; they aren't loaded")
            ForEach(wiki, id: \.self) { page in file(page.deletingPathExtension().lastPathComponent, page) }
            if wiki.isEmpty { hint("Add markdown files to home/wiki: coding standards, glossary, decisions, preferences.") }

            section("Project notes", detail: "given to sessions in that repo")
            ForEach(store.repos.filter { $0.id != store.home?.id }) { repo in
                let notes = HomeRepo.projectNotes(in: home, for: repo.name)
                if FileManager.default.fileExists(atPath: notes.path) {
                    file(repo.name, notes)
                } else {
                    create(repo.name, notes, "# \(repo.name)\n\nWhat is specific to this project.\n\n- \n")
                }
            }
        }
    }

    /// The repo the "starts with" table shows first: the one you were last in, unless that is home.
    private var defaultSeenBy: Repo.ID? {
        if let active = store.activeRepo, active.id != store.home?.id { return active.id }
        return sessionRepos.first?.id
    }

    private func section(_ title: String, count: Int? = nil, detail: String? = nil) -> some View {
        HomeSection(title, count: count, detail: detail)
    }

    /// How to fill an empty section: instructions you need, so `muted`, not `faint`.
    private func hint(_ text: String) -> some View {
        Text(text).textStyle(TextStyle.body).foregroundStyle(Color.themeMuted).padding(.vertical, Space.xs)
    }

    private func icon(_ symbol: String) -> some View {
        Image(systemName: symbol).font(.system(size: IconSize.glyph)).foregroundStyle(Color.themeMuted).frame(width: IconSize.box)
    }

    /// A file to open, with its type's icon (or `kind`, when the section says more about it than the name does).
    private func file(_ name: String, _ url: URL, kind: FileKind? = nil) -> some View {
        Button { NotificationCenter.default.post(name: .openFile, object: url) } label: {
            HStack(spacing: Metric.iconGap) {
                FileIconView(kind: kind ?? FileIcon.kind(for: url, isDirectory: false))
                Text(name).textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                Spacer()
            }
            .frame(height: Metric.row)
            .flatRow(outdent: Metric.rowOutdent, radius: Radius.m)
        }
        .buttonStyle(.plain)
    }

    private func create(_ name: String, _ url: URL, _ template: String) -> some View {
        HStack(spacing: Metric.iconGap) {
            icon("doc.badge.plus")
            Text(name).textStyle(TextStyle.body).foregroundStyle(Color.themeMuted)
            Spacer()
            Button {
                try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                try? template.write(to: url, atomically: true, encoding: .utf8)
                reload += 1
                NotificationCenter.default.post(name: .openFile, object: url)
            } label: {
                Label("Create", systemImage: "plus").labelStyle(.titleAndIcon)
            }
            .buttonStyle(.flat(.ghost, .compact))
            .padding(.trailing, -Metric.buttonPadCompact)
            .tip("Create \(url.lastPathComponent) from a template and open it")
        }
        .frame(height: Metric.row)
    }
}
