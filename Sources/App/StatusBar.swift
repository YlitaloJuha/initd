import AppKit
import SwiftUI

/// What the status bar shows. Every slot is optional: a slot with no value shows nothing, never a placeholder.
///
/// The window fills the repo side (branch, sync, changes), the running scripts and the open file's side
/// (position, language). Claude's slots are for the packages that know them: set them on
/// `MainWindowController.status` and the bar follows.
///
///     controller.status.claude = .working                     // .waiting, .review, .failed, .ready (quiet), or nil to hide
///                                                            // (MainWindowController+Glim.swift sets it from the needs-you state)
///     controller.status.model = "Opus"
///     controller.status.context = 0.62                       // the share of the context window in use
///     controller.status.permissionMode = "Plan"
///     controller.status.onModel = { anchor in … }            // optional: makes the slot a button; pop a menu from `anchor`
///
/// The accent appears in the bar only for `.waiting`, and for context or plan usage at 80 % or more.
final class StatusBarModel: ObservableObject {
    /// Claude's state in the conversation in front. Each shows Glim in that state, beside the model's name.
    enum ClaudeState: Equatable {
        /// Quiet: nothing runs (Glim alone, no words).
        case ready
        /// No clock here: the turn's time is on the working line above the composer, the one place it lives.
        case working
        case waiting
        /// Waiting, with the conversation in view: the accent mark without words, since the working line above the
        /// composer says it (`WorkingLine.statusSaysWaiting`).
        case waitingInView
        /// The turn finished and has not been looked at.
        case review
        case failed

        /// Glim's state for this slot.
        var glim: Glim.State {
            switch self {
            case .ready: return .quiet
            case .working: return .working
            case .waiting, .waitingInView: return .needsYou
            case .review: return .ready
            case .failed: return .failed
            }
        }
    }

    // Repo
    @Published var branch: String?
    @Published var branchIsReadOnly = false
    @Published var ahead = 0
    @Published var behind = 0
    @Published var hasUpstream = true
    @Published var changes = 0

    // Claude (set by other packages)
    @Published var claude: ClaudeState?
    @Published var model: String?
    @Published var context: Double?
    @Published var permissionMode: String?
    /// The fuller of the plan's five-hour and seven-day windows, 0…1.
    @Published var usage: Double?
    /// "5 h 45 % · week 20 %" (`PlanUsage.text`), always shown.
    @Published var usageText = "Usage"
    /// Hover text: tokens, cost estimate and model id; each usage window and when it resets.
    @Published var contextHelp: String?
    @Published var usageHelp: String?
    /// Detail popovers for the model, context and usage slots (`TipText`); the help lines above when nil.
    @Published var modelTip: TipDetail?
    @Published var contextTip: TipDetail?
    @Published var usageTip: TipDetail?
    /// The repo the sync and changes slots are about: their popovers ask git for the commits and files.
    @Published var repoURL: URL?
    /// From 80 % up, context and usage take the accent: they will need the user soon.
    @Published var contextNeedsYou = false
    @Published var usageNeedsYou = false

    // Scripts run from the file tree: each one running, with its clock, and the last result for a while.
    @Published var scripts = ScriptRunList()

    // The open file
    @Published var selection: TextSelection?
    @Published var language: String?
    /// Its path, repo › folder › file, at the bar's left end.
    @Published var path: [Crumb] = []

    /// Actions. A slot whose action is nil is plain text. Each receives a view to hang a menu from.
    /// A segment of the path: its index.
    var onCrumb: ((Int, NSView) -> Void)?
    var onBranch: ((NSView) -> Void)?
    var onChanges: (() -> Void)?
    var onRuns: ((NSView) -> Void)?
    var onClaude: ((NSView) -> Void)?
    var onModel: ((NSView) -> Void)?
    var onContext: ((NSView) -> Void)?
    var onUsage: ((NSView) -> Void)?
    var onPermissionMode: ((NSView) -> Void)?
}

/// The 22 pt bar across the bottom of the window, JetBrains style: `callout` text with tabular digits in `muted`,
/// `text` and a `hover` fill under the pointer. Left, the open file's path. Right, Claude, what is running, the
/// repo's sync and changes, then the open file's position and language. The branch is in the toolbar.
struct StatusBarView: View {
    @ObservedObject var model: StatusBarModel

    var body: some View {
        HStack(spacing: Space.xxs) {
            // The open file's path is in the editor's bar under its tabs (`BreadcrumbBar`), not here: one place.
            Spacer(minLength: Space.m)
            claude
            if let name = model.model {
                StatusItem(text: name, tip: model.modelTip ?? TipDetail("Model", note: "Click to change it"), label: "Model \(name)", action: model.onModel)
            }
            if let context = model.context {
                let text = StatusText.context(context)
                StatusItem(symbol: "circle.dashed", text: text, tip: model.contextTip ?? TipDetail(text: model.contextHelp ?? "Context window in use"), label: "Context \(text) used",
                           tint: model.contextNeedsYou ? .themeAccent : nil, action: model.onContext)
            }
            // Always there, so usage can be followed: the account's two windows, "Usage" until the CLI first reports.
            StatusItem(symbol: "gauge.with.dots.needle.33percent", text: model.usageText,
                       tip: model.usageTip ?? TipDetail("Plan usage", lines: [model.usageHelp ?? "Shown once Claude has replied in any session"]),
                       label: "Plan usage \(model.usageText)", tint: model.usageNeedsYou ? .themeAccent : nil, action: model.onUsage)
            if let mode = model.permissionMode {
                StatusItem(text: mode, tip: TipText.permissionMode(mode), label: "Permission mode \(mode)", action: model.onPermissionMode)
            }
            if model.scripts.ticks(at: Date()) {
                TimelineView(.periodic(from: .now, by: 1)) { context in scripts(at: context.date) }
            }
            if model.branch != nil, let sync = StatusText.sync(ahead: model.ahead, behind: model.behind) {
                let help = StatusText.syncHelp(ahead: model.ahead, behind: model.behind, hasUpstream: model.hasUpstream)
                let tip = TipText.sync(ahead: model.ahead, behind: model.behind, hasUpstream: model.hasUpstream, branch: model.branch)
                StatusItem(text: sync, tip: tip, label: help,
                           load: model.repoURL.map { TipLoads.sync(repo: $0, ahead: model.ahead, behind: model.behind, hasUpstream: model.hasUpstream, branch: model.branch) })
            }
            if model.branch != nil, let changes = StatusText.changes(model.changes) {
                StatusItem(dot: .themeModified, text: changes, tip: TipText.changes(model.changes), label: "\(changes) files",
                           load: model.repoURL.map { TipLoads.changes(repo: $0, count: model.changes) }, action: model.onChanges.map { open in { _ in open() } })
            }
            if let selection = model.selection {
                let tip = TipText.position(line: selection.line, column: selection.column, endLine: selection.endLine, length: selection.length, totalLines: nil)
                // Who last changed the line the cursor is on, once git answers.
                StatusItem(text: StatusText.position(selection), tip: tip, label: StatusText.positionLabel(selection),
                           load: openFile.map { TipLoads.blame(of: $0, line: selection.line, base: tip) })
            }
            if let language = model.language {
                StatusItem(text: language, tip: TipDetail("Language: " + language, lines: ["How the open file is coloured"]), label: "Language \(language)")
            }
        }
        .padding(.horizontal, Space.m)
        .frame(height: Metric.statusBar)
        .frame(maxWidth: .infinity)

    }

    /// The open file, for the line's blame: the path's last segment.
    private var openFile: URL? {
        model.path.last.flatMap { $0.isFile ? URL(fileURLWithPath: $0.path) : nil }
    }

    /// The open file's path: each segment lists its folder's files, the file itself lists those beside it.
    @ViewBuilder private var path: some View {
        let crumbs = model.path
        ForEach(Array(crumbs.enumerated()), id: \.offset) { index, crumb in
            if index > 0 {
                Image(systemName: "chevron.right")
                    .font(.system(size: IconSize.small))
                    .foregroundStyle(Color.themeFaint)
                    .accessibilityHidden(true)
            }
            let tip = TipDetail(crumb.title, lines: [crumb.isFile ? "A file in this folder" : "A folder of the open file's path"],
                                note: crumb.isFile ? "Click for the files beside it" : "Click for its files")
            StatusItem(symbol: crumb.isFile ? "doc" : nil, text: crumb.title, tip: tip,
                       label: crumb.isFile ? "\(crumb.title), show files beside it" : "\(crumb.title), show its files",
                       tint: index == crumbs.count - 1 ? .themeText : nil, maxWidth: Metric.statusBranchMax,
                       load: crumb.isFile ? TipLoads.history(of: URL(fileURLWithPath: crumb.path), base: tip) : nil,
                       action: model.onCrumb.map { open in { view in open(index, view) } })
        }
    }

    /// The running scripts, each named with its clock; once none runs, the last result until it goes quiet.
    @ViewBuilder private func scripts(at now: Date) -> some View {
        let list = model.scripts
        if let text = list.statusText(at: now) {
            let result = list.running.isEmpty ? list.lastResult(at: now) : nil
            let help = list.statusHelp(at: now) + (result == nil ? "\nShow or stop them" : "")
            StatusItem(symbol: result.map(Self.symbol) ?? "play.fill", text: text, tip: TipDetail(text: help), label: list.statusHelp(at: now),
                       tint: result.flatMap { if case .failed = $0.outcome { return Color.themeRemoved } else { return nil } },
                       maxWidth: Metric.statusBranchMax, action: model.onRuns)
        }
    }

    /// A run's glyph once it ended: passed, failed or stopped.
    static func symbol(_ run: ScriptRun) -> String {
        switch run.outcome {
        case nil: return "play.fill"
        case .passed: return "checkmark"
        case .failed: return "xmark"
        case .stopped: return "stop.fill"
        }
    }

    @ViewBuilder private var claude: some View {
        switch model.claude {
        case .waiting:
            StatusItem(glim: .needsYou, text: "Waiting for you", tip: TipDetail("Claude is waiting for you", lines: ["A question, a plan or a permission needs your answer"], note: "Click to go to it"), label: "Claude is waiting for you", tint: .themeAccent, action: model.onClaude)
        case .waitingInView:
            StatusItem(glim: .needsYou, text: "", tip: TipDetail("Claude is waiting for you", lines: ["The answer it needs is in the conversation in front"]), label: "Claude is waiting for you", tint: .themeAccent, action: model.onClaude)
        case .working:
            StatusItem(glim: .working, text: "Working", tip: TipDetail("Claude is working", lines: ["The working line above the composer says on what, and for how long"], note: "Click to go to the conversation"), label: "Claude is working", action: model.onClaude)
        case .review:
            StatusItem(glim: .ready, text: "Ready for review", tip: TipDetail("Ready for review", lines: ["Claude finished; you have not read the result yet"], note: "Click to go to it"), label: "Claude finished, ready for review", action: model.onClaude)
        case .failed:
            StatusItem(glim: .failed, text: "Stopped", tip: TipDetail("Stopped", lines: ["The last turn ended with an error"], note: "Click to read it"), label: "Claude stopped with an error", action: model.onClaude)
        case .ready:
            StatusItem(glim: .quiet, text: "", tip: TipDetail("Claude is quiet", lines: ["Nothing runs in the conversation in front"]), label: "Claude is quiet", action: model.onClaude)
        case nil:
            EmptyView()
        }
    }
}

/// One item: an optional glyph, dot or state mark, then the text. A button with a hover fill when it has an
/// action; plain otherwise. Either way it carries a tooltip and an accessibility label.
private struct StatusItem: View {
    var symbol: String?
    var dot: Color?
    var glim: Glim.State?
    let text: String
    let tip: TipDetail
    let label: String
    var tint: Color?
    var mono = false
    var maxWidth: CGFloat?
    /// Detail that needs git, loaded when the popover shows.
    var load: (@Sendable () async -> TipDetail?)?
    var action: ((NSView) -> Void)?

    @State private var hovering = false
    @State private var anchor = AnchorBox()

    var body: some View {
        if let action {
            Button { if let view = anchor.view { action(view) } } label: { content(interactive: true) }
                .buttonStyle(.plain)
                .onHover { hovering = $0 }
                .tip(tip, load: load)
                .accessibilityLabel(label)
        } else {
            content(interactive: false)
                .tip(tip, load: load)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(label)
        }
    }

    private func content(interactive: Bool) -> some View {
        let colour = tint ?? (hovering && interactive ? Color.themeText : .themeMuted)
        return HStack(spacing: Space.xs) {
            if let glim {
                GlimView(state: glim)
            } else if let dot {
                Circle().fill(dot).frame(width: IconSize.dot, height: IconSize.dot)
            } else if let symbol {
                Icon(symbol, size: IconSize.statusBox, bold: true)
            }
            // Quiet Claude is Glim alone, without words.
            if !text.isEmpty {
                Text(text)
                    .font(.token(mono ? TextStyle.mono : TextStyle.callout))
                    .monospacedDigit()
                    .lineLimit(1)
                    .truncationMode(.middle)
                    // As wide as the text, up to `maxWidth`, where it truncates in the middle.
                    .frame(maxWidth: maxWidth, alignment: .leading)
                    .fixedSize(horizontal: true, vertical: false)
            }
        }
        .foregroundStyle(colour)
        .padding(.horizontal, Space.s)
        .frame(height: Metric.statusBar)
        .background(hovering && interactive ? Color.themeHover : Color.clear)
        .background(MenuAnchor(box: anchor))
        .contentShape(Rectangle())
    }
}

/// Holds the AppKit view behind a status item, so a menu can be popped up from exactly there.
final class AnchorBox {
    weak var view: NSView?
}

/// An empty view behind a SwiftUI control, so an AppKit menu can open against it (`NSMenu.popUp(above:)`).
struct MenuAnchor: NSViewRepresentable {
    let box: AnchorBox

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        box.view = view
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        box.view = view
    }
}

extension NSMenu {
    /// Opens the menu just above a view in the status bar, its bottom edge on the view's top edge. Fill the menu
    /// first: its height decides where it goes.
    func popUp(above view: NSView) {
        let top = view.isFlipped ? 0 : view.bounds.maxY
        popUp(positioning: nil, at: NSPoint(x: 0, y: view.isFlipped ? top - size.height : top + size.height), in: view)
    }
}
