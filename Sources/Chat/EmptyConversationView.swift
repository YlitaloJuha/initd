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
    /// Sessions of this repo put aside, the most recent first.
    @Published var earlier: [SessionRecord] = []

    /// Fills the composer with a suggestion; never sends.
    var onSuggestion: ((String) -> Void)?
    /// Opens one of the files Claude starts with in the reader.
    var onOpen: ((String) -> Void)?
    /// Reopens an earlier conversation in place of this empty one.
    var onReopen: ((SessionRecord) -> Void)?

    /// How many earlier conversations the panel lists; the rest are in Session ▸ Earlier Conversations.
    static let earlierShown = 5

    @Published var provider = ChatProvider.claude
    var onProviders: (() -> Void)?
    private var shownID: String?
    private var factsRepo: String?

    func show(_ conversation: Conversation, notes: [TranscriptEntry]) {
        state = .repo
        let target = conversation.target
        guard shownID != target.id || provider != conversation.provider else { return }
        provider = conversation.provider
        shownID = target.id
        title = target.title
        branch = target.readOnlyRef ?? target.repo.branch
        self.notes = notes.compactMap { entry in
            guard case .note(let kind, let text) = entry, kind == .readOnly else { return nil }
            return ("lock", text)
        }
        // The repo's own instruction files, which Claude Code reads by itself.
        sources = provider == .codex ? [] : SessionSources.instructionFiles(repo: target.repo.url).map { Source(label: $0.label, path: $0.path) }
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
    @ObservedObject private var accounts = ProviderAccounts.shared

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
            Text(model.title)
                .textStyle(TextStyle.title1)
                .foregroundStyle(Color.themeStrong)
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            factsLine
            VStack(spacing: Space.s) {
                ForEach(ChatProvider.allCases, id: \.rawValue) { provider in
                    let state = accounts.state(provider)
                    Button { model.onProviders?() } label: {
                        HStack(spacing: Space.s) {
                            Image(systemName: state.ready ? "checkmark.circle.fill" : "circle")
                                .foregroundStyle(state.ready ? Color.themeAdded : Color.themeMuted)
                            Text(provider.product).textStyle(TextStyle.callout).foregroundStyle(Color.themeText)
                            Spacer()
                            Text(state.ready ? (provider == model.provider ? "Lead" : "Ready") : state.busy ? state.title : "Set up")
                                .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                            Image(systemName: "chevron.right").foregroundStyle(Color.themeMuted)
                        }.padding(Space.m).background(RoundedRectangle(cornerRadius: Radius.m).fill(Color.themeRaised))
                    }.buttonStyle(.plain)
                }
            }.frame(maxWidth: Metric.emptyStateWidth)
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
                Kbd("⌘1")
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
            SectionHeader("Earlier sessions", inset: Space.m)
            ForEach(model.earlier.prefix(EmptyConversationModel.earlierShown)) { item in
                Button { model.onReopen?(item) } label: {
                    HStack(spacing: Metric.iconGap) {
                        Image(systemName: "clock.arrow.circlepath").font(.system(size: IconSize.glyph)).foregroundStyle(Color.themeMuted)
                            .frame(width: IconSize.box, height: IconSize.box)
                        Text(item.displayTitle).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1).truncationMode(.tail)
                        Spacer(minLength: Space.s)
                        Text(item.detail()).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).monospacedDigit().lineLimit(1)
                            .layoutPriority(1)
                    }
                    .padding(.horizontal, Space.m)
                    .frame(height: Metric.row)
                    .flatRow(radius: Radius.m)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Reopen \(item.displayTitle)")
                .accessibilityValue(item.detail())
            }
            let more = model.earlier.count - EmptyConversationModel.earlierShown
            if more > 0 {
                Text("\(more) more in Session ▸ Earlier Sessions")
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

    /// "Claude starts with CLAUDE.md · CLAUDE.local.md": each file is a link that opens it in the reader.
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
