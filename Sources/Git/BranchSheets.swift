import AppKit
import SwiftUI

/// What a branch sheet asks: a name for a new branch or a renamed one, or whether to delete one.
@MainActor
final class BranchSheetModel: ObservableObject {
    enum Kind {
        case create(start: String)
        case rename(BranchRef)
        /// `unmerged`: the branch's commits the current branch doesn't have.
        case delete(BranchRef, unmerged: Int, current: String)
    }

    let kind: Kind
    @Published var name: String
    /// New branch: check it out once made. Off, and fixed, when `checkoutReason` says why it can't be.
    @Published var checkout: Bool
    let checkoutReason: String?
    /// Delete: the box that allows deleting an unmerged branch. Always starts unticked.
    @Published var force = false
    /// Local branch names a new name must differ from.
    let taken: Set<String>

    var submit: (() -> Void)?
    var cancel: (() -> Void)?

    init(_ kind: Kind, name: String, taken: Set<String>, checkoutReason: String? = nil) {
        self.kind = kind
        self.name = name
        self.taken = taken
        self.checkoutReason = checkoutReason
        checkout = checkoutReason == nil
    }

    var trimmedName: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    /// What is wrong with the name, for the line under the field; nil while there is nothing to say.
    var problem: String? {
        switch kind {
        case .delete: return nil
        case .create, .rename:
            // An empty field says nothing yet: the disabled button is enough.
            guard !trimmedName.isEmpty else { return nil }
            return SessionWorktree.problem(with: trimmedName, taken: taken)
        }
    }

    var canSubmit: Bool {
        switch kind {
        case .delete: return true
        case .create: return !trimmedName.isEmpty && problem == nil
        case .rename(let ref): return !trimmedName.isEmpty && trimmedName != ref.name && problem == nil
        }
    }
}

/// The sheet itself: a title, the field or the delete facts, and Cancel beside the action. Branch actions are plain
/// git, not Claude's, so the action is a secondary button (Delete a destructive one), never the accent.
struct BranchSheet: View {
    @ObservedObject var model: BranchSheetModel
    @FocusState private var fieldFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: Space.l) {
            VStack(alignment: .leading, spacing: Space.xxs) {
                Text(title).textStyle(TextStyle.title3).foregroundStyle(Color.themeStrong)
                if let subtitle {
                    Text(subtitle).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
                }
            }
            switch model.kind {
            case .create, .rename: nameField
            case .delete(let ref, let unmerged, _): deleteFacts(ref, unmerged: unmerged)
            }
            HStack(spacing: Space.m) {
                Spacer()
                Button("Cancel") { model.cancel?() }
                    .buttonStyle(.flat(.ghost))
                    .keyboardShortcut(.cancelAction)
                Button(actionTitle) { if model.canSubmit { model.submit?() } }
                    .buttonStyle(.flat(isDelete ? .destructive : .secondary))
                    .disabled(!model.canSubmit)
                    .keyboardShortcut(.defaultAction)
                    .accessibilityLabel(actionTitle)
            }
        }
        .padding(Space.xl)
        .frame(width: Metric.sheetWidth)
        .background(Color.themeRaised)
        .onAppear { fieldFocused = true }
    }

    private var isDelete: Bool {
        if case .delete = model.kind { return true }
        return false
    }

    private var title: String {
        switch model.kind {
        case .create: return "New branch"
        case .rename(let ref): return "Rename \(ref.name)"
        case .delete(let ref, _, _): return "Delete \(ref.name)?"
        }
    }

    private var subtitle: String? {
        switch model.kind {
        case .create(let start): return "From \(start)"
        case .rename(let ref): return ref.upstream.map { "The remote branch, \($0), keeps its name." }
        case .delete(let ref, let unmerged, let current): return BranchCommand.deleteDetail(ref.name, unmerged: unmerged, current: current)
        }
    }

    private var actionTitle: String {
        switch model.kind {
        case .create: return "Create"
        case .rename: return "Rename"
        case .delete: return "Delete"
        }
    }

    @ViewBuilder private var nameField: some View {
        VStack(alignment: .leading, spacing: Space.s) {
            TextField("branch-name", text: $model.name)
                .textFieldStyle(.plain)
                .textStyle(TextStyle.mono)
                .foregroundStyle(Color.themeText)
                .focused($fieldFocused)
                .padding(.horizontal, Space.s)
                .frame(height: Metric.field)
                .background(RoundedRectangle(cornerRadius: Radius.s).fill(Color.themeBackground))
                .overlay(RoundedRectangle(cornerRadius: Radius.s)
                    .strokeBorder(fieldFocused ? Color.themeInputBorderFocused : Color.themeInputBorder, lineWidth: Stroke.hairline))
                .onSubmit { if model.canSubmit { model.submit?() } }
                .accessibilityLabel("Branch name")
            if let problem = model.problem {
                Text(problem).textStyle(TextStyle.caption).foregroundStyle(Color.themeRemoved).fixedSize(horizontal: false, vertical: true)
            }
            if case .create = model.kind {
                BranchTickRow(isOn: $model.checkout, label: "Check out the new branch", enabled: model.checkoutReason == nil)
                if let reason = model.checkoutReason {
                    Text(reason).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
                }
            }
        }
    }

    @ViewBuilder private func deleteFacts(_ ref: BranchRef, unmerged: Int) -> some View {
        VStack(alignment: .leading, spacing: Space.s) {
            if let upstream = ref.upstream, !ref.upstreamGone {
                Text("The remote branch, \(upstream), stays.").textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
            }
            if unmerged > 0 {
                BranchTickRow(isOn: $model.force, label: BranchCommand.forceDeleteBox(unmerged: unmerged), enabled: true)
            }
        }
    }
}

/// A tick box with its label, in the theme's colours rather than the system accent. A click on the label ticks too.
struct BranchTickRow: View {
    @Binding var isOn: Bool
    let label: String
    let enabled: Bool

    var body: some View {
        Button { isOn.toggle() } label: {
            HStack(alignment: .top, spacing: Metric.iconGap) {
                ZStack {
                    RoundedRectangle(cornerRadius: Radius.xs).fill(isOn ? Color.themeControl : Color.clear)
                    RoundedRectangle(cornerRadius: Radius.xs).strokeBorder(Color.themeInputBorder, lineWidth: Stroke.hairline)
                    if isOn {
                        Image(systemName: "checkmark").font(.system(size: Metric.tickGlyph, weight: .bold)).foregroundStyle(Color.themeStrong)
                    }
                }
                .frame(width: Metric.tickBox, height: Metric.tickBox)
                // Centred on the label's first line, however many lines it wraps to.
                .padding(.top, (TextStyle.body.lineHeight - Metric.tickBox) / 2)
                Text(label).textStyle(TextStyle.body).foregroundStyle(enabled ? Color.themeText : Color.themeFaint)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .accessibilityLabel(label)
        .accessibilityValue(isOn ? "ticked" : "not ticked")
    }
}

/// Puts a branch sheet over the window, as the new-session sheet is: themed, and ended by its own buttons.
@MainActor
enum BranchSheets {
    /// `done` runs after the sheet closes with its action pressed; Cancel or Escape just closes it.
    static func present(_ model: BranchSheetModel, in window: NSWindow, done: @escaping (BranchSheetModel) -> Void) {
        guard window.attachedSheet == nil else { return }
        let host = NSHostingController(rootView: BranchSheet(model: model))
        host.sizingOptions = [.preferredContentSize]
        let sheet = NSWindow(contentViewController: host)
        sheet.appearance = Theme.appearance
        sheet.backgroundColor = Theme.raised
        model.cancel = { [weak window, weak sheet] in if let sheet { window?.endSheet(sheet) } }
        model.submit = { [weak window, weak sheet, weak model] in
            guard let model, model.canSubmit else { return }
            if let sheet { window?.endSheet(sheet) }
            done(model)
        }
        window.beginSheet(sheet, completionHandler: nil)
    }
}
