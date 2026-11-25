import SwiftUI

/// A section of the Home screen: a header and a rule, spaced like the rest of the document.
struct HomeSection<Trailing: View>: View {
    let title: String
    var count: Int?
    var detail: String?
    @ViewBuilder var trailing: () -> Trailing

    var body: some View {
        VStack(spacing: Space.xs) {
            HStack(spacing: Space.s) {
                SectionHeader(title, count: count, detail: detail, inset: 0)
                trailing()
            }
            Hairline()
        }
        .padding(.top, Space.x3)
        .padding(.bottom, Space.xs)
    }
}

extension HomeSection where Trailing == EmptyView {
    init(_ title: String, count: Int? = nil, detail: String? = nil) {
        self.init(title: title, count: count, detail: detail) { EmptyView() }
    }
}

/// "What every session starts with": each part a session in one repo is given, with the file it comes from (a click
/// opens it in the reader) and its size. Built by the same `SessionAssembler` call that launches sessions, so what it
/// shows is what is sent.
struct HomeStartsWith: View {
    let home: URL
    let repos: [Repo]
    @Binding var seenBy: Repo.ID?

    private var repo: Repo? { repos.first { $0.id == seenBy } ?? repos.first }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HomeSection(title: "What every session starts with") {
                if repos.count > 1 {
                    Text("as seen by").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                    SettingsMenu(selection: Binding(get: { repo?.id ?? "" }, set: { seenBy = $0 }),
                                 options: repos.map { ($0.id, $0.name) })
                        .accessibilityLabel("as seen by")
                }
            }
            if let repo { table(for: repo) }
        }
    }

    @ViewBuilder
    private func table(for repo: Repo) -> some View {
        let inputs = SessionSources.inputs(repo: repo.url, home: home)
        let prompt = SessionAssembler.prompt(inputs)
        let native = inputs.loadedByClaudeCode
        let tokens = prompt.approxTokens + native.reduce(0) { $0 + SessionAssembler.approxTokens($1.text.count) }

        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: Space.xl, verticalSpacing: 0) {
            // A skills folder is not a file to read: its skills are listed one by one further down.
            ForEach(Array(prompt.parts.enumerated()), id: \.offset) { _, part in
                if part.kind == .skills {
                    row(part.title, source: part.source, path: nil, size: count(inputs.skills.count, "skill", "name and description"))
                } else {
                    row(part.title, source: part.source, path: part.path, size: size(part.lines, part.approxTokens))
                }
            }
            if !inputs.nativeSkills.isEmpty {
                row("Skills", source: ".claude/skills/", path: nil, size: count(inputs.nativeSkills.count, "skill", "found by Claude Code"))
            }
            ForEach(Array(native.enumerated()), id: \.offset) { _, file in
                row("Loaded by Claude Code", source: file.label, path: file.path,
                    size: size(SessionAssembler.lineCount(file.text), SessionAssembler.approxTokens(file.text.count)))
            }
        }

        VStack(alignment: .leading, spacing: Space.xs) {
            Text("≈ \(tokens.formatted()) tokens before your first message, on top of Claude Code's own.")
                .textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).monospacedDigit()
            ForEach(prompt.notes, id: \.self) { note in
                Text(note).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
            }
            ForEach(prompt.warnings, id: \.self) { warning in
                Text(warning).textStyle(TextStyle.callout).foregroundStyle(Color.themeModified).fixedSize(horizontal: false, vertical: true)
            }
            ForEach(Array(prompt.overlaps.enumerated()), id: \.offset) { _, overlap in
                Text("Said twice, in \(overlap.sources.formatted(.list(type: .and))): “\(overlap.rule)” Keep it in one place.")
                    .textStyle(TextStyle.callout).foregroundStyle(Color.themeModified).fixedSize(horizontal: false, vertical: true)
                    .accessibilityLabel("Rule repeated in \(overlap.sources.joined(separator: " and ")): \(overlap.rule)")
            }
        }
        .padding(.top, Space.s)
    }

    private func row(_ title: String, source: String, path: String?, size: String) -> some View {
        GridRow {
            Text(title).textStyle(TextStyle.body).foregroundStyle(Color.themeText).frame(minHeight: Metric.row)
            if let path {
                Button { NotificationCenter.default.post(name: .openFile, object: URL(fileURLWithPath: path)) } label: {
                    Text(source).textStyle(TextStyle.mono).foregroundStyle(Color.themeText).lineLimit(1).truncationMode(.middle)
                }
                .buttonStyle(.plain)
                .help("Open \(path)")
                .accessibilityLabel("Open \(source)")
            } else {
                Text(source).textStyle(TextStyle.mono).foregroundStyle(Color.themeMuted)
            }
            Text(size).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).monospacedDigit()
                .gridColumnAlignment(.trailing)
        }
    }

    private func size(_ lines: Int, _ tokens: Int) -> String {
        "\(lines) \(lines == 1 ? "line" : "lines") · ≈ \(tokens.formatted()) tokens"
    }

    private func count(_ n: Int, _ noun: String, _ detail: String) -> String {
        "\(n) \(n == 1 ? noun : noun + "s"), \(detail)"
    }
}
