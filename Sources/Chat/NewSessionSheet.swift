import AppKit
import SwiftUI

/// What the new-session sheet asks: the first message, the agent's model and effort, and whether the session gets a
/// branch of its own (a worktree), named and based on what. The last choice of "On a new branch" is remembered.
final class NewSessionModel: ObservableObject {
    struct Request {
        let repo: Repo
        let parent: SessionRecord?
        let message: String
        let model: String?
        let effort: String?
        /// The branch to make, and what it starts from; nil works in the repo's own folder.
        let branch: (name: String, base: String)?
        var provider = ChatProvider.preferred
    }

    static let onBranchKey = "newSessionOnBranch"

    let repo: Repo
    /// The session this one is split off from: it starts knowing that conversation.
    let parent: SessionRecord?
    @Published var message = "" { didSet { if !branchEdited { branch = SessionWorktree.suggestedBranch(from: message, taken: taken) } } }
    @Published var provider = ChatProvider.preferred.rawValue {
        didSet { if oldValue != provider { model = ""; effort = "" } }
    }
    @Published var model = ""
    @Published var effort = ""
    @Published var onBranch: Bool { didSet { UserDefaults.standard.set(onBranch, forKey: Self.onBranchKey) } }
    @Published var branch: String
    @Published var base: String
    @Published var bases: [String]
    /// Set while git makes the worktree; the sheet holds still.
    @Published var working = false
    /// What went wrong, in git's own first line.
    @Published var problem: String?

    /// Branch names in use, local and remote: a new one must differ.
    var taken: Set<String>
    private var branchEdited = false

    var start: ((Request) -> Void)?
    var cancel: (() -> Void)?

    init(repo: Repo, parent: SessionRecord?, bases: [String], base: String, taken: Set<String>) {
        self.repo = repo
        self.parent = parent
        self.bases = bases
        self.base = base
        self.taken = taken
        let stored = UserDefaults.standard.object(forKey: Self.onBranchKey) as? Bool
        onBranch = stored ?? false
        branch = SessionWorktree.suggestedBranch(from: "", taken: taken)
        provider = parent?.agent ?? ChatProvider.preferred.rawValue
        model = parent?.model ?? ""
        effort = parent?.effort ?? ""
    }

    /// The user typed a name: suggestions from the message stop.
    func editBranch(_ name: String) {
        branchEdited = true
        branch = name
    }

    var branchProblem: String? { onBranch ? SessionWorktree.problem(with: branch, taken: taken) : nil }
    var canStart: Bool { !working && branchProblem == nil }

    func submit() {
        guard canStart else { return }
        problem = nil
        start?(Request(repo: repo, parent: parent, message: message.trimmingCharacters(in: .whitespacesAndNewlines),
                       model: model.isEmpty ? nil : model, effort: effort.isEmpty ? nil : effort,
                       branch: onBranch ? (branch, base) : nil, provider: ChatProvider(rawValue: provider) ?? .claude))
    }
}

struct NewSessionSheet: View {
    @ObservedObject var model: NewSessionModel
    @FocusState private var messageFocused: Bool

    private var modelOptions: [(String, String)] {
        [("", "Default model")] + (model.provider == "codex" ? CodexModels.available : ModelCatalog.choices).map { ($0.id, $0.name) }
    }

    private var effortOptions: [(String, String)] {
        [("", "Default effort")] + (model.provider == "codex" ? CodexModels.efforts.map { ($0, $0) } : EffortLevel.allCases.map { ($0.rawValue, $0.title) })
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Space.l) {
            VStack(alignment: .leading, spacing: Space.xxs) {
                Text(model.parent == nil ? "New session" : "Split off a session").textStyle(TextStyle.title3).foregroundStyle(Color.themeStrong)
                Text(model.parent.map { "From “\($0.displayTitle)” in \(model.repo.name). It starts knowing that conversation." }
                     ?? "In \(model.repo.name)")
                    .textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
                    .fixedSize(horizontal: false, vertical: true)
            }

            TextField("What should the agent do? You can leave it for later.", text: $model.message, axis: .vertical)
                .textFieldStyle(.plain)
                .textStyle(TextStyle.body)
                .lineLimit(3...8)
                .focused($messageFocused)
                .padding(Space.m)
                .background(RoundedRectangle(cornerRadius: Radius.m).fill(Color.themeBackground))
                .overlay(RoundedRectangle(cornerRadius: Radius.m).strokeBorder(messageFocused ? Color.themeInputBorderFocused : Color.themeInputBorder, lineWidth: Stroke.hairline))
                .onSubmit(model.submit)
                .accessibilityLabel("First message")

            HStack(spacing: Space.l) {
                labelled("Agent") {
                    SettingsMenu(selection: $model.provider, options: ChatProvider.allCases.map { ($0.rawValue, $0.name) })
                        .accessibilityLabel("Lead provider").disabled(model.parent != nil)
                }
                labelled("Model") { SettingsMenu(selection: $model.model, options: modelOptions).accessibilityLabel("Model") }
                labelled("Effort") { SettingsMenu(selection: $model.effort, options: effortOptions).accessibilityLabel("Effort") }
                Spacer(minLength: 0)
            }

            VStack(alignment: .leading, spacing: Space.s) {
                Toggle(isOn: $model.onBranch) { Text("On a new branch").textStyle(TextStyle.body).foregroundStyle(Color.themeText) }
                    .toggleStyle(.checkbox)
                if model.onBranch {
                    HStack(spacing: Space.s) {
                        TextField("branch-name", text: Binding(get: { model.branch }, set: model.editBranch))
                            .textFieldStyle(.plain)
                            .textStyle(TextStyle.mono)
                            .padding(.horizontal, Space.s)
                            .frame(height: Metric.field)
                            .background(RoundedRectangle(cornerRadius: Radius.s).fill(Color.themeBackground))
                            .overlay(RoundedRectangle(cornerRadius: Radius.s).strokeBorder(Color.themeInputBorder, lineWidth: Stroke.hairline))
                            .accessibilityLabel("Branch name")
                        Text("from").textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
                        SettingsMenu(selection: $model.base, options: model.bases.map { ($0, $0) }).fixedSize().accessibilityLabel("Base branch")
                    }
                    Text(model.branchProblem ?? "Its own folder, \(SessionWorktree.folder)/\(SessionWorktree.folderName(model.branch)): other sessions keep their files.")
                        .textStyle(TextStyle.caption)
                        .foregroundStyle(model.branchProblem == nil ? Color.themeMuted : Color.themeRemoved)
                        .fixedSize(horizontal: false, vertical: true)
                } else {
                    Text("Works in the repo's own folder. Sessions there take turns: one runs while the others wait.")
                        .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
                }
            }

            if let problem = model.problem {
                Text(problem).textStyle(TextStyle.callout).foregroundStyle(Color.themeRemoved).textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack(spacing: Space.m) {
                Spacer()
                Button("Cancel") { model.cancel?() }
                    .buttonStyle(.flat(.secondary))
                    .keyboardShortcut(.cancelAction)
                Button(model.working ? "Starting…" : "Start session") { model.submit() }
                    .buttonStyle(.flat(.primary))
                    .disabled(!model.canStart)
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(Space.xl)
        .frame(width: Metric.sheetWidth)
        .background(Color.themeRaised)
        .onAppear { messageFocused = true }
    }

    private func labelled<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: Space.xxs) {
            Text(title).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
            content()
        }
    }
}
