import SwiftUI

/// One pull request, as a tab in the editor (JetBrains opens it there too, leaving the tool window its list): what
/// it is and where it goes, what you and Claude can do with it, its description, then its checks, reviewers, files
/// and commits. A file opens as a diff in another editor tab; the conversation opens as a page there. The review box
/// at the foot publishes only when you press a button and confirm.
struct PullRequestDetailsPage: View {
    @ObservedObject var model: PullRequestStore
    let workspace: WorkspaceStore
    let id: String

    private var controller: MainWindowController? { MainWindowController.owning(workspace: workspace) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let pr = model.shown(id: id) {
                ScrollViewReader { proxy in
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            PageBar(title: "\(pr.repoName)#\(pr.number)") {
                                if model.detailsLoading.contains(id) { ProgressView().controlSize(.mini) }
                                HeaderAction(symbol: "arrow.clockwise", label: "Refresh") { Task { await model.refresh(id: id) } }
                                HeaderAction(symbol: "arrow.up.right.square", label: "Open on GitHub") { NSWorkspace.shared.open(pr.url) }
                            }
                            .padding(.top, Space.m)
                            DetailsHeader(pr: pr, depth: model.request(id: id).map(ReviewDepth.init), now: model.now)
                            DetailsActions(pr: pr, cloned: controller?.localRepo(for: pr.repo) != nil, workspace: workspace)
                            if let note = model.note { NoteLine(note: note).padding(.top, Space.s) }
                            if let problem = model.detailsProblem[id] {
                                NoteLine(note: .init(text: problem, failed: true)).padding(.top, Space.s)
                            }
                            description(pr)
                            DetailsSections(model: model, pr: pr, cloned: controller?.localRepo(for: pr.repo) != nil, workspace: workspace)
                            if pr.state == .open {
                                ReviewBox(model: model, pr: pr, workspace: workspace).id(PullRequestStore.reviewBox)
                            }
                        }
                        // A reading column, as a document has: lines of description and rows of files stay short enough to follow.
                        .frame(maxWidth: Metric.readingWidth, alignment: .leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, Space.m)
                        .padding(.bottom, Space.l)
                    }
                    // Launch actions bring a part of the page into view (the review box).
                    .onChange(of: model.scrollTarget) {
                        guard let target = model.scrollTarget else { return }
                        proxy.scrollTo(target, anchor: .bottom)
                        model.scrollTarget = nil
                    }
                }
            } else {
                EmptyState(symbol: "arrow.triangle.pull", title: "This pull request is not in the list any more",
                           detail: "Open it again from the Pull Requests tool window.")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color.themeBackground)
        .tint(Color.themeText)
        .task(id: id) {
            // Opened from a saved tab after a relaunch: the list is read first, so the pull request can be found.
            if model.request(id: id) == nil { await model.load(model.filter.state) }
            await model.loadDetails(id: id)
        }
    }

    @ViewBuilder private func description(_ pr: PRDetails) -> some View {
        let text = pr.body.trimmingCharacters(in: .whitespacesAndNewlines)
        Group {
            if text.isEmpty {
                Text("No description.").textStyle(TextStyle.callout).foregroundStyle(Color.themeFaint)
            } else {
                MarkdownText(markdown: text).accessibilityLabel("Description")
            }
        }
        .padding(.horizontal, Metric.sidebarInset)
        .padding(.vertical, Space.l)
    }
}

/// The title, its state and who opened it when, the branches it joins, its size and how carefully to read it.
private struct DetailsHeader: View {
    let pr: PRDetails
    let depth: ReviewDepth?
    let now: Date

    var body: some View {
        VStack(alignment: .leading, spacing: Space.s) {
            Text(pr.title)
                .textStyle(TextStyle.title3)
                .foregroundStyle(Color.themeStrong)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
                .accessibilityAddTraits(.isHeader)
            HStack(spacing: Space.s) {
                StateBadge(pr: pr)
                Text(pr.opened(now: now)).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1)
            }
            HStack(spacing: Space.xs) {
                Icon("arrow.triangle.branch", size: IconSize.small).foregroundStyle(Color.themeMuted).accessibilityHidden(true)
                Text(pr.branches)
                    .textStyle(TextStyle.mono)
                    .foregroundStyle(Color.themeText)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .textSelection(.enabled)
            }
            .tip("Merges \(pr.head) into \(pr.base)")
            .accessibilityElement(children: .combine)
            .accessibilityLabel("Merges \(pr.head) into \(pr.base)")
            HStack(spacing: Space.s) {
                (Text(verbatim: "+" + PRPaths.count(pr.additions)).foregroundStyle(Color.themeAdded)
                    + Text(verbatim: " −" + PRPaths.count(pr.deletions)).foregroundStyle(Color.themeRemoved)
                    + Text(verbatim: " · \(PRPaths.count(pr.changedFiles)) \(pr.changedFiles == 1 ? "file" : "files")").foregroundStyle(Color.themeMuted))
                    .textStyle(TextStyle.caption)
                    .monospacedDigit()
                    .tip(TipText.lineCounts(added: pr.additions, removed: pr.deletions, files: pr.changedFiles))
                if let depth {
                    Text(depth.tier.rawValue)
                        .textStyle(TextStyle.caption.weight(.medium))
                        .foregroundStyle(depth.tier == .careful ? Color.themeModified : Color.themeMuted)
                        .tip(depth.explanation)
                }
                ForEach(pr.labels, id: \.self) { label in
                    Text(label)
                        .textStyle(TextStyle.caption)
                        .foregroundStyle(Color.themeMuted)
                        .padding(.horizontal, Space.xs)
                        .overlay(RoundedRectangle(cornerRadius: Radius.s).strokeBorder(Color.themeBorder, lineWidth: Stroke.hairline))
                }
            }
        }
        .padding(.horizontal, Metric.sidebarInset)
        .padding(.top, Space.m)
    }
}

/// Open, Draft, Merged or Closed, in the colour GitHub gives each.
private struct StateBadge: View {
    let pr: PRDetails

    var body: some View {
        Text(pr.stateText)
            .textStyle(TextStyle.micro)
            .foregroundStyle(colour)
            .padding(.horizontal, Metric.badgePad)
            .frame(height: Metric.badge)
            .overlay(Capsule().strokeBorder(colour, lineWidth: Stroke.hairline))
            .fixedSize()
    }

    private var colour: Color {
        switch pr.state {
        case .open: return pr.isDraft ? .themeMuted : .themeAdded
        case .merged: return .themeIconPurple
        case .closed: return .themeRemoved
        }
    }
}

/// Check out, and Claude's look at it. Open on GitHub is in the bar above.
private struct DetailsActions: View {
    let pr: PRDetails
    let cloned: Bool
    let workspace: WorkspaceStore

    private var controller: MainWindowController? { MainWindowController.owning(workspace: workspace) }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: Space.s) { checkOut; claude; Spacer(minLength: 0) }
            VStack(alignment: .leading, spacing: Space.s) { checkOut; claude }
        }
        .padding(.horizontal, Metric.sidebarInset)
        .padding(.top, Space.l)
    }

    private var checkOut: some View {
        Button("Check out") { Task { await controller?.checkOutPullRequest(pr) } }
            .intentMotion(.checkout)
            .buttonStyle(.flat(.secondary, .compact))
            .fixedSize()
            .disabled(!cloned || pr.state != .open)
            .tip(cloned ? "Switches \(pr.repoName) to \(PRGit.localBranch(number: pr.number, head: pr.head, crossRepository: pr.crossRepository)), fetched from origin. Uncommitted changes come along."
                 : "\(pr.repoName) is not cloned in this workspace")
            .accessibilityLabel("Check out \(pr.head)")
    }

    private var claude: some View {
        Button { controller?.discussPullRequest(pr) } label: {
            HStack(spacing: Space.xs) {
                ClaudeMark()
                Text("Review with Claude")
            }
        }
        .intentMotion(.review)
        .buttonStyle(.flat(.secondary, .compact))
        .fixedSize()
        .disabled(!cloned)
        .tip(cloned ? "Claude reads the pull request with gh and tells you what it changes, its risks and what to check. Nothing is published."
             : "\(pr.repoName) is not cloned in this workspace")
        .accessibilityLabel("Review with Claude")
    }
}

/// Checks, reviewers, files, commits and the conversation, each a section that folds.
private struct DetailsSections: View {
    @ObservedObject var model: PullRequestStore
    let pr: PRDetails
    let cloned: Bool
    let workspace: WorkspaceStore
    @State private var folded: Set<String> = []
    /// Checks that all passed start folded: their header already says so.
    @State private var checksOpen: Bool?

    private var controller: MainWindowController? { MainWindowController.owning(workspace: workspace) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            section("Checks", count: pr.checks.count, detail: pr.checks.isEmpty ? nil : pr.checksText,
                    isOpen: Binding(get: { checksOpen ?? (pr.overallChecks != .passed) }, set: { checksOpen = $0 })) {
                if pr.checks.isEmpty { empty("No checks ran.") }
                ForEach(Array(pr.checks.enumerated()), id: \.offset) { _, check in checkRow(check) }
            }
            section("Reviewers", count: pr.reviewers.count, isOpen: open("reviewers")) {
                if pr.reviewers.isEmpty { empty("Nobody is asked to review.") }
                ForEach(pr.reviewers, id: \.name) { reviewerRow($0) }
            }
            section("Files", count: pr.changedFiles, isOpen: open("files")) {
                ForEach(pr.files, id: \.path) { fileRow($0) }
                if pr.changedFiles > pr.files.count {
                    empty("\(pr.changedFiles - pr.files.count) more on GitHub.")
                }
            }
            section("Commits", count: pr.complete ? pr.commits.count : nil, isOpen: open("commits")) {
                if !pr.complete { empty("Reading…") }
                ForEach(pr.commits, id: \.oid) { commitRow($0) }
            }
            section("Conversation", count: pr.complete ? pr.conversation.count : nil, isOpen: open("conversation")) {
                if pr.complete {
                    Button { controller?.openPullRequestConversation(pr) } label: {
                        HStack(spacing: Metric.iconGap) {
                            Icon("doc.text").foregroundStyle(Color.themeMuted).accessibilityHidden(true)
                            Text("Open in the editor").textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1)
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, Metric.sidebarInset)
                        .frame(height: Metric.rowDense)
                        .flatRow()
                    }
                    .buttonStyle(.plain)
                    .tip("The description, comments and reviews as one page in the editor")
                    .accessibilityLabel("Open the conversation in the editor")
                    empty(latest)
                } else {
                    empty("Reading…")
                }
            }
        }
        .padding(.top, Space.xs)
    }

    /// The latest word, under the way in.
    private var latest: String {
        guard let last = pr.conversation.last else { return "No comments yet." }
        let when = last.date.map { " \(PRAge.long(from: $0, to: model.now)) ago" } ?? ""
        return "Latest: \(last.author) \(last.verb)\(when)."
    }

    private func open(_ name: String) -> Binding<Bool> {
        Binding(get: { !folded.contains(name) }, set: { if $0 { folded.remove(name) } else { folded.insert(name) } })
    }

    @ViewBuilder private func section<Content: View>(_ title: String, count: Int?, detail: String? = nil, isOpen: Binding<Bool>,
                                                     @ViewBuilder content: () -> Content) -> some View {
        Hairline()
        SectionHeader(title, count: count, detail: detail, isExpanded: isOpen)
            .padding(.vertical, Space.xs)
            .accessibilityAction(named: isOpen.wrappedValue ? "Fold \(title)" : "Unfold \(title)") { isOpen.wrappedValue.toggle() }
        if isOpen.wrappedValue {
            VStack(alignment: .leading, spacing: 0) { content() }
                .padding(.bottom, Space.s)
        }
    }

    private func empty(_ text: String) -> some View {
        Text(text)
            .textStyle(TextStyle.callout)
            .foregroundStyle(Color.themeFaint)
            .padding(.horizontal, Metric.sidebarInset)
            .padding(.vertical, Space.xxs)
    }

    // MARK: Rows

    private func checkRow(_ check: PRDetails.Check) -> some View {
        Button { if let url = check.url { NSWorkspace.shared.open(url) } } label: {
            HStack(spacing: Metric.iconGap) {
                ChecksDot(checks: check.state).frame(width: IconSize.box)
                Text(check.name).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1)
                if let workflow = check.workflow {
                    Text(workflow).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1)
                }
                Spacer(minLength: Space.xs)
                Text(Self.word(check.state)).textStyle(TextStyle.caption).foregroundStyle(check.state == .failed ? Color.themeRemoved : Color.themeMuted)
            }
            .padding(.horizontal, Metric.sidebarInset)
            .frame(height: Metric.rowDense)
            .flatRow()
        }
        .buttonStyle(.plain)
        .disabled(check.url == nil)
        .tip(TipDetail(check.name, lines: [check.workflow.map { "Workflow: " + $0 } ?? "", Self.word(check.state).prefix(1).uppercased() + Self.word(check.state).dropFirst()],
                       note: check.url == nil ? nil : "Click to open its log on GitHub"))
        .accessibilityLabel("\(check.name), \(Self.word(check.state))")
    }

    private static func word(_ state: PullRequest.Checks) -> String {
        switch state {
        case .none: return "no result"
        case .passed: return "passed"
        case .running: return "running"
        case .failed: return "failed"
        }
    }

    private func reviewerRow(_ reviewer: PRDetails.Reviewer) -> some View {
        HStack(spacing: Metric.iconGap) {
            Image(systemName: Self.symbol(reviewer.state))
                .font(.system(size: IconSize.glyph))
                .foregroundStyle(Self.colour(reviewer.state))
                .frame(width: IconSize.box)
                .accessibilityHidden(true)
            Text(reviewer.isTeam ? "\(reviewer.name) (team)" : reviewer.name)
                .textStyle(TextStyle.body)
                .foregroundStyle(reviewer.name.caseInsensitiveCompare(model.viewer) == .orderedSame ? Color.themeStrong : Color.themeText)
                .lineLimit(1)
            Spacer(minLength: Space.xs)
            Text(reviewer.stateText).textStyle(TextStyle.caption).foregroundStyle(Self.colour(reviewer.state)).lineLimit(1)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
        .tip(TipText.review(Self.reviewKey(reviewer.state), by: reviewer.isTeam ? "The \(reviewer.name) team" : reviewer.name))
        .accessibilityElement(children: .combine)
    }

    /// GitHub's word for a reviewer's state, as `TipText.review` reads it.
    private static func reviewKey(_ state: PRDetails.Reviewer.State) -> String {
        switch state {
        case .requested: return "PENDING"
        case .approved: return "APPROVED"
        case .changesRequested: return "CHANGES_REQUESTED"
        case .commented: return "COMMENTED"
        case .dismissed: return "DISMISSED"
        }
    }

    private static func symbol(_ state: PRDetails.Reviewer.State) -> String {
        switch state {
        case .requested: return "clock"
        case .approved: return "checkmark.circle"
        case .changesRequested: return "exclamationmark.circle"
        case .commented: return "text.bubble"
        case .dismissed: return "minus.circle"
        }
    }

    private static func colour(_ state: PRDetails.Reviewer.State) -> Color {
        switch state {
        case .approved: return .themeAdded
        case .changesRequested: return .themeRemoved
        default: return .themeMuted
        }
    }

    private func fileRow(_ file: PullRequest.File) -> some View {
        let name = (file.path as NSString).lastPathComponent
        let folder = (file.path as NSString).deletingLastPathComponent
        let colour: Color = file.change == .added ? .themeAdded : file.change == .deleted ? .themeRemoved : .themeModified
        return Button { Task { await controller?.openPullRequestFile(pr, path: file.path) } } label: {
            HStack(spacing: Metric.iconGap) {
                FileIconView(kind: FileKind.of(path: file.path, isDirectory: false))
                Text(name).textStyle(TextStyle.body).foregroundStyle(colour).lineLimit(1).truncationMode(.middle).layoutPriority(1)
                if !folder.isEmpty {
                    Text(folder).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1).truncationMode(.head)
                }
                Spacer(minLength: Space.xs)
                (Text(verbatim: "+\(file.additions)").foregroundStyle(Color.themeAdded) + Text(verbatim: " −\(file.deletions)").foregroundStyle(Color.themeRemoved))
                    .textStyle(TextStyle.caption)
                    .monospacedDigit()
                    .fixedSize()
            }
            .padding(.horizontal, Metric.sidebarInset)
            .frame(height: Metric.rowDense)
            .flatRow()
        }
        .buttonStyle(.plain)
        .tip(cloned ? "Shows the changes in the editor" : "Opens on GitHub: \(pr.repoName) is not cloned in this workspace")
        .accessibilityLabel("\(name), \(file.change.rawValue.lowercased()), \(file.additions) added, \(file.deletions) removed")
        .accessibilityHint(cloned ? "Shows the changes in the editor" : "Opens on GitHub")
        .contextMenu {
            Button("Show Changes") { Task { await controller?.openPullRequestFile(pr, path: file.path) } }
            Button("Open on GitHub") { NSWorkspace.shared.open(pr.gitHubURL(for: file.path)) }
            Button("Copy Path") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(file.path, forType: .string)
            }
        }
    }

    private func commitRow(_ commit: PRDetails.Commit) -> some View {
        VStack(alignment: .leading, spacing: Space.xxs) {
            Text(commit.headline).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(2).fixedSize(horizontal: false, vertical: true)
            HStack(spacing: Space.s) {
                Text(commit.short).textStyle(TextStyle.mono).foregroundStyle(Color.themeMuted)
                Text(commit.author).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1)
                if let date = commit.date {
                    Text(PRAge.long(from: date, to: model.now) + " ago").textStyle(TextStyle.caption).foregroundStyle(Color.themeFaint).lineLimit(1)
                }
            }
        }
        .padding(.horizontal, Metric.sidebarInset)
        .padding(.vertical, Space.xs)
        .frame(maxWidth: .infinity, alignment: .leading)
        .tip(commit.body.isEmpty ? commit.oid : commit.body)
        .accessibilityElement(children: .combine)
        .contextMenu {
            Button("Open on GitHub") { if let url = URL(string: pr.url.absoluteString + "/commits/" + commit.oid) { NSWorkspace.shared.open(url) } }
            Button("Copy Hash") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(commit.oid, forType: .string)
            }
        }
    }
}

/// Your review: the words, then Approve, Request changes or Comment. Each publishes to GitHub as you, so each asks
/// first, in words that say so. Your own pull request can only be commented on.
private struct ReviewBox: View {
    @ObservedObject var model: PullRequestStore
    let pr: PRDetails
    let workspace: WorkspaceStore
    @FocusState private var focused: Bool
    @State private var confirming: PRReview.Kind?

    private var isAuthor: Bool { pr.author.caseInsensitiveCompare(model.viewer) == .orderedSame }
    private var text: Binding<String> {
        Binding(get: { model.reviewText[pr.id] ?? "" }, set: { model.reviewText[pr.id] = $0 })
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Space.s) {
            Hairline().padding(.horizontal, -Metric.sidebarInset)
            SectionHeader("Your review", inset: 0)
            ZStack(alignment: .topLeading) {
                TextEditor(text: text)
                    .font(.token(TextStyle.body))
                    .foregroundStyle(Color.themeText)
                    .scrollContentBackground(.hidden)
                    .focused($focused)
                    .padding(.horizontal, Space.xs)
                    .padding(.vertical, Space.s)
                    .accessibilityLabel("Review comment")
                if text.wrappedValue.isEmpty {
                    Text(isAuthor ? "Comment on your pull request" : "Say what you think")
                        .textStyle(TextStyle.body)
                        .foregroundStyle(Color.themeFaint)
                        .padding(.horizontal, Space.s + Space.xxs)
                        .padding(.vertical, Space.s)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
            .frame(minHeight: Metric.commitMessageMin, maxHeight: Metric.commitMessageMax)
            .fixedSize(horizontal: false, vertical: true)
            .background(RoundedRectangle(cornerRadius: Radius.m).fill(Color.themeRaised))
            .overlay(RoundedRectangle(cornerRadius: Radius.m).strokeBorder(focused ? Color.themeInputBorderFocused : Color.themeInputBorder, lineWidth: Stroke.hairline))
            if isAuthor {
                button(.comment, style: .secondary)
            } else {
                // All three in a row when they fit; else Approve and Comment, with Request changes under them.
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: Space.s) {
                        button(.approve, style: .secondary)
                        button(.requestChanges, style: .ghost)
                        button(.comment, style: .ghost)
                    }
                    VStack(alignment: .leading, spacing: Space.xs) {
                        HStack(spacing: Space.s) {
                            button(.approve, style: .secondary)
                            button(.comment, style: .ghost)
                        }
                        button(.requestChanges, style: .ghost)
                    }
                }
            }
            Text("Publishes to GitHub as \(model.viewer.isEmpty ? "you" : model.viewer), after you confirm.")
                .textStyle(TextStyle.caption)
                .foregroundStyle(Color.themeMuted)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .padding(.top, Space.l)
        .confirmationDialog(confirming.map { PRReview.confirmation($0, number: pr.number, viewer: model.viewer).title } ?? "",
                            isPresented: Binding(get: { confirming != nil }, set: { if !$0 { confirming = nil } })) {
            if let kind = confirming {
                Button(kind.confirmTitle) {
                    let controller = MainWindowController.owning(workspace: workspace)
                    Task { await controller?.publishReview(kind, on: pr) }
                }
            }
        } message: {
            Text(confirming.map { PRReview.confirmation($0, number: pr.number, viewer: model.viewer).message } ?? "")
        }
    }

    private func button(_ kind: PRReview.Kind, style: FlatButtonStyle.Kind) -> some View {
        let problem = PRReview.problem(kind, body: text.wrappedValue, isAuthor: isAuthor, isOpen: pr.state == .open)
        return Button(kind.title) { confirming = kind }
            .buttonStyle(.flat(style, .compact))
            .fixedSize()
            .disabled(problem != nil || model.publishing)
            .tip(problem ?? "Asks first, then publishes to GitHub")
            .accessibilityLabel(kind.title)
    }
}
