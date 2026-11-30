import SwiftUI

/// A new pull request for the repo in front: the branch to merge and its base, a title and a description, which
/// ✦ Write with Claude can fill from the branch's commits. Create publishes it with `gh pr create`, after a
/// confirmation that says so.
struct PullRequestCreatePage: View {
    @ObservedObject var model: PullRequestStore
    let workspace: WorkspaceStore
    @FocusState private var focus: Field?
    @State private var confirming = false

    private enum Field { case title, body }

    private var controller: MainWindowController? { MainWindowController.owning(workspace: workspace) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            PageBar(title: "New pull request", back: { model.note = nil; model.page = .list }) { EmptyView() }
            Hairline()
            ScrollView {
                VStack(alignment: .leading, spacing: Space.l) {
                    Text("In \(workspace.activeRepo?.name ?? "the repo in front")")
                        .textStyle(TextStyle.callout)
                        .foregroundStyle(Color.themeMuted)
                    branches
                    titleField
                    bodyField
                    HStack(spacing: Space.s) {
                        Button { Task { await controller?.draftPullRequest() } } label: {
                            HStack(spacing: Space.xs) {
                                ClaudeMark()
                                Text(model.drafting ? "Writing…" : "Write with Claude")
                            }
                        }
                        .buttonStyle(.flat(.secondary, .compact))
                        .fixedSize()
                        .disabled(model.drafting || model.form.head.isEmpty || model.form.base.isEmpty || model.form.head == model.form.base)
                        .tip("Claude writes the title and description from the branch's commits. Nothing is published.")
                        .accessibilityLabel("Write with Claude")
                        if model.drafting { ProgressView().controlSize(.mini) }
                        Spacer(minLength: 0)
                    }
                    draftToggle
                    VStack(alignment: .leading, spacing: Space.s) {
                        Button(model.publishing ? "Creating…" : "Create pull request") { confirming = true }
                            .intentMotion(.createPullRequest)
                            .buttonStyle(.flat(.secondary, .compact))
                            .fixedSize()
                            .disabled(PRCreate.problem(model.form) != nil || model.publishing)
                            .tip(PRCreate.problem(model.form) ?? "Asks first, then opens it on GitHub")
                        Text(PRCreate.problem(model.form) ?? "Opens it on GitHub, after you confirm. Everyone with access to the repo sees it.")
                            .textStyle(TextStyle.caption)
                            .foregroundStyle(Color.themeMuted)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if let note = model.note { NoteLine(note: note).padding(.horizontal, -Metric.sidebarInset) }
                }
                .padding(Metric.sidebarInset)
            }
        }
        .confirmationDialog(PRCreate.confirmation(model.form).title, isPresented: $confirming) {
            Button(model.form.draft ? "Create draft" : "Create pull request") { Task { await controller?.createPullRequest() } }
        } message: {
            Text(PRCreate.confirmation(model.form).message)
        }
        .onChange(of: model.form.head) { Task { await controller?.checkHeadPushed() } }
    }

    /// The branch to merge and where it goes, JetBrains' way round: base ← head.
    private var branches: some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            HStack(spacing: Space.s) {
                SettingsMenu(selection: $model.form.base, options: model.bases.map { ($0, $0) })
                    .accessibilityLabel("Base branch")
                    .tip("Where the changes go")
                Text("←").textStyle(TextStyle.body).foregroundStyle(Color.themeMuted).accessibilityHidden(true)
                SettingsMenu(selection: $model.form.head, options: model.heads.map { ($0, $0) })
                    .accessibilityLabel("Branch to merge")
                    .tip("The branch with the changes")
            }
            if !model.headPushed, !model.form.head.isEmpty {
                Text("\(model.form.head) is not on the remote yet: push it before you create the pull request.")
                    .textStyle(TextStyle.caption)
                    .foregroundStyle(Color.themeModified)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var titleField: some View {
        TextField("", text: $model.form.title, prompt: Text("Title").foregroundStyle(Color.themeFaint), axis: .vertical)
            .textFieldStyle(.plain)
            .textStyle(TextStyle.body)
            .foregroundStyle(Color.themeText)
            .lineLimit(1...3)
            .focused($focus, equals: .title)
            .padding(.horizontal, Space.s)
            .padding(.vertical, Space.xs)
            .frame(minHeight: Metric.field)
            .background(RoundedRectangle(cornerRadius: Radius.s).fill(Color.themeRaised))
            .overlay(RoundedRectangle(cornerRadius: Radius.s).strokeBorder(focus == .title ? Color.themeInputBorderFocused : Color.themeInputBorder, lineWidth: Stroke.hairline))
            .accessibilityLabel("Title")
    }

    private var bodyField: some View {
        ZStack(alignment: .topLeading) {
            TextEditor(text: $model.form.body)
                .font(.token(TextStyle.body))
                .foregroundStyle(Color.themeText)
                .scrollContentBackground(.hidden)
                .focused($focus, equals: .body)
                .padding(.horizontal, Space.xs)
                .padding(.vertical, Space.s)
                .accessibilityLabel("Description")
            if model.form.body.isEmpty {
                Text("Description, in markdown")
                    .textStyle(TextStyle.body)
                    .foregroundStyle(Color.themeFaint)
                    .padding(.horizontal, Space.s + Space.xxs)
                    .padding(.vertical, Space.s)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
        }
        .frame(minHeight: Metric.commitMessageMax)
        .background(RoundedRectangle(cornerRadius: Radius.m).fill(Color.themeRaised))
        .overlay(RoundedRectangle(cornerRadius: Radius.m).strokeBorder(focus == .body ? Color.themeInputBorderFocused : Color.themeInputBorder, lineWidth: Stroke.hairline))
    }

    private var draftToggle: some View {
        Toggle(isOn: $model.form.draft) {
            Text("Open as a draft").textStyle(TextStyle.body).foregroundStyle(Color.themeText)
        }
        .toggleStyle(.checkbox)
        .tip("A draft can't be merged until it is marked ready")
    }
}
