import AppKit
import SwiftUI

extension ChatViewController {
    func refreshGuidance() {
        guard let current else {
            composer.updateGuidance(rules: nil, council: nil, approved: false)
            return
        }
        let title: String?
        var approved = false
        if let review = current.council {
            let old = review.exchange != CouncilExchange.latest(current.transcript.entries)
            switch review.state {
            case .working: title = "Reviewing… · Stop"
            case .failed: title = "Review failed"
            case .finished(let result):
                approved = result.decision == .agree && !old
                title = old ? "Earlier review" : result.label(review.reviewer)
            }
        } else {
            title = !current.isRunning && CouncilExchange.latest(current.transcript.entries) != nil ? "Ask \(current.provider.other.name)" : nil
        }
        composer.updateGuidance(rules: current.rules, council: title, approved: approved)
    }

    func sheet<Content: View>(_ build: (@escaping () -> Void) -> Content) {
        guard let window = view.window, window.attachedSheet == nil else { return }
        let host = NSHostingController(rootView: build { [weak window] in
            if let sheet = window?.attachedSheet { window?.endSheet(sheet) }
        })
        host.sizingOptions = [.preferredContentSize]
        let sheet = NSWindow(contentViewController: host)
        sheet.appearance = Theme.appearance
        sheet.backgroundColor = Theme.raised
        window.beginSheet(sheet)
    }

    func showFolderRules() {
        guard let conversation = current else { return }
        let folder = conversation.target.repo.id
        sheet { close in
            FolderRulesSheet(folder: folder, rules: conversation.rules, close: close) { [weak self] value in
                value.save(folder)
                self?.refreshGuidance()
            }
        }
    }

    func showCouncil() {
        guard let conversation = current else { return }
        if let review = conversation.council {
            if case .working = review.state {
                conversation.council = nil
                review.cancel()
                refreshGuidance()
                return
            }
            sheet { close in
                CouncilResultSheet(review: review, close: close, dismissResult: { [weak self, weak conversation] in
                    conversation?.council = nil
                    self?.refreshGuidance()
                }, draft: { [weak self, weak conversation] feedback in
                    guard let self, let conversation, self.current === conversation else { return }
                    let prior = self.composer.text
                    self.composer.text = prior.isEmpty ? feedback : prior + "\n\n" + feedback
                    self.focusComposer()
                })
            }
            return
        }
        guard !conversation.isRunning, let exchange = CouncilExchange.latest(conversation.transcript.entries) else { return }
        let reviewer = conversation.provider.other
        guard ProviderAccounts.shared.state(reviewer).ready else {
            showProviders()
            return
        }
        sheet { close in
            CouncilBriefSheet(reviewer: reviewer, brief: exchange.brief(rules: conversation.rules.active), close: close) { [weak self, weak conversation] brief in
                guard let self, let conversation, self.current === conversation else { return }
                let review = CouncilReview(exchange: exchange, brief: brief, reviewer: reviewer)
                conversation.council = review
                self.refreshGuidance()
                review.start { [weak self, weak conversation, weak review] in
                    guard let self, self.current === conversation, conversation?.council === review else { return }
                    if case .failed = review?.state { ProviderAccounts.shared.check(reviewer) }
                    self.refreshGuidance()
                }
            }
        }
    }
}

private struct GuidanceEditor: View {
    @Binding var text: String
    let label: String
    @FocusState private var focused: Bool
    var body: some View {
        TextEditor(text: $text)
            .textStyle(TextStyle.body)
            .foregroundStyle(Color.themeText)
            .scrollContentBackground(.hidden)
            .focused($focused)
            .padding(Space.m)
            .frame(height: Metric.sheetWidth * 0.4)
            .background(RoundedRectangle(cornerRadius: Radius.m).fill(Color.themeBackground))
            .overlay(RoundedRectangle(cornerRadius: Radius.m).strokeBorder(focused ? Color.themeInputBorderFocused : Color.themeInputBorder, lineWidth: Stroke.hairline))
            .accessibilityLabel(label)
            .onAppear { focused = true }
    }
}

struct FolderRulesSheet: View {
    let folder: String
    @State var rules: FolderRules
    let close: () -> Void
    let save: (FolderRules) -> Void
    private var empty: Bool { rules.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var body: some View {
        VStack(alignment: .leading, spacing: Space.l) {
            Text("Folder rules").textStyle(TextStyle.title3).foregroundStyle(Color.themeStrong)
            Text((folder as NSString).abbreviatingWithTildeInPath)
                .textStyle(TextStyle.mono).foregroundStyle(Color.themeMuted).lineLimit(1).truncationMode(.middle).help(folder)
            Text("Repeat these instructions with every chat message and follow-up in this folder. Queued messages keep the rules they were sent with.")
                .textStyle(TextStyle.body).foregroundStyle(Color.themeText).fixedSize(horizontal: false, vertical: true)
            GuidanceEditor(text: $rules.text, label: "Standing instructions")
            HStack {
                Button("Use example") {
                    rules.text = "Follow AGENTS.md and the agreed architecture and plan. Reuse existing patterns. Avoid shortcuts, temporary workarounds and unrelated changes. If a constraint blocks the plan, explain it before changing direction. Verify each change."
                }.buttonStyle(.flat(.secondary)).disabled(!empty)
                Spacer()
                Text("\(rules.text.count) characters per message").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
            }
            Text("Saved on this Mac and sent to the model. Leave out secrets. Clear the text to remove these rules.")
                .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
            HStack(spacing: Space.m) {
                if !empty {
                    Button("Save paused") { commit(false) }.buttonStyle(.flat(.secondary))
                }
                Spacer()
                Button("Cancel", action: close).buttonStyle(.flat(.secondary)).keyboardShortcut(.cancelAction)
                Button(empty ? "Clear rules" : "Save and enable") { commit(!empty) }.buttonStyle(.flat(.primary))
            }
        }.padding(Space.xl).frame(width: Metric.sheetWidth).background(Color.themeRaised)
    }

    private func commit(_ enabled: Bool) {
        save(FolderRules(text: rules.text, enabled: enabled))
        close()
    }
}

struct CouncilBriefSheet: View {
    var reviewer = ChatProvider.codex
    @State var brief: String
    let close: () -> Void
    let submit: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Space.l) {
            Text("Ask \(reviewer.name) for a second opinion").textStyle(TextStyle.title3).foregroundStyle(Color.themeStrong)
            Text("Edit what \(reviewer.name) will see. The brief starts with the latest question, answer and enabled rules. Open files and earlier messages stay out.")
                .textStyle(TextStyle.body).foregroundStyle(Color.themeText).fixedSize(horizontal: false, vertical: true)
            GuidanceEditor(text: $brief, label: "Review brief")
            Text("This independent review uses your \(reviewer.subscription) allowance. You decide whether to share feedback with \(reviewer.other.name).")
                .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Cancel", action: close).buttonStyle(.flat(.secondary)).keyboardShortcut(.cancelAction)
                Button("Ask \(reviewer.name)") { close(); submit(brief) }.buttonStyle(.flat(.primary))
                    .disabled(brief.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }.padding(Space.xl).frame(width: Metric.sheetWidth).background(Color.themeRaised)
    }
}

private extension CouncilVerdict {
    func label(_ reviewer: ChatProvider) -> String {
        switch decision {
        case .agree: return "\(reviewer.name) agrees"
        case .concerns: return "\(reviewer.name) has concerns"
        case .insufficient: return "Needs context"
        }
    }
}

struct CouncilResultSheet: View {
    let review: CouncilReview
    let close: () -> Void
    let dismissResult: () -> Void
    let draft: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Space.l) {
            Text("Council · \(review.reviewer.name)").textStyle(TextStyle.title3).foregroundStyle(Color.themeStrong)
            Text(review.exchange.question).lineLimit(2).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
            ScrollView {
                VStack(alignment: .leading, spacing: Space.m) {
                    switch review.state {
                    case .finished(let verdict):
                        Text(verdict.label(review.reviewer)).textStyle(TextStyle.label)
                            .foregroundStyle(verdict.decision == .agree ? Color.themeAdded : Color.themeStrong)
                        Text(verdict.explanation).textStyle(TextStyle.body)
                        if !verdict.feedback.isEmpty {
                            Text("Suggested follow-up").textStyle(TextStyle.label).foregroundStyle(Color.themeMuted)
                            Text(verdict.feedback).textStyle(TextStyle.body)
                        }
                    case .failed(let reason): Text(reason).textStyle(TextStyle.body).foregroundStyle(Color.themeRemoved)
                    case .working: EmptyView()
                    }
                    DisclosureGroup("Reviewed text") { Text(review.brief).textStyle(TextStyle.body) }
                }.frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled).foregroundStyle(Color.themeText)
            }.frame(height: Metric.sheetWidth * 0.45)
            HStack {
                Button("Dismiss review") { dismissResult(); close() }.buttonStyle(.flat(.secondary))
                Spacer()
                Button("Close", action: close).keyboardShortcut(.cancelAction).buttonStyle(.flat(.secondary))
                if case .finished(let verdict) = review.state {
                    Button("Draft feedback") { close(); draft(verdict.draft(for: review.exchange, reviewer: review.reviewer)) }.buttonStyle(.flat(.primary))
                }
            }
        }.padding(Space.xl).frame(width: Metric.sheetWidth).background(Color.themeRaised)
    }
}
