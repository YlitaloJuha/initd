import SwiftUI

/// What the home repo holds besides house rules, and what of it each session is given.
///
///     home/
///       house-rules.md        given to every session
///       projects/<repo>.md    given to sessions in that repo
///       skills/…              listed to every session, read on demand
///       wiki/…                reference notes; wiki/learned.md collects what Claude has learned, for you to review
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

    /// Lines waiting under the "To review" heading of wiki/learned.md.
    static func toReview(in home: URL) -> [String] {
        guard let text = try? String(contentsOf: learned(in: home), encoding: .utf8) else { return [] }
        var collecting = false
        var lines: [String] = []
        for line in text.components(separatedBy: "\n") {
            if line.hasPrefix("#") {
                collecting = line.lowercased().contains("to review")
            } else if collecting, line.trimmingCharacters(in: .whitespaces).hasPrefix("-") {
                lines.append(String(line.trimmingCharacters(in: .whitespaces).dropFirst()).trimmingCharacters(in: .whitespaces))
            }
        }
        return lines
    }

    /// Extra instructions for a session in `repo`, beyond the house rules.
    static func sessionInstructions(home: URL, repo: String) -> [String] {
        var parts: [String] = []
        let notes = projectNotes(in: home, for: repo)
        if let text = try? String(contentsOf: notes, encoding: .utf8), !text.isEmpty {
            parts.append("Notes specific to this project, from \(notes.path):\n\n\(text.prefix(20_000))")
        }
        let names = skills(in: home)
        if !names.isEmpty {
            parts.append("The user's skills live in \(home.path)/skills: \(names.map(\.name).joined(separator: ", ")). Before a task one of them covers, read that skill's file and follow it.")
        }
        parts.append(
            "When the user corrects you or states a lasting preference, add one line to \(learned(in: home).path) under a heading "
                + "'## To review' (create the file and heading if missing): today's date, then the lesson in one sentence. "
                + "The user reviews that list; never move or delete entries yourself."
        )
        return parts
    }
}

/// The home repo at a glance: house rules, what Claude has learned, skills, wiki and per-project notes.
struct HomeView: View {
    @ObservedObject var store: WorkspaceStore
    @State private var reload = 0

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
                EmptyState(symbol: "house", title: "No home repo yet", detail: "Name a repo “home”, or select one and choose File ▸ Use Selected Repo as Home.")
                    .padding(.top, Space.x5)
            }
        }
        .background(Color.themeBackground)
        .tint(Color.themeText)
        .onAppear { reload += 1 }
    }

    @ViewBuilder
    private func content(_ home: URL) -> some View {
        let review = HomeRepo.toReview(in: home)
        let skills = HomeRepo.skills(in: home)
        let wiki = HomeRepo.entries(in: home.appendingPathComponent("wiki")).filter { $0.pathExtension == "md" && $0.lastPathComponent != "learned.md" }

        VStack(alignment: .leading, spacing: 0) {
            ScreenHeader("Home", subtitle: "Everything that is yours rather than a project's. Sessions start from here.")

            section("House rules", detail: "given to every session")
            if let rules = HouseRules.file(in: home) {
                file(rules.lastPathComponent, rules)
            } else {
                create("house-rules.md", home.appendingPathComponent("house-rules.md"), "# House rules\n\n- \n")
            }

            section("Learned by Claude", count: review.count, detail: review.isEmpty ? "nothing waiting" : "to review")
            ForEach(Array(review.prefix(6).enumerated()), id: \.offset) { _, line in
                Text("•  " + line).textStyle(TextStyle.body).foregroundStyle(Color.themeText).padding(.vertical, Space.xs)
            }
            if FileManager.default.fileExists(atPath: HomeRepo.learned(in: home).path) {
                file("wiki/learned.md", HomeRepo.learned(in: home))
            } else {
                hint("Claude adds a line here when you correct it or state a lasting preference.")
            }

            section("Skills", count: skills.count)
            // A skill is Claude's own file whether it is a SKILL.md in a folder or a single markdown file.
            ForEach(skills, id: \.file) { skill in file(skill.name, skill.file, kind: FileKind.skill) }
            if skills.isEmpty { hint("Add markdown files to home/skills.") }

            section("Wiki", count: wiki.count)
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

    private func section(_ title: String, count: Int? = nil, detail: String? = nil) -> some View {
        VStack(spacing: Space.xs) {
            SectionHeader(title, count: count, detail: detail, inset: 0)
            Hairline()
        }
        .padding(.top, Space.x3)
        .padding(.bottom, Space.xs)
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
            .help("Create \(url.lastPathComponent) from a template and open it")
        }
        .frame(height: Metric.row)
    }
}
