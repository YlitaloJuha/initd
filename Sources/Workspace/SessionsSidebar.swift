import SwiftUI

/// What the sidebar asks of the window controller, which does not exist yet when the view is built.
final class SidebarActions: ObservableObject {
    /// Whether the put-aside sessions are unfolded under Earlier.
    @Published var showEarlier = false
    var openSession: ((SessionRecord) -> Void)?
    var newSession: (() -> Void)?
    var archive: ((SessionRecord) -> Void)?
    var rename: ((SessionRecord) -> Void)?
    var reopen: ((SessionRecord) -> Void)?
    /// A new session that starts knowing this one's conversation (the new-session sheet, with a parent).
    var splitOff: ((SessionRecord) -> Void)?
    /// Puts a session on its own branch aside, removing its worktree when nothing would be lost.
    var finish: ((SessionRecord) -> Void)?
    /// Opens the repo menu above the picker at the bottom.
    var repoMenu: ((NSView) -> Void)?
}

/// The sessions of the repo picked at the bottom: newest first, each split-off session under the one it came from,
/// and the put-aside ones folded under Earlier. While the pointer is over the list its order holds still; a session
/// that moves up shows there the next time.
struct SessionList: View {
    @ObservedObject var sessions: SessionIndex
    @ObservedObject var activity: ActivityModel
    let repo: Repo?
    /// False while a screen (Pull requests) is in front, so no session reads as selected.
    let showingRepo: Bool
    @ObservedObject var actions: SidebarActions
    @State private var frozen: [String]?

    var body: some View {
        let live = ordered(currentTree)
        let earlier = repo.map { SessionOrder.archived(sessions.records, repo: $0.id) } ?? []
        let states = Dictionary(activity.conversations.map { ($0.id, $0.state) }, uniquingKeysWith: { first, _ in first })
        VStack(alignment: .leading, spacing: 0) {
            SectionHeader(title: repo?.name ?? "Sessions") {
                Button { actions.newSession?() } label: {
                    Icon("plus").foregroundStyle(Color.themeMuted)
                        .frame(width: Metric.headerAction, height: Metric.headerAction).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .tip("New session", action: #selector(MainWindowController.newSession(_:)))
                .accessibilityLabel("New session")
            }
            ForEach(live, id: \.record.id) { item in
                SessionRow(record: item.record, depth: item.depth, selected: showingRepo && sessions.currentID == item.record.id,
                           state: states[item.record.id] ?? .idle) { actions.openSession?(item.record) }
                    .contextMenu {
                        if !item.record.isEmpty {
                            Button("Rename…") { actions.rename?(item.record) }
                            if !item.record.isReadOnly { Button("Split Off…") { actions.splitOff?(item.record) } }
                            if item.record.hasOwnWorkingCopy {
                                Button("Finish…") { actions.finish?(item.record) }
                            } else {
                                Button("Archive") { actions.archive?(item.record) }
                            }
                        }
                    }
            }
            if !earlier.isEmpty {
                SectionHeader("Earlier", count: earlier.count, isExpanded: $actions.showEarlier)
                    .padding(.top, Space.s)
                    .accessibilityLabel(actions.showEarlier ? "Hide earlier sessions" : "Show earlier sessions")
                    .accessibilityAction { actions.showEarlier.toggle() }
                if actions.showEarlier {
                    ForEach(earlier) { record in
                        SessionRow(record: record, depth: 0, selected: false, state: .idle, faded: true) { actions.reopen?(record) }
                            .tip("Reopen")
                    }
                }
            }
        }
        .onHover { inside in frozen = inside ? currentTree.map(\.record.id) : nil }
    }

    private var currentTree: [(record: SessionRecord, depth: Int)] {
        repo.map { SessionOrder.live(sessions.records, repo: $0.id, current: sessions.currentID) } ?? []
    }

    /// The tree in the order it had when the pointer came in; sessions new since then go first.
    private func ordered(_ tree: [(record: SessionRecord, depth: Int)]) -> [(record: SessionRecord, depth: Int)] {
        guard let frozen else { return tree }
        let place = Dictionary(frozen.enumerated().map { ($1, $0) }, uniquingKeysWith: { first, _ in first })
        return tree.enumerated().sorted { a, b in
            (place[a.element.record.id] ?? -1, a.offset) < (place[b.element.record.id] ?? -1, b.offset)
        }.map(\.element)
    }
}

/// One session: its title, Glim in its state, and its branch or how long ago it was used. While it matters, the
/// state's line goes underneath ("Asks: Which database?"). The accent is only for what needs you.
struct SessionRow: View {
    let record: SessionRecord
    let depth: Int
    let selected: Bool
    let state: NeedsYou.State
    var faded = false
    let action: () -> Void

    private var line: String? {
        switch state {
        case .idle, .stopped: return nil
        case .working, .waiting, .failed, .ready: return state.line
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: Metric.iconGap) {
                if record.isReadOnly {
                    Icon("eye").foregroundStyle(Color.themeMuted)
                        .tip("Read-only: someone else's branch")
                }
                Text(record.displayTitle).lineLimit(1).truncationMode(.tail)
                    .foregroundStyle(faded ? Color.themeMuted : selected ? Color.themeStrong : Color.themeText)
                mark
                Spacer(minLength: Space.xs)
                // What the session has cost so far, quiet, before its branch or age.
                if let cost = SessionCost.label(record.costUSD) {
                    Text(cost).textStyle(TextStyle.caption).monospacedDigit()
                        .foregroundStyle(selected ? Color.themeMuted : Color.themeFaint)
                        .tip("Cost so far (Claude Code's estimate)")
                }
                if record.hasOwnWorkingCopy, let branch = record.branch {
                    Text(branch).textStyle(TextStyle.mono).foregroundStyle(Color.themeFaint).lineLimit(1).truncationMode(.middle)
                        .frame(maxWidth: Metric.sidebarBranch, alignment: .trailing)
                } else if !record.isEmpty {
                    Text(SessionOrder.age(of: record)).textStyle(TextStyle.caption).monospacedDigit()
                        .foregroundStyle(selected ? Color.themeMuted : Color.themeFaint)
                }
            }
            .frame(minHeight: Metric.row)
            if let line {
                Text(line).textStyle(TextStyle.caption).foregroundStyle(selected ? Color.themeText : Color.themeMuted)
                    .lineLimit(1).truncationMode(.tail)
                    .padding(.bottom, Space.xs)
            }
        }
        .font(.token(TextStyle.body))
        .padding(.leading, Metric.sidebarInset + CGFloat(depth) * Metric.indent)
        .padding(.trailing, Metric.sidebarInset)
        .frame(maxWidth: .infinity, alignment: .leading)
        .flatRow(selected: selected)
        .onTapGesture(perform: action)
        .tip(line ?? "")
        // One element for VoiceOver and scripts/press.swift: "Session: Fix the cart rounding, Asks: Which database?"
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Session: " + record.displayTitle + (line.map { ", \($0)" } ?? "")
            + (SessionCost.label(record.costUSD).map { ", cost \($0)" } ?? ""))
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { action() }
    }

    /// Glim, small, in the session's state. Quiet sessions show nothing.
    @ViewBuilder private var mark: some View {
        switch state {
        case .waiting, .working, .ready, .failed: GlimView(state: Glim.state(state))
        case .idle, .stopped: EmptyView()
        }
    }
}

/// The repo picker at the foot of the sidebar: the repo whose sessions are listed, and an orange dot when a session
/// in another repo needs you. A click opens the menu of repos (`MainWindowController.popRepoMenu`).
struct RepoPicker: View {
    @ObservedObject var store: WorkspaceStore
    @ObservedObject var activity: ActivityModel
    let actions: SidebarActions
    @State private var anchor = AnchorBox()

    var body: some View {
        let repo = store.activeRepo
        let othersNeedYou = activity.states.contains { $0.key != repo?.id && $0.value.state.needsYou }
        Button { if let view = anchor.view { actions.repoMenu?(view) } } label: {
            HStack(spacing: Metric.iconGap) {
                Icon("folder").foregroundStyle(Color.themeMuted)
                Text(repo?.name ?? "Choose a repo").textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1)
                if let branch = repo?.branch {
                    Text(branch).textStyle(TextStyle.mono).foregroundStyle(Color.themeFaint).lineLimit(1).truncationMode(.middle)
                }
                Spacer(minLength: Space.xs)
                if othersNeedYou {
                    Circle().fill(Color.themeAccent).frame(width: IconSize.dot, height: IconSize.dot)
                        .tip("A session in another repo needs you")
                }
                Icon("chevron.up.chevron.down").foregroundStyle(Color.themeMuted)
            }
            .padding(.horizontal, Metric.sidebarInset)
            .frame(height: Metric.row)
            .flatRow()
            .background(MenuAnchor(box: anchor))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Repo: " + (repo?.name ?? "none") + (othersNeedYou ? ", another repo needs you" : ""))
    }
}
