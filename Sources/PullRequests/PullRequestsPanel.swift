import SwiftUI

/// The Pull Requests tool window, JetBrains style: the pull requests that involve you, narrowed by state, by yours and
/// by your review asked for, and searched; a click opens one as a tab in the editor (`PullRequestDetailsPage`), its
/// row staying marked here; and a form for a new one. The data and the page in front are the window's
/// `PullRequestStore`, so the tool window opens where it was left.
struct PullRequestsPanel: View {
    @ObservedObject var store: WorkspaceStore

    var body: some View {
        if let controller = MainWindowController.owning(workspace: store) {
            PullRequestsPages(model: controller.pullRequests, workspace: store)
        }
    }
}

private struct PullRequestsPages: View {
    @ObservedObject var model: PullRequestStore
    let workspace: WorkspaceStore

    var body: some View {
        Group {
            switch model.page {
            case .list: PullRequestList(model: model, workspace: workspace)
            case .create: PullRequestCreatePage(model: model, workspace: workspace)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .tint(Color.themeText)
    }
}

// MARK: - The list

private struct PullRequestList: View {
    @ObservedObject var model: PullRequestStore
    @ObservedObject var workspace: WorkspaceStore

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SearchBar(model: model, workspace: workspace)
            FilterBar(model: model)
            Hairline()
            content
        }
        .task(id: model.filter.state) { await model.load(model.filter.state) }
    }

    @ViewBuilder private var content: some View {
        if let problem = model.problem, !model.loaded {
            ProblemNote(problem: problem) { Task { await model.load(model.filter.state, force: true) } }
        } else if !model.loaded {
            HStack(spacing: Space.s) {
                ProgressView().controlSize(.mini)
                Text("Reading pull requests…").textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
            }
            .padding(.horizontal, Metric.sidebarInset)
            .padding(.vertical, Space.m)
        } else {
            let rows = model.rows(home: workspace.activeRepo?.name)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if let note = model.note { NoteLine(note: note).padding(.vertical, Space.s) }
                    if rows.isEmpty {
                        Text(PRList.empty(model.filter, loaded: model.requests(model.filter.state).count))
                            .textStyle(TextStyle.callout)
                            .foregroundStyle(Color.themeFaint)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.horizontal, Metric.sidebarInset)
                            .padding(.vertical, Space.m)
                    }
                    ForEach(rows) { row in
                        PullRequestRow(row: row, workspace: workspace, selected: model.selected == row.id) { open(row) }
                    }
                    ForEach(model.notes, id: \.self) { note in
                        Text(note).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                            .fixedSize(horizontal: false, vertical: true)
                            .padding(.horizontal, Metric.sidebarInset)
                            .padding(.top, Space.m)
                    }
                }
                .padding(.vertical, Space.xs)
            }
        }
    }

    private func open(_ row: PRList.Row) {
        MainWindowController.owning(workspace: workspace)?.showPullRequest(row.id)
    }
}

/// Search, refresh and a new pull request: the top of the list.
private struct SearchBar: View {
    @ObservedObject var model: PullRequestStore
    let workspace: WorkspaceStore
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: Space.xs) {
            HStack(spacing: Space.s) {
                Image(systemName: "magnifyingglass")
                    .font(.system(size: IconSize.small, weight: .semibold))
                    .foregroundStyle(Color.themeMuted)
                    .accessibilityHidden(true)
                TextField("", text: $model.filter.search, prompt: Text("Search").foregroundStyle(Color.themeFaint))
                    .textFieldStyle(.plain)
                    .textStyle(TextStyle.callout)
                    .foregroundStyle(Color.themeText)
                    .focused($focused)
                    .accessibilityLabel("Search pull requests")
                if !model.filter.search.isEmpty {
                    Button { model.filter.search = "" } label: {
                        Image(systemName: "xmark.circle.fill").font(.system(size: IconSize.small)).foregroundStyle(Color.themeMuted)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Clear the search")
                }
            }
            .padding(.horizontal, Space.s)
            .frame(height: Metric.field)
            .background(RoundedRectangle(cornerRadius: Radius.s).fill(Color.themeRaised))
            .overlay(RoundedRectangle(cornerRadius: Radius.s).strokeBorder(focused ? Color.themeInputBorderFocused : Color.themeInputBorder, lineWidth: Stroke.hairline))
            HeaderAction(symbol: "arrow.clockwise", label: "Refresh") { Task { await model.refresh() } }
                .disabled(model.isLoading)
            HeaderAction(symbol: "plus", label: "New pull request") {
                model.note = nil
                model.page = .create
                if let controller = MainWindowController.owning(workspace: workspace) { Task { await controller.preparePullRequestForm() } }
            }
        }
        .padding(.leading, Metric.sidebarInset)
        .padding(.trailing, Metric.sidebarInset - (Metric.headerAction - IconSize.glyph) / 2)
        .padding(.bottom, Space.s)
    }
}

/// Open, Merged, Closed; then Mine and Review requested, each on or off.
private struct FilterBar: View {
    @ObservedObject var model: PullRequestStore

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xs) {
            TextTabs(selection: $model.filter.state, items: PullRequest.State.allCases.map { ($0, $0.title) })
            HStack(spacing: Space.l) {
                filter("Mine", isOn: $model.filter.mine, tip: "Only pull requests you opened")
                filter("Review requested", isOn: $model.filter.reviewRequested, tip: "Only pull requests that ask for your review")
                Spacer(minLength: 0)
            }
        }
        .padding(.horizontal, Metric.sidebarInset)
        .padding(.bottom, Space.s)
    }

    private func filter(_ title: String, isOn: Binding<Bool>, tip: String) -> some View {
        Toggle(isOn: isOn) {
            Text(title).textStyle(TextStyle.callout).foregroundStyle(Color.themeText).lineLimit(1)
        }
        .toggleStyle(.checkbox)
        .fixedSize()
        .tip(tip)
    }
}

/// One pull request: the checks dot, the title and when it was updated; then its number, author and branch, and the
/// review state in a word or two. The whole review state and the checks are in the tooltip.
private struct PullRequestRow: View {
    let row: PRList.Row
    let workspace: WorkspaceStore
    /// Open in the editor now.
    let selected: Bool
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            VStack(alignment: .leading, spacing: Space.xxs) {
                HStack(spacing: Space.s) {
                    ChecksDot(checks: row.checks)
                    Text(row.request.title)
                        .textStyle(TextStyle.body)
                        .foregroundStyle(Color.themeText)
                        .lineLimit(1)
                    Spacer(minLength: Space.xs)
                    Text(row.updated)
                        .textStyle(TextStyle.caption)
                        .monospacedDigit()
                        .foregroundStyle(Color.themeFaint)
                        .fixedSize()
                }
                // The branch takes the room the rest leaves, and is left out when that is too little to read.
                ViewThatFits(in: .horizontal) {
                    facts(branch: true)
                    facts(branch: false)
                }
                .padding(.leading, IconSize.dot + Space.s)
            }
            .padding(.horizontal, Metric.sidebarInset)
            .frame(height: Metric.rowTwoLine)
            .frame(maxWidth: .infinity, alignment: .leading)
            .flatRow(selected: selected)
        }
        .buttonStyle(.plain)
        // The title, then its checks, its review state and when it was updated, each a line of its own.
        .tip(TipDetail(row.request.title,
                       lines: ["\(row.number) by \(row.author)", row.branch, row.checks == .none ? "" : row.checksText,
                               row.review.map { $0.text.prefix(1).uppercased() + $0.text.dropFirst() } ?? "", row.updatedDetail],
                       note: "Click to open it in the editor"))
        .contextMenu { PullRequestMenu(request: row.request, workspace: workspace) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(row.spoken)
        .accessibilityHint("Opens it in the editor")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { open() }
        .accessibilityAction(named: "Open on GitHub") { NSWorkspace.shared.open(row.request.url) }
    }

    /// The second line: number, author, branch, and the review state at the end.
    private func facts(branch: Bool) -> some View {
        HStack(spacing: Space.s) {
            Text(row.number).textStyle(TextStyle.mono).foregroundStyle(Color.themeMuted).fixedSize()
            Text(row.author).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1).fixedSize()
            if branch, !row.branch.isEmpty {
                Text(row.branch)
                    .textStyle(TextStyle.mono)
                    .foregroundStyle(Color.themeMuted)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .frame(minWidth: Metric.rowBranchMin, idealWidth: Metric.rowBranchMin, maxWidth: .infinity, alignment: .leading)
            } else {
                Spacer(minLength: Space.xs)
            }
            if let review = row.reviewShort {
                Text(review.text).textStyle(TextStyle.caption).foregroundStyle(PRTone.colour(review.tone)).lineLimit(1).fixedSize()
            }
        }
    }
}

/// What a row's menu offers.
private struct PullRequestMenu: View {
    let request: PullRequest
    let workspace: WorkspaceStore

    var body: some View {
        let controller = MainWindowController.owning(workspace: workspace)
        Section {
            Button("Show Details") { controller?.showPullRequest(request.id) }
            Button("Open on GitHub") { NSWorkspace.shared.open(request.url) }
            Button("Copy Link") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(request.url.absoluteString, forType: .string)
            }
        }
        Section {
            Button("Review with Claude") { controller?.discussPullRequest(PRDetails(summary: request)) }
                .disabled(controller?.localRepo(for: request.repo) == nil)
        }
    }
}

// MARK: - Shared pieces

/// The checks in one dot: passed, failed, running, or a hollow ring when there are none.
struct ChecksDot: View {
    let checks: PullRequest.Checks

    var body: some View {
        Group {
            switch checks {
            case .none: Circle().strokeBorder(Color.themeFaint, lineWidth: Stroke.hairline)
            case .passed: Circle().fill(Color.themeAdded)
            case .failed: Circle().fill(Color.themeRemoved)
            case .running: Circle().fill(Color.themeModified)
            }
        }
        .frame(width: IconSize.dot, height: IconSize.dot)
        .accessibilityHidden(true)
    }
}

/// The colour of a fact's tone. What asks something of you is the accent: it needs you.
enum PRTone {
    static func colour(_ tone: PRDesk.Fact.Tone) -> Color {
        switch tone {
        case .good: return .themeAdded
        case .bad: return .themeRemoved
        case .strong: return .themeAccent
        case .neutral: return .themeMuted
        }
    }
}

/// What the last action said, under the actions it came from.
struct NoteLine: View {
    let note: PullRequestStore.Note

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.s) {
            if note.working { ProgressView().controlSize(.mini) }
            Text(note.text)
                .textStyle(TextStyle.caption)
                .foregroundStyle(note.failed ? Color.themeRemoved : Color.themeMuted)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
        }
        .padding(.horizontal, Metric.sidebarInset)
    }
}

/// Why there are no pull requests: the GitHub CLI is missing, signed out, or said something else.
private struct ProblemNote: View {
    let problem: GitHubProblem
    let retry: () -> Void

    var body: some View {
        switch problem {
        // The same note wherever pull requests would show (GitHubStatusNote.swift).
        case .missing, .signedOut:
            GitHubStatusNote(state: problem == .missing ? .missing : .signedOut, saysWhy: false) {
                RequirementsModel.shared.check()
                retry()
            }
            .padding(Metric.sidebarInset)
        case .failed(let message):
            VStack(alignment: .leading, spacing: Space.m) {
                Text("Couldn't read pull requests.").textStyle(TextStyle.body.weight(.semibold)).foregroundStyle(Color.themeText)
                Text(verbatim: "The GitHub CLI said: \(message)")
                    .textStyle(TextStyle.callout)
                    .foregroundStyle(Color.themeMuted)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
                Button("Try again", action: retry).buttonStyle(.flat(.secondary, .compact))
            }
            .padding(Metric.sidebarInset)
        }
    }
}

/// A page's top bar: back to the list, the page's name, and its actions.
struct PageBar<Actions: View>: View {
    let title: String
    /// The back arrow's action; nil leaves the arrow out (a pull request in the editor has no list to go back to).
    var back: (() -> Void)?
    @ViewBuilder var actions: () -> Actions

    var body: some View {
        HStack(spacing: Space.xs) {
            if let back { HeaderAction(symbol: "chevron.left", label: "Back to the list", action: back) }
            Text(title).textStyle(TextStyle.callout.weight(.medium)).foregroundStyle(Color.themeText).lineLimit(1)
            Spacer(minLength: Space.xs)
            actions()
        }
        .padding(.horizontal, Metric.sidebarInset - (Metric.headerAction - IconSize.glyph) / 2)
        .padding(.bottom, Space.xs)
    }
}
