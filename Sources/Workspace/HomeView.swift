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
                    .frame(maxWidth: 720, alignment: .leading)
                    .padding(.horizontal, 28)
                    .padding(.vertical, 26)
                    .frame(maxWidth: .infinity)
                    .id(reload)
            } else {
                VStack(spacing: 8) {
                    Text("No home repo yet").font(.title3.weight(.semibold))
                    Text("Name a repo “home”, or select one and choose File ▸ Use Selected Repo as Home.")
                        .foregroundStyle(Color.themeMuted)
                }
                .padding(60)
                .frame(maxWidth: .infinity)
            }
        }
        .background(Color.themeBackground)
        .tint(.themeAccent)
        .onAppear { reload += 1 }
    }

    @ViewBuilder
    private func content(_ home: URL) -> some View {
        let review = HomeRepo.toReview(in: home)
        let skills = HomeRepo.skills(in: home)
        let wiki = HomeRepo.entries(in: home.appendingPathComponent("wiki")).filter { $0.pathExtension == "md" && $0.lastPathComponent != "learned.md" }

        VStack(alignment: .leading, spacing: 0) {
            Text("Home").font(.system(size: 28, weight: .semibold))
            Text("Everything that is yours rather than a project's. Sessions start from here.")
                .font(.title3)
                .foregroundStyle(Color.themeMuted)
                .padding(.top, 4)

            section("House rules", "given to every session")
            if let rules = HouseRules.file(in: home) {
                file(rules.lastPathComponent, rules)
            } else {
                create("house-rules.md", home.appendingPathComponent("house-rules.md"), "# House rules\n\n- \n")
            }

            section("Learned by Claude", review.isEmpty ? "nothing waiting" : "\(review.count) to review")
            ForEach(Array(review.prefix(6).enumerated()), id: \.offset) { _, line in
                Text("•  " + line).foregroundStyle(Color.themeText).padding(.vertical, 3)
            }
            if FileManager.default.fileExists(atPath: HomeRepo.learned(in: home).path) {
                file("wiki/learned.md", HomeRepo.learned(in: home))
            } else {
                Text("Claude adds a line here when you correct it or state a lasting preference.").foregroundStyle(Color.themeFaint).padding(.vertical, 4)
            }

            section("Skills", "\(skills.count)")
            ForEach(skills, id: \.file) { skill in file(skill.name, skill.file) }
            if skills.isEmpty { hint("Add markdown files to home/skills.") }

            section("Wiki", "\(wiki.count)")
            ForEach(wiki, id: \.self) { page in file(page.deletingPathExtension().lastPathComponent, page) }
            if wiki.isEmpty { hint("Add markdown files to home/wiki: coding standards, glossary, decisions, preferences.") }

            section("Project notes", "given to sessions in that repo")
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

    private func section(_ title: String, _ detail: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(title.uppercased()).font(.system(size: 11, weight: .bold)).kerning(0.3)
            Text(detail).font(.system(size: 11)).foregroundStyle(Color.themeMuted)
        }
        .padding(.top, 26)
        .padding(.bottom, 6)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .bottom) { Rectangle().fill(Color.themeBorder).frame(height: 1) }
    }

    private func hint(_ text: String) -> some View {
        Text(text).foregroundStyle(Color.themeFaint).padding(.vertical, 4)
    }

    private func file(_ name: String, _ url: URL) -> some View {
        Button { NotificationCenter.default.post(name: .openFile, object: url) } label: {
            HStack {
                Image(systemName: "doc.text").foregroundStyle(Color.themeFaint).frame(width: 18)
                Text(name)
                Spacer()
            }
            .padding(.vertical, 5)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func create(_ name: String, _ url: URL, _ template: String) -> some View {
        HStack {
            Image(systemName: "doc.badge.plus").foregroundStyle(Color.themeFaint).frame(width: 18)
            Text(name).foregroundStyle(Color.themeFaint)
            Spacer()
            Button("Create") {
                try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                try? template.write(to: url, atomically: true, encoding: .utf8)
                reload += 1
                NotificationCenter.default.post(name: .openFile, object: url)
            }
            .buttonStyle(.plain)
            .foregroundStyle(Color.themeAccent)
        }
        .padding(.vertical, 5)
    }
}
