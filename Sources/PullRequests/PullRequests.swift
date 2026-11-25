import SwiftUI

/// Open pull requests that involve you, across every repo. The facts come from one `gh` call and the review depth
/// is computed here (both in `Sources/Core`); a model adds one line per PR and, when several wait on you, two
/// sentences on which to take first. The model's text is always second: the desk works without it.
final class PullRequestStore: ObservableObject {
    @Published private(set) var groups: [PRDesk.Group] = []
    @Published private(set) var summaries: [String: String] = [:]
    @Published private(set) var overview: String?
    @Published private(set) var isLoading = false
    @Published private(set) var loaded = false
    @Published private(set) var problem: GitHubProblem?
    /// What GitHub left out, in words.
    @Published private(set) var notes: [String] = []
    /// Repo names cloned in this workspace: "Ask Claude About It" works only for those.
    @Published private(set) var cloned: Set<String> = []
    private(set) var viewer = ""
    private var overviewKey: String?

    /// `-prState closed` shows recently closed ones instead (useful when nothing is open).
    var closed: Bool { UserDefaults.standard.string(forKey: "prState") == "closed" }

    @MainActor
    func load() async {
        guard !isLoading else { return }
        isLoading = true
        // `nil` only for the fixture's loading state, which stays loading so it can be pictured.
        guard let result = await Self.read(state: closed ? "closed" : "open") else { return }
        isLoading = false
        switch result {
        case .failure(let problem):
            self.problem = problem
            groups = []
            overview = nil
            notes = []
        case .success(let page):
            problem = nil
            viewer = page.viewer
            cloned = Set((NSApp.delegate as? AppDelegate)?.store.repos.map(\.name) ?? [])
            groups = PRDesk.groups(page.requests, viewer: page.viewer, now: page.now ?? Date(), closed: closed)
            notes = (page.truncated ? ["Only the most recently updated pull requests are shown."] : [])
                + page.warnings.prefix(2).map { "GitHub left some out: \($0)" }
            loaded = true
            await summarise()
        }
        loaded = true
    }

    // MARK: Reading

    /// Where the desk reads from. `-prFixture YES` reads `<workspaceRoot>/prs.json` and never calls `gh`;
    /// `-prFixture loading|empty|signedOut|missing|error` shows that state instead.
    private enum Source {
        case github, file(URL), state(String)

        static var current: Source {
            guard let value = UserDefaults.standard.string(forKey: "prFixture"), !["no", "false", "0"].contains(value.lowercased()) else { return .github }
            guard ["yes", "true", "1"].contains(value.lowercased()) else { return .state(value) }
            let root = UserDefaults.standard.string(forKey: "workspaceRoot") ?? ""
            return .file(URL(fileURLWithPath: root).appendingPathComponent("prs.json"))
        }
    }

    private static func read(state: String) async -> Result<PRPage, GitHubProblem>? {
        switch Source.current {
        case .state(let name):
            switch name {
            case "loading": return nil
            case "empty": return .success(PRPage(viewer: "tess", requests: [], truncated: false, warnings: [], now: nil))
            case "signedOut": return .failure(.signedOut)
            case "missing": return .failure(.missing)
            default: return .failure(.failed("error connecting to api.github.com"))
            }
        case .file(let url):
            guard let data = try? Data(contentsOf: url) else { return .failure(.failed("No fixture file at \(url.path).")) }
            return PRPage.decode(data).mapError { _ in .failed("The fixture file is not a GitHub answer.") }
        case .github:
            let result = await Shell.run("gh", PRQuery.arguments(state: state), timeout: 30)
            // gh exits non-zero when GitHub reports an error, but still prints whatever data came with it.
            switch PRPage.decode(Data(result.output.utf8)) {
            case .success(let page): return .success(page)
            case .failure(.noData(let message)) where result.ok: return .failure(.failed(message))
            case .failure(.noData(let message)): return .failure(GitHubProblem.classify(status: result.status, error: result.error.isEmpty ? message : result.error))
            case .failure(.unreadable): return .failure(GitHubProblem.classify(status: result.status, error: result.error))
            }
        }
    }

    // MARK: Summaries

    /// Lines already answered come from the cache; the rest, in desk order and at most twelve, share one call.
    /// A PR the answer leaves out is not asked about again straight away.
    @MainActor
    private func summarise() async {
        let rows = groups.flatMap(\.rows)
        let job = PRSummaries.job
        var found: [String: String] = [:]
        var missing: [(id: String, item: ItemsJob.Item, key: String)] = []
        for row in rows {
            let item = PRSummaries.item(row.request)
            let key = job.key(item)
            if let text = OneShotCache.shared.value(for: key) {
                found[row.id] = text
            } else if !OneShotRunner.recentlyFailed(key) {
                missing.append((row.id, item, key))
            }
        }
        summaries = found

        let request = closed ? nil : PRSummaries.overview(rows, viewer: viewer)
        overviewKey = request?.key
        overview = request.flatMap { OneShotCache.shared.value(for: $0.key) } // a sentence about other facts would be wrong now

        async let lines: Void = summariseLines(Array(missing.prefix(12)))
        async let sentence: Void = summariseOverview(overview == nil ? request : nil)
        _ = await (lines, sentence)
    }

    @MainActor
    private func summariseLines(_ batch: [(id: String, item: ItemsJob.Item, key: String)]) async {
        let job = PRSummaries.job
        guard !batch.isEmpty, case .success(let reply) = await OneShotRunner.run(job.request(batch.map(\.item))) else { return }
        let answers = job.answers(reply.object, for: batch.map(\.item))
        let share = reply.costUSD.map { $0 / Double(batch.count) }
        for entry in batch {
            if let text = answers[entry.item.name] {
                OneShotCache.shared.set(text, for: entry.key, job: job.job, model: reply.model, costUSD: share)
                summaries[entry.id] = text
            } else {
                OneShotRunner.markFailed(entry.key)
            }
        }
    }

    @MainActor
    private func summariseOverview(_ request: OneShotRequest?) async {
        guard let request, case .success(let reply) = await OneShotRunner.run(request),
              let text = PRSummaries.overviewAnswer(reply.object)
        else { return }
        OneShotCache.shared.set(text, for: request.key, job: request.job, model: reply.model, costUSD: reply.costUSD)
        if overviewKey == request.key { overview = text }
    }
}

// MARK: - The desk

struct PullRequestDesk: View {
    @ObservedObject var store: PullRequestStore
    /// Start a conversation about a PR in its local repo, when there is one.
    var discuss: (PullRequest) -> Void

    @State private var showInvolved = false
    @State private var explained: Set<String> = []

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .center, spacing: Space.s) {
                    Text(store.closed ? "Recently closed pull requests that involve you" : "Open pull requests that involve you")
                        .textStyle(TextStyle.caption)
                        .foregroundStyle(Color.themeMuted)
                    if store.isLoading { ProgressView().controlSize(.mini) }
                    Spacer()
                    if store.problem == nil { // a problem offers "Try again" instead
                        Button("Refresh") { Task { await store.load() } }
                            .buttonStyle(.flat(.ghost, .compact))
                            .disabled(store.isLoading)
                            .padding(.trailing, -Metric.buttonPadCompact) // the label, not the fill, sits on the column edge
                    }
                }
                .frame(minHeight: Metric.buttonCompact)
                ScreenHeader(headline, subtitle: subtitle)
                    .padding(.top, Space.xs)

                if let problem = store.problem {
                    problemNote(problem)
                }
                ForEach(store.groups) { group in
                    section(group)
                }
                if !store.notes.isEmpty, store.problem == nil {
                    VStack(alignment: .leading, spacing: Space.xs) {
                        ForEach(store.notes, id: \.self) { Text($0).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted) }
                    }
                    .padding(.top, Space.x3)
                }
            }
            .frame(maxWidth: Metric.readingWidth, alignment: .leading)
            .padding(.horizontal, Metric.readingMinSide)
            .padding(.vertical, Space.x3)
            .frame(maxWidth: .infinity)
        }
        .background(Color.themeBackground)
        .tint(Color.themeText)
        .task { await store.load() }
    }

    // MARK: Header

    private var rows: [PRDesk.Row] { store.groups.flatMap(\.rows) }

    /// The facts, in one sentence: how many need you. Problems say what is wrong instead.
    private var headline: String {
        switch store.problem {
        case .missing: return "Pull requests need the GitHub CLI."
        case .signedOut: return "Sign in to GitHub to see pull requests."
        case .failed: return "Couldn't read pull requests."
        case nil: break
        }
        if !store.loaded { return "Reading pull requests…" }
        if rows.isEmpty { return store.closed ? "Nothing closed recently." : "Nothing open involves you." }
        if store.closed { return rows.count == 1 ? "One recently closed." : "\(rows.count) recently closed." }
        switch store.groups.first(where: { $0.section == .waitingOnYou })?.rows.count ?? 0 {
        case 0: return "Nothing needs you."
        case 1: return "One pull request needs you."
        case let count: return "\(count) pull requests need you."
        }
    }

    /// The model's overview when there is one; the empty desk says what would show here.
    private var subtitle: String? {
        guard store.problem == nil else { return nil }
        if store.loaded, rows.isEmpty, !store.closed {
            return "Pull requests you wrote, review, are assigned to or are mentioned in show here."
        }
        return store.overview
    }

    @ViewBuilder private func problemNote(_ problem: GitHubProblem) -> some View {
        VStack(alignment: .leading, spacing: Space.l) {
            Group {
                switch problem {
                case .missing:
                    Text(markdown: "initd reads pull requests through the GitHub CLI. Install it with `brew install gh`, sign in with `gh auth login`, then try again.")
                case .signedOut:
                    Text(markdown: "Run `gh auth login` in Terminal, then try again. initd only reads pull requests; it never changes them.")
                case .failed(let message):
                    Text(verbatim: "The GitHub CLI said: \(message)")
                }
            }
            .textStyle(TextStyle.reading)
            .foregroundStyle(Color.themeMuted)
            .fixedSize(horizontal: false, vertical: true)
            .textSelection(.enabled)

            Button("Try again") { Task { await store.load() } }
                .buttonStyle(.flat(.secondary, .compact))
                .disabled(store.isLoading)
        }
        .padding(.top, Space.xs)
    }

    // MARK: Sections

    @ViewBuilder private func section(_ group: PRDesk.Group) -> some View {
        let collapsible = group.section == .involved
        VStack(spacing: Space.xs) {
            if collapsible {
                SectionHeader(group.section.title, count: group.rows.count, detail: showInvolved ? nil : "mentioned, assigned or commented", inset: 0, isExpanded: $showInvolved)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(showInvolved ? "Hide involved" : "Show involved")
                    .accessibilityAddTraits(.isButton)
                    .accessibilityAction { showInvolved.toggle() }
            } else {
                SectionHeader(group.section.title, count: group.rows.count, inset: 0)
            }
            Hairline()
        }
        .padding(.top, Space.x3)
        .padding(.bottom, Space.xs)

        if !collapsible || showInvolved {
            ForEach(group.rows) { row in
                rowView(row)
            }
        }
    }

    // MARK: Rows

    /// Three lines: the title with where and when; the facts and the review depth; the model's line, if any.
    private func rowView(_ row: PRDesk.Row) -> some View {
        let request = row.request
        let open = explained.contains(row.id)
        return VStack(alignment: .leading, spacing: Space.xxs) {
            HStack(alignment: .firstTextBaseline, spacing: Space.m) {
                Text(request.title)
                    .textStyle(TextStyle.body.weight(.semibold))
                    .foregroundStyle(Color.themeText)
                    .lineLimit(1)
                Spacer(minLength: Space.m)
                Text(verbatim: "\(request.repoName)#\(request.number)")
                    .textStyle(TextStyle.mono)
                    .foregroundStyle(Color.themeMuted)
                    .lineLimit(1)
                    .fixedSize()
                Text(request.isMine(store.viewer) ? "you" : request.author)
                    .textStyle(TextStyle.caption)
                    .foregroundStyle(Color.themeMuted)
                    .lineLimit(1)
                    .fixedSize()
                Text(row.age)
                    .textStyle(TextStyle.caption)
                    .monospacedDigit()
                    .foregroundStyle(Color.themeMuted)
                    .fixedSize()
                    .help(row.ageDetail)
                    .accessibilityLabel(row.ageDetail)
                actions(request)
            }
            HStack(alignment: .firstTextBaseline, spacing: Space.m) {
                facts(row)
                    .textStyle(TextStyle.callout)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: Space.m)
                HStack(alignment: .firstTextBaseline, spacing: Space.s) {
                    Text(row.depth.tier.rawValue)
                        .textStyle(TextStyle.callout.weight(.medium))
                        .foregroundStyle(row.depth.tier == .careful ? Color.themeModified : Color.themeMuted)
                    PRWhyButton(expanded: open) {
                        if open { explained.remove(row.id) } else { explained.insert(row.id) }
                    }
                    .help("Why \(row.depth.tier.rawValue.lowercased()) for \(request.repoName)#\(request.number)")
                }
                .fixedSize()
            }
            if open {
                ReviewDepthWhy(depth: row.depth)
                    .padding(.vertical, Space.xs)
            }
            if let summary = store.summaries[row.id] {
                Text(summary)
                    .textStyle(TextStyle.callout)
                    .foregroundStyle(Color.themeMuted)
                    .lineLimit(2)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.vertical, Space.m)
        .frame(maxWidth: .infinity, alignment: .leading)
        .flatRow(outdent: Metric.rowOutdent, radius: Radius.m)
        .onTapGesture(count: 2) { NSWorkspace.shared.open(request.url) }
        .contextMenu { menuItems(request) }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("\(request.title), \(request.repoName)#\(request.number), \(row.depth.tier.rawValue)")
        .accessibilityAction(named: "Open on GitHub") { NSWorkspace.shared.open(request.url) }
    }

    /// Checks, review state and conflicts, then the size; each fact in its own colour, words always present.
    /// Spaces inside a fact do not break, so a line wraps only between facts.
    private func facts(_ row: PRDesk.Row) -> Text {
        let request = row.request
        func unbroken(_ text: String) -> String { text.replacingOccurrences(of: " ", with: "\u{00A0}") }
        var parts: [Text] = row.facts.map { fact in
            let colour = colour(fact.tone)
            let words = Text(verbatim: unbroken(fact.text)).foregroundStyle(colour)
            guard let mark = fact.mark else { return words }
            return Text(Image(systemName: symbol(mark))).foregroundStyle(colour) + Text(verbatim: "\u{00A0}") + words
        }
        parts.append(
            Text(verbatim: "+" + PRPaths.count(request.additions)).foregroundStyle(Color.themeAdded)
                + Text(verbatim: "\u{00A0}−" + PRPaths.count(request.deletions)).foregroundStyle(Color.themeRemoved)
        )
        parts.append(Text(verbatim: unbroken("\(PRPaths.count(request.changedFiles)) \(request.changedFiles == 1 ? "file" : "files")")).foregroundStyle(Color.themeMuted))
        let separator = Text(verbatim: " · ").foregroundStyle(Color.themeMuted)
        return parts.dropFirst().reduce(parts[0]) { $0 + separator + $1 }
    }

    private func colour(_ tone: PRDesk.Fact.Tone) -> Color {
        switch tone {
        case .good: return .themeAdded
        case .bad: return .themeRemoved
        case .strong: return .themeText
        case .neutral: return .themeMuted
        }
    }

    private func symbol(_ mark: PRDesk.Fact.Mark) -> String {
        switch mark {
        case .passed: return "checkmark"
        case .failed: return "xmark"
        case .running: return "circle.dotted"
        }
    }

    private func actions(_ request: PullRequest) -> some View {
        Menu { menuItems(request) } label: {
            Image(systemName: "ellipsis").font(.system(size: IconSize.glyph))
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .foregroundStyle(Color.themeMuted)
        .fixedSize()
        .help("Actions")
        .accessibilityLabel("Actions for \(request.repoName)#\(request.number)")
    }

    @ViewBuilder private func menuItems(_ request: PullRequest) -> some View {
        let cloned = store.cloned.contains(request.repoName)
        Button("Open on GitHub") { NSWorkspace.shared.open(request.url) }
        Button("Copy Link") {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(request.url.absoluteString, forType: .string)
        }
        Button { discuss(request) } label: {
            Text("Ask Claude About It")
            if !cloned { Text("Not cloned in this workspace") }
        }
        .disabled(!cloned)
    }
}

// MARK: - Why?

/// "Why?" as a quiet text button: `callout` in `muted`, `text` under the pointer.
/// Replace with the shared teaching component (`WhyDisclosure`) once it lands.
private struct PRWhyButton: View {
    let expanded: Bool
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            Text("Why?")
                .textStyle(TextStyle.callout)
                .foregroundStyle(hovering || expanded ? Color.themeText : Color.themeMuted)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .accessibilityLabel("Why?")
        .accessibilityValue(expanded ? "expanded" : "collapsed")
    }
}

/// The reasons behind a review depth, inline under the row. Private on purpose: the shared "Why?" disclosure
/// (`WhyDisclosure(depth.explanation, source:)`) should replace this view and `PRWhyButton` once it lands.
private struct ReviewDepthWhy: View {
    let depth: ReviewDepth

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            Text(ReviewDepth.lead)
                .textStyle(TextStyle.callout)
                .foregroundStyle(Color.themeText)
            Text(depth.tier.rawValue + ":")
                .textStyle(TextStyle.callout.weight(.medium))
                .foregroundStyle(Color.themeText)
            VStack(alignment: .leading, spacing: Space.xxs) {
                ForEach(depth.reasons, id: \.self) { reason in
                    Text(verbatim: "• " + reason.prefix(1).uppercased() + reason.dropFirst())
                        .textStyle(TextStyle.callout)
                        .foregroundStyle(Color.themeText)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(.leading, Space.m)
            Text(ReviewDepth.guidance)
                .textStyle(TextStyle.callout)
                .foregroundStyle(Color.themeMuted)
                .fixedSize(horizontal: false, vertical: true)
            Text(ReviewDepth.sources)
                .textStyle(TextStyle.caption)
                .foregroundStyle(Color.themeMuted)
        }
        .padding(.leading, Space.l)
        .textSelection(.enabled)
        .accessibilityElement(children: .combine)
    }
}

private extension Text {
    /// Inline Markdown, so commands show in the code font.
    init(markdown: String) {
        self.init((try? AttributedString(markdown: markdown, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace))) ?? AttributedString(markdown))
    }
}
