import SwiftUI

/// What the empty conversation shows: the repo, where it stands, what Claude starts with, and a few first questions.
final class EmptyConversationModel: ObservableObject {
    enum State: Equatable { case noRepo, repo }

    struct Source: Identifiable, Equatable {
        let label: String
        /// The file to open; nil when built in.
        let path: String?
        var id: String { label + (path ?? "") }
    }

    @Published var state: State = .noRepo
    @Published private(set) var title = ""
    @Published private(set) var branch: String?
    /// "2 changed · 1 to push · last commit 3 hours ago", once git has answered.
    @Published private(set) var facts: String?
    @Published private(set) var notes: [(symbol: String, text: String)] = []
    @Published private(set) var sources: [Source] = []
    @Published private(set) var suggestions: [String] = []
    /// Conversations put aside by ⌘N for this target, the most recent first.
    @Published var earlier: [ArchivedConversation] = []

    /// Fills the composer with a suggestion; never sends.
    var onSuggestion: ((String) -> Void)?
    /// Opens one of the files Claude starts with in the reader.
    var onOpen: ((String) -> Void)?
    /// Reopens an earlier conversation in place of this empty one.
    var onReopen: ((ArchivedConversation) -> Void)?

    /// How many earlier conversations the panel lists; the rest are in Session ▸ Earlier Conversations.
    static let earlierShown = 5

    private var shownID: String?
    private var factsRepo: String?

    func show(_ conversation: Conversation, notes: [TranscriptEntry]) {
        state = .repo
        let target = conversation.target
        guard shownID != target.id else { return }
        shownID = target.id
        title = target.title
        branch = target.readOnlyRef ?? target.repo.branch
        self.notes = notes.compactMap { entry in
            // The house rules are listed under what Claude starts with; only the read-only notice stands alone.
            guard case .note(let kind, let text) = entry, kind == .readOnly else { return nil }
            return (kind == .readOnly ? "lock" : "doc.text", text)
        }
        let inputs = SessionSources.inputs(repo: target.repo.url, home: target.home)
        var sources = conversation.launch.prompt.parts.filter { $0.kind != .gitPolicy && $0.kind != .readOnly }
            .map { Source(label: $0.kind == .skills ? "\(inputs.skills.count) skills" : $0.source, path: $0.kind == .skills ? nil : $0.path) }
        sources += inputs.loadedByClaudeCode.map { Source(label: $0.label, path: $0.path) }
        self.sources = sources
        suggestions = target.isReadOnly
            ? ["Summarise what this branch changes", "What could go wrong with this branch?", "Which files should I read first?"]
            : ["Summarise what changed on this branch", "Review the uncommitted changes", "What should I look at next here?"]
    }

    /// Reads the repo's state from git off the main thread: uncommitted changes, commits to push, the last commit.
    func loadFacts(for repo: Repo) {
        guard factsRepo != repo.id else { return }
        factsRepo = repo.id
        facts = nil
        Task { @MainActor [weak self] in
            async let status = Shell.run("git", ["status", "--porcelain"], in: repo.url, timeout: 5)
            async let ahead = Shell.run("git", ["rev-list", "--count", "@{upstream}..HEAD"], in: repo.url, timeout: 5)
            async let last = Shell.run("git", ["log", "-1", "--format=%ct"], in: repo.url, timeout: 5)
            let (statusResult, aheadResult, lastResult) = await (status, ahead, last)
            guard let self, self.factsRepo == repo.id else { return }
            var parts: [String] = []
            if statusResult.ok {
                let changed = statusResult.output.split(separator: "\n").count
                parts.append(changed == 0 ? "no changes" : "\(changed) changed")
            }
            if aheadResult.ok, let count = Int(aheadResult.output.trimmingCharacters(in: .whitespacesAndNewlines)), count > 0 {
                parts.append("\(count) to push")
            }
            if lastResult.ok, let seconds = TimeInterval(lastResult.output.trimmingCharacters(in: .whitespacesAndNewlines)) {
                parts.append("last commit \(PRAge.long(from: Date(timeIntervalSince1970: seconds), to: Date())) ago")
            }
            self.facts = parts.isEmpty ? nil : parts.joined(separator: " · ")
        }
    }
}

/// The empty conversation: calm, centred in the reading column, its top a third of the way down. Shown only while
/// the conversation has nothing in it, so it never covers text that could be selected.
struct EmptyConversationView: View {
    @ObservedObject var model: EmptyConversationModel
    /// Whether Claude Code is installed and signed in: said here, before the first message fails.
    @ObservedObject private var requirements = RequirementsModel.shared

    /// Where the panel's top sits, as a share of the pane's height.
    private static let topShare: CGFloat = 0.3

    var body: some View {
        switch model.state {
        case .noRepo:
            EmptyState(symbol: "square.stack", title: "Choose a repo", detail: "Pick one in the sidebar, or press ⌘K.")
                .background(Color.themeBackground)
        case .repo:
            GeometryReader { geometry in
                ScrollView {
                    panel
                        .frame(maxWidth: Metric.readingWidth)
                        .padding(.horizontal, Metric.readingMinSide)
                        .padding(.top, geometry.size.height * Self.topShare)
                        .frame(maxWidth: .infinity)
                }
                .scrollIndicators(.never)
            }
            .background(Color.themeBackground)
        }
    }

    private var panel: some View {
        VStack(spacing: Space.m) {
            // Glim dozes until there is something to do: calm, still, no accent.
            GlimView(state: .quiet, cell: GlimCell.empty)
                .padding(.bottom, Space.m)
            Text(model.title)
                .textStyle(TextStyle.title1)
                .foregroundStyle(Color.themeStrong)
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            factsLine
            let claude = requirements.state(.claude)
            if claude == .missing || claude == .signedOut {
                RequirementRow(tool: .claude, state: claude) { requirements.check() }
                    .frame(maxWidth: Metric.emptyStateWidth)
                    .padding(.top, Space.m)
            }
            ForEach(Array(model.notes.enumerated()), id: \.offset) { _, note in
                Label {
                    Text(note.text).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
                } icon: {
                    Image(systemName: note.symbol).font(.system(size: IconSize.small)).foregroundStyle(Color.themeMuted)
                }
                .multilineTextAlignment(.center)
            }
            if !model.sources.isEmpty { startsWith }
            VStack(spacing: 0) {
                ForEach(model.suggestions, id: \.self) { suggestion in
                    Button { model.onSuggestion?(suggestion) } label: {
                        HStack(spacing: Metric.iconGap) {
                            Image(systemName: "text.bubble").font(.system(size: IconSize.glyph)).foregroundStyle(Color.themeMuted)
                                .frame(width: IconSize.box, height: IconSize.box)
                            Text(suggestion).textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, Space.m)
                        .frame(height: Metric.row)
                        .flatRow(radius: Radius.m)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(suggestion)
                    .accessibilityHint("Puts this in the message box")
                }
            }
            .frame(maxWidth: Metric.emptyStateWidth)
            .padding(.top, Space.xl)
            if !model.earlier.isEmpty { earlier }
            HStack(spacing: Space.xs) {
                Kbd("⌘L")
                Text("Message").padding(.trailing, Space.m)
                Kbd("⌘K")
                Text("Search or ask").padding(.trailing, Space.m)
                Kbd("⌘2")
                Text("Files")
            }
            .textStyle(TextStyle.caption)
            .foregroundStyle(Color.themeFaint)
            .padding(.top, Space.xl)
        }
    }

    /// Earlier conversations of this repo: title, when it started and how long it is. A click reopens one.
    private var earlier: some View {
        VStack(alignment: .leading, spacing: 0) {
            SectionHeader("Earlier conversations", inset: Space.m)
            ForEach(model.earlier.prefix(EmptyConversationModel.earlierShown)) { item in
                Button { model.onReopen?(item) } label: {
                    HStack(spacing: Metric.iconGap) {
                        Image(systemName: "clock.arrow.circlepath").font(.system(size: IconSize.glyph)).foregroundStyle(Color.themeMuted)
                            .frame(width: IconSize.box, height: IconSize.box)
                        Text(item.title).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1).truncationMode(.tail)
                        Spacer(minLength: Space.s)
                        Text(item.detail()).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).monospacedDigit().lineLimit(1)
                            .layoutPriority(1)
                    }
                    .padding(.horizontal, Space.m)
                    .frame(height: Metric.row)
                    .flatRow(radius: Radius.m)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Reopen \(item.title)")
                .accessibilityValue(item.detail())
            }
            let more = model.earlier.count - EmptyConversationModel.earlierShown
            if more > 0 {
                Text("\(more) more in Session ▸ Earlier Conversations")
                    .textStyle(TextStyle.caption)
                    .foregroundStyle(Color.themeFaint)
                    .padding(.horizontal, Space.m)
                    .padding(.top, Space.xs)
            }
        }
        .frame(maxWidth: Metric.emptyStateWidth + 2 * Space.x5) // titles are longer than the suggestions
        .padding(.top, Space.xl)
    }

    /// One run of text, so a narrow pane wraps it like a sentence instead of squeezing each part.
    private var factsLine: some View {
        var line = Text("")
        if let branch = model.branch {
            line = Text(Image(systemName: "arrow.triangle.branch")).font(.system(size: IconSize.small))
                + Text(" " + branch).font(.token(TextStyle.mono))
        }
        if let facts = model.facts {
            line = line + Text((model.branch == nil ? "" : " · ") + facts).font(.token(TextStyle.callout)).monospacedDigit()
        }
        return line
            .foregroundStyle(Color.themeMuted)
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)
    }

    /// "Claude starts with house-rules.md · CLAUDE.md · 3 skills": each file is a link that opens it in the reader.
    private var startsWith: some View {
        var text = AttributedString("Claude starts with ")
        text.foregroundColor = Color.themeMuted
        for (index, source) in model.sources.enumerated() {
            if index > 0 {
                var dot = AttributedString(" · ")
                dot.foregroundColor = Color.themeFaint
                text += dot
            }
            var part = AttributedString(source.label)
            if let path = source.path {
                part.link = URL(fileURLWithPath: path)
                part.foregroundColor = Color.themeLink
            } else {
                part.foregroundColor = Color.themeMuted
            }
            text += part
        }
        return Text(text)
            .font(.token(TextStyle.callout))
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)
            .environment(\.openURL, OpenURLAction { url in
                model.onOpen?(url.path)
                return .handled
            })
    }
}
