import SwiftUI

/// Health of one repo, as a readable document in the middle pane: deterministic checks grouped by the question each
/// answers. In each group, what fails comes first (with its evidence, "Why?", "Ask Claude to fix" and "Not useful"),
/// then what couldn't be told, then one folded line for what passes. There is no score.
struct HealthView: View {
    @ObservedObject var workspace: WorkspaceStore
    @ObservedObject var activity: ActivityModel
    @ObservedObject private var health = HealthStore.shared
    @ObservedObject private var glossary = GlossaryStore.shared
    @AppStorage(TeachingSettings.plcSafetyFolders) private var safetyFolders = ""

    private var repo: Repo? {
        workspace.repos.first { $0.id == health.shownRepoID } ?? workspace.activeRepo
    }

    var body: some View {
        ScrollView {
            if let repo {
                document(repo)
                    .frame(maxWidth: Metric.readingWidth, alignment: .leading)
                    .padding(.horizontal, Metric.readingMinSide)
                    .padding(.vertical, Space.x3)
                    .frame(maxWidth: .infinity)
            } else {
                EmptyState(symbol: "stethoscope", title: "No repo chosen", detail: "Choose a repo in the sidebar to see its health.")
                    .padding(.top, Space.x5)
            }
        }
        .background(Color.themeBackground)
        .tint(Color.themeText)
        .onAppear { glossary.load(home: workspace.home?.url) }
        .onChange(of: safetyFolders) { _, _ in
            if let repo { health.check(repo) }
        }
        // A turn that ends may have fixed something (or broken it): check again, quietly.
        .onChange(of: repo.map { activity.repos[$0.id] != nil } ?? false) { wasRunning, running in
            if wasRunning, !running, let repo { health.check(repo) }
        }
    }

    // MARK: Document

    @ViewBuilder
    private func document(_ repo: Repo) -> some View {
        let report = health.report(for: repo.id)
        let busy = activity.repos[repo.id] != nil
        let shown = report.map(displayed) ?? []
        let claims = Dictionary(uniqueKeysWithValues: zip(shown.map(\.id), Glossary.firstOccurrences(in: shown.map(\.line), terms: glossary.terms)))

        VStack(alignment: .leading, spacing: 0) {
            header(repo, report)
            if let report {
                if let alarm = report.alarm { alarmLine(alarm) }
                ForEach(HealthGroup.allCases, id: \.self) { group in
                    section(group, report, repo: repo, busy: busy, claims: claims)
                }
                footer(report, repo)
            } else {
                Text("Checking…").textStyle(TextStyle.body).foregroundStyle(Color.themeMuted).padding(.top, Space.x3)
            }
        }
    }

    private func header(_ repo: Repo, _ report: HealthReport?) -> some View {
        TimelineView(.periodic(from: .now, by: 60)) { context in
            ScreenHeader(title: "Health of \(repo.name)", subtitle: subtitle(report, repo, now: context.date)) {
                HStack(spacing: Space.xxs) {
                    Button { health.check(repo) } label: {
                        Label(health.checking.contains(repo.id) ? "Checking…" : "Check again", systemImage: "arrow.clockwise").labelStyle(.titleAndIcon)
                    }
                    .buttonStyle(.flat(.ghost, .compact))
                    .disabled(health.checking.contains(repo.id))
                    .help("Run the checks again")
                    HeaderAction(symbol: "xmark", label: "Close health") {
                        MainWindowController.owning(workspace: workspace)?.closeHealth()
                    }
                }
            }
        }
    }

    private func subtitle(_ report: HealthReport?, _ repo: Repo, now: Date) -> String {
        guard let report, let checked = health.entries[repo.id]?.checkedAt else { return "What helps Claude work well here, and what keeps it safe." }
        let applying = report.results.filter { $0.state != .notApplicable }.count
        let failing = report.results.filter { $0.state == .fails }.count
        let when = checked.distance(to: now) < 60 ? "just now" : Self.relative.localizedString(for: checked, relativeTo: now)
        return "\(applying) checks apply · \(failing == 0 ? "nothing to fix" : "\(failing) worth fixing") · checked \(when)"
    }

    private static let relative: RelativeDateTimeFormatter = {
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .short
        return formatter
    }()

    /// The summary comes first: a committed secret is named above everything else.
    private func alarmLine(_ alarm: HealthResult) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.m) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: IconSize.glyph))
                .foregroundStyle(Color.themeRemoved)
                .frame(width: IconSize.box)
                .accessibilityHidden(true)
            TermText("A secret may be committed here: `\(alarm.evidence.first ?? alarm.check.title)`. It's the first thing to fix, under Safety.",
                     style: TextStyle.body.weight(.medium))
        }
        .padding(.top, Space.xl)
        .accessibilityElement(children: .combine)
    }

    /// The results in the order they are shown, for explaining each term only where it first appears.
    private func displayed(_ report: HealthReport) -> [HealthResult] {
        var shown: [HealthResult] = []
        if let alarm = report.alarm { shown.append(HealthResult(alarm.id + "-alarm", .fails, "A secret may be committed here", priority: .must)) }
        for group in HealthGroup.allCases {
            let parts = partition(report, group)
            shown += parts.failing + parts.unknown
            if health.expandedPassing.contains(group.title) { shown += parts.passing }
        }
        return shown
    }

    private func partition(_ report: HealthReport, _ group: HealthGroup) -> (failing: [HealthResult], unknown: [HealthResult], passing: [HealthResult]) {
        let results = report.results.filter { $0.check.group == group }
        let failing = results.filter { $0.state == .fails }
        return (failing.filter { $0.priority == .must } + failing.filter { $0.priority == .should },
                results.filter { $0.state == .couldNotTell },
                results.filter { $0.state == .passes })
    }

    // MARK: Groups

    @ViewBuilder
    private func section(_ group: HealthGroup, _ report: HealthReport, repo: Repo, busy: Bool, claims: [String: Set<String>]) -> some View {
        let parts = partition(report, group)
        if !(parts.failing.isEmpty && parts.unknown.isEmpty && parts.passing.isEmpty) {
            VStack(alignment: .leading, spacing: 0) {
                groupHeader(group, parts)
                ForEach(parts.failing + parts.unknown) { result in
                    HealthItem(result: result, repo: repo, workspace: workspace, busy: busy, excluding: claims[result.id] ?? [])
                }
                if !parts.passing.isEmpty { passing(group, parts.passing, repo: repo, busy: busy, claims: claims) }
            }
        }
    }

    private func groupHeader(_ group: HealthGroup, _ parts: (failing: [HealthResult], unknown: [HealthResult], passing: [HealthResult])) -> some View {
        let state: (String, Color) = {
            if parts.failing.contains(where: { $0.priority == .must }) { return ("\(parts.failing.count) to fix", .themeRemoved) }
            if !parts.failing.isEmpty { return ("\(parts.failing.count) to fix", .themeModified) }
            if parts.passing.isEmpty { return ("not checked", .themeMuted) }
            return ("ready", .themeAdded)
        }()
        return VStack(alignment: .leading, spacing: Space.xs) {
            HStack(alignment: .firstTextBaseline, spacing: Space.s) {
                Text(group.title).textStyle(TextStyle.label).foregroundStyle(Color.themeText)
                Text(group.question).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1)
                Spacer(minLength: Space.s)
                Text(state.0).textStyle(TextStyle.caption).foregroundStyle(state.1)
            }
            .frame(height: Metric.sectionHeader)
            Hairline()
        }
        .padding(.top, Space.x3)
        .padding(.bottom, Space.xs)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }

    @ViewBuilder
    private func passing(_ group: HealthGroup, _ results: [HealthResult], repo: Repo, busy: Bool, claims: [String: Set<String>]) -> some View {
        let open = health.expandedPassing.contains(group.title)
        Button {
            if open { health.expandedPassing.remove(group.title) } else { health.expandedPassing.insert(group.title) }
        } label: {
            HStack(spacing: Space.m) {
                Image(systemName: "chevron.right")
                    .font(.system(size: IconSize.small, weight: .semibold))
                    .foregroundStyle(Color.themeMuted)
                    .rotationEffect(.degrees(open ? 90 : 0))
                    .frame(width: IconSize.box)
                Text(results.count == 1 ? "1 check passes" : "\(results.count) checks pass").textStyle(TextStyle.body).foregroundStyle(Color.themeMuted)
                Spacer()
            }
            .frame(height: Metric.row)
            .flatRow(outdent: Metric.rowOutdent, radius: Radius.m)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(results.count) passing in \(group.title)")
        .accessibilityValue(open ? "shown" : "hidden")
        if open {
            ForEach(results) { result in
                HealthItem(result: result, repo: repo, workspace: workspace, busy: busy, excluding: claims[result.id] ?? [])
            }
        }
    }

    private func footer(_ report: HealthReport, _ repo: Repo) -> some View {
        let hiddenCount = health.hidden.hidden(in: repo.id).count
        return VStack(alignment: .leading, spacing: Space.xs) {
            Text(report.languages.isEmpty ? "No code found at the top of this repo." : "Found: \(report.languages.joined(separator: ", ")).")
            if !report.otherProjects.isEmpty {
                Text("Folders with their own projects aren't checked yet: \(report.otherProjects.joined(separator: ", ")).")
            }
            Text("Health only reads files and asks git; it never runs this repo's code.")
            if hiddenCount > 0 {
                HStack(spacing: Space.xs) {
                    Text(hiddenCount == 1 ? "1 check is hidden here as not useful." : "\(hiddenCount) checks are hidden here as not useful.")
                    Button("Show again") { health.showAll(in: repo.id) }
                        .buttonStyle(.flat(.ghost, .compact))
                        .help("Show the checks you hid for \(repo.name)")
                }
            }
        }
        .textStyle(TextStyle.caption)
        .foregroundStyle(Color.themeMuted)
        .padding(.top, Space.x4)
    }
}

/// One check: what is true now, its evidence, and on demand why it matters and a fix.
private struct HealthItem: View {
    let result: HealthResult
    let repo: Repo
    let workspace: WorkspaceStore
    let busy: Bool
    let excluding: Set<String>
    @ObservedObject private var health = HealthStore.shared

    private var whyOpen: Binding<Bool> {
        Binding(
            get: { health.openWhy.contains(result.id) },
            set: { open in if open { health.openWhy.insert(result.id) } else { health.openWhy.remove(result.id) } }
        )
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.m) {
            glyph
            VStack(alignment: .leading, spacing: Space.xs) {
                HStack(alignment: .firstTextBaseline, spacing: Space.s) {
                    TermText(result.line, style: lineStyle, color: result.state == .couldNotTell ? .themeMuted : .themeText, excluding: excluding)
                    Spacer(minLength: Space.s)
                    if result.state == .fails {
                        Text(result.priority == .must ? "must" : "should").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                    }
                }
                if result.state == .fails { evidence }
                actions
                if whyOpen.wrappedValue {
                    WhyText(why: result.check.why, sources: result.check.sources).padding(.bottom, Space.xs)
                }
            }
        }
        .padding(.vertical, Space.s)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(result.check.title)
    }

    /// Regular weight throughout: the glyph and the word "must" carry the weight, so a page of must-fix items doesn't shout.
    private var lineStyle: TextSpec { TextStyle.body }

    private var glyph: some View {
        let (symbol, colour, label): (String, Color, String) = {
            switch result.state {
            case .fails where result.priority == .must: return ("xmark.octagon", .themeRemoved, "Must fix")
            case .fails: return ("exclamationmark.circle", .themeModified, "Worth fixing")
            case .couldNotTell: return ("questionmark.circle", .themeMuted, "Could not tell")
            default: return ("checkmark", .themeAdded, "Passes")
            }
        }()
        return Image(systemName: symbol)
            .font(.system(size: IconSize.glyph))
            .foregroundStyle(colour)
            .frame(width: IconSize.box)
            .accessibilityLabel(label)
    }

    /// What the line rests on, minus what the line already says.
    @ViewBuilder private var evidence: some View {
        let extra = result.evidence.filter { !result.line.contains($0) }
        if !extra.isEmpty {
            VStack(alignment: .leading, spacing: Space.xxs) {
                ForEach(Array(extra.prefix(5).enumerated()), id: \.offset) { _, item in
                    Text(item).textStyle(TextStyle.mono).foregroundStyle(Color.themeMuted).lineLimit(1).truncationMode(.middle)
                }
                if extra.count > 5 {
                    Text("and \(extra.count - 5) more").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                }
            }
            .textSelection(.enabled)
        }
    }

    private var actions: some View {
        HStack(spacing: Space.xs) {
            WhyButton(isOpen: whyOpen).accessibilityIdentifier("why-\(result.id)")
            if result.state == .fails, result.fix != nil {
                Button {
                    MainWindowController.owning(workspace: workspace)?.askHealthFix(result, in: repo)
                } label: {
                    HStack(spacing: Space.xs) {
                        if !busy { ClaudeMark() }
                        Text("Ask Claude to fix")
                    }
                }
                .buttonStyle(.flat(.ghost, .compact))
                .disabled(busy)
                .help(busy ? "Claude is busy in this repo" : "Asks Claude in this repo's conversation to propose a fix; nothing changes until you say go ahead")
                .accessibilityIdentifier("fix-\(result.id)")
                if busy {
                    Text("Claude is busy in this repo").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                }
            }
            if result.id == "P1", result.state == .couldNotTell {
                Button("Name safety folders…") { NSApp.sendAction(#selector(AppDelegate.showSettings(_:)), to: nil, from: nil) }
                    .buttonStyle(.flat(.ghost, .compact))
                    .help("Settings ▸ Teaching: the folders that hold PLC safety code")
            }
            if result.state != .passes {
                Button("Not useful") { health.hide(result.id, in: repo.id) }
                    .buttonStyle(.flat(.ghost, .compact))
                    .help("Hide this check for \(repo.name). Settings ▸ Teaching lists what you've hidden.")
                    .accessibilityIdentifier("hide-\(result.id)")
            }
        }
        .padding(.leading, -Metric.buttonPadCompact)
    }
}
