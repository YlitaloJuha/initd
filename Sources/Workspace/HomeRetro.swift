import SwiftUI

/// The retro on Home: it never runs by itself. Run, it reads the saved conversations of one repo, finds friction by
/// rules (`Retro`, in Core), and asks Claude once to word a few lessons. Each proposal quotes what it rests on; nothing
/// is written until the user adds it, and then it lands under "Lessons to review" like any lesson.
@MainActor
final class RetroModel: ObservableObject {
    /// One for the app: Home rebuilds its views when lessons change, and a finished retro must survive that.
    static let shared = RetroModel()

    enum State: Equatable {
        case idle, reading, asking
        case noConversations, noSignals, failed
        case done
    }

    @Published private(set) var state = State.idle
    @Published private(set) var repoName: String?
    @Published private(set) var proposals: [RetroProposal] = []
    @Published private(set) var found = ""
    @Published var message: String?
    @Published var repoID: Repo.ID?

    /// Dismissed proposals, by their normalised text, so the same words do not come back on the next run.
    private static let dismissedKey = "retroDismissed"

    /// `-retroFixture <folder>`: conversations from the folder's `*.transcript.json`, and its `answer.json` instead
    /// of the model. Never cached, and dismissals are not kept.
    static var fixture: URL? {
        UserDefaults.standard.string(forKey: "retroFixture").map { URL(fileURLWithPath: $0) }
    }

    var isRunning: Bool { state == .reading || state == .asking }

    func run(repo: Repo, home: URL?) async {
        guard !isRunning else { return }
        repoName = repo.name
        proposals = []
        message = nil
        state = .reading
        let fixture = Self.fixture
        let folder = fixture ?? AppSupport.folder.appendingPathComponent("conversations")
        let since = fixture == nil ? Date().addingTimeInterval(-Double(Retro.days) * 86_400) : nil
        let name = repo.name
        let read = await Task.detached(priority: .userInitiated) { () -> ([RetroConversation], [RetroSignal]) in
            let conversations = Retro.conversations(in: folder, repo: name, since: since)
            return (conversations, Retro.signals(conversations, since: since))
        }.value
        let (conversations, signals) = read
        guard !conversations.isEmpty else { state = .noConversations; return }
        found = RetroText.found(signals, conversations: conversations.count)
        guard !signals.isEmpty else { state = .noSignals; return }

        let files = LessonStore.files(home: home)
        let existing = files.sources(repo: name)
        guard let request = Retro.request(repo: name, signals: signals, existing: existing) else { state = .noSignals; return }
        let object: [String: Any]?
        if let fixture {
            object = FileManager.default.contents(atPath: fixture.appendingPathComponent("answer.json").path)
                .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
        } else if let cached = OneShotCache.shared.value(for: request.key).flatMap(Retro.decode) {
            object = cached
        } else {
            state = .asking
            switch await OneShotRunner.run(request) {
            case .success(let reply):
                object = reply.object
                if let text = Retro.encode(reply.object) {
                    OneShotCache.shared.set(text, for: request.key, job: request.job, model: reply.model, costUSD: reply.costUSD)
                }
            case .failure:
                object = nil
            }
        }
        guard let object else { state = .failed; return }
        let repoScope: LessonScope = HomeSettings.isShared ? .personal(name) : .repo(name)
        let dismissed = Set(UserDefaults.standard.stringArray(forKey: Self.dismissedKey) ?? [])
        proposals = Retro.proposals(object, signals: signals, repoScope: repoScope, existing: existing)
            .filter { !dismissed.contains(RuleOverlaps.normalised($0.text)) }
        state = .done
    }

    /// Adds the proposal under "Lessons to review", exactly as shown. Only ever called from the user's own press.
    func add(_ proposal: RetroProposal, home: URL?) {
        switch LessonStore.remember(proposal.text, scope: proposal.scope, home: home) {
        case .done:
            proposals.removeAll { $0 == proposal }
            message = "Added to lessons to review."
        case .duplicate(let place):
            proposals.removeAll { $0 == proposal }
            message = "Already in \(place)."
        case .changedOnDisk: message = "The lessons file changed; try again."
        case .failed(let text): message = text
        }
    }

    func dismiss(_ proposal: RetroProposal) {
        proposals.removeAll { $0 == proposal }
        message = nil
        guard Self.fixture == nil else { return }
        var dismissed = UserDefaults.standard.stringArray(forKey: Self.dismissedKey) ?? []
        dismissed.append(RuleOverlaps.normalised(proposal.text))
        UserDefaults.standard.set(Array(dismissed.suffix(200)), forKey: Self.dismissedKey)
    }
}

struct HomeRetro: View {
    let home: URL?
    let repos: [Repo]
    let defaultRepo: Repo.ID?
    @ObservedObject private var model = RetroModel.shared

    private var repo: Repo? { repos.first { $0.id == (model.repoID ?? defaultRepo) } ?? repos.first }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HomeSection(title: "Retro") {
                if repos.count > 1 {
                    Text("for").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                    SettingsMenu(selection: Binding(get: { repo?.id ?? "" }, set: { model.repoID = $0 }),
                                 options: repos.map { ($0.id, $0.name) })
                        .accessibilityLabel("Retro for")
                }
                Button(model.state == .idle || model.isRunning ? "Run retro" : "Run again", action: run)
                    .buttonStyle(.flat(.secondary, .compact))
                    .disabled(repo == nil || model.isRunning)
                    .help("Reads your saved conversations for \(repo?.name ?? "this repo") on this Mac and sends a summary of them to Claude.")
                    .accessibilityLabel("Run retro")
            }
            content
            if let message = model.message {
                Text(message).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).padding(.top, Space.xs)
            }
        }
    }

    @ViewBuilder
    private var content: some View {
        let name = model.repoName ?? repo?.name ?? "this repo"
        switch model.state {
        case .idle:
            line("Finds failed commands, blocked actions, undone turns and your corrections in the last \(Retro.days) days, and proposes lessons. Nothing is written until you add one.")
        case .reading:
            line("Reading saved conversations for \(name)…")
        case .asking:
            line(model.found + " Asking Claude for lessons…")
        case .noConversations:
            line("No saved conversations for \(name) in the last \(Retro.days) days.")
        case .noSignals:
            line(model.found + " Nothing worth changing: no repeated failures or corrections.")
        case .failed:
            line("The retro couldn't finish. Nothing was changed.")
        case .done:
            Text(model.found).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).padding(.vertical, Space.xs)
            ForEach(model.proposals, id: \.text) { proposal in
                ProposalRow(proposal: proposal,
                            add: { model.add(proposal, home: home) },
                            dismiss: { model.dismiss(proposal) })
            }
            if model.proposals.isEmpty, model.message == nil {
                line("No new lessons: what was found is already in your rules and lessons.")
            }
        }
    }

    private func line(_ text: String) -> some View {
        Text(text).textStyle(TextStyle.body).foregroundStyle(Color.themeMuted)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.vertical, Space.xs)
    }

    private func run() {
        guard let repo else { return }
        Task { await model.run(repo: repo, home: home) }
    }
}

/// One proposed lesson: the rule, who it is for and what it rests on, the evidence quoted, and two quiet actions.
private struct ProposalRow: View {
    let proposal: RetroProposal
    let add: () -> Void
    let dismiss: () -> Void

    /// The first quote of each signal the proposal cites, at most three.
    private var quotes: [String] { Array(proposal.evidence.compactMap(\.quotes.first).prefix(3)) }

    var body: some View {
        HStack(alignment: .top, spacing: Space.m) {
            VStack(alignment: .leading, spacing: Space.xxs) {
                Text(proposal.text).textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                    .fixedSize(horizontal: false, vertical: true)
                Text("\(proposal.scope.title) · \(RetroText.evidence(proposal.evidence))")
                    .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                if !proposal.why.isEmpty {
                    Text(proposal.why).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
                        .fixedSize(horizontal: false, vertical: true)
                }
                ForEach(quotes, id: \.self) { quote in
                    Text("“\(quote)”").textStyle(TextStyle.mono).foregroundStyle(Color.themeFaint).lineLimit(1).truncationMode(.tail)
                }
            }
            Spacer(minLength: Space.m)
            HStack(spacing: Space.xxs) {
                Button("Add to lessons", action: add)
                    .buttonStyle(.flat(.secondary, .compact))
                    .help("Adds it under Lessons to review; nothing is loaded into sessions until you keep it")
                    .accessibilityLabel("Add to lessons: \(proposal.text)")
                Button("Dismiss", action: dismiss)
                    .buttonStyle(.flat(.ghost, .compact))
                    .accessibilityLabel("Dismiss: \(proposal.text)")
            }
        }
        .padding(.vertical, Space.s)
        .flatRow(outdent: Metric.rowOutdent, radius: Radius.m)
        .accessibilityElement(children: .contain)
    }
}
