import AppKit
import SwiftUI

extension ChatViewController {
    func showProviders() {
        guard let current else { return }
        for provider in ChatProvider.allCases {
            let accounts = ProviderAccounts.shared
            if !accounts.state(provider).busy && !accounts.state(provider).ready { accounts.check(provider) }
        }
        ProviderAccounts.shared.checkOnce()
        sheet { close in
            ProviderSheet(lead: current.provider, newThread: !current.record.isEmpty || current.record.forkFrom != nil,
                          select: { [weak self, weak current] provider in
                guard let self, let current, self.current === current else { return }
                close()
                self.chooseLead(provider)
            }, close: close)
        }
    }

    /// Retarget a blank draft in place. A running or established conversation always
    /// keeps its CLI, attachments, transcript and unsent text in its own tab.
    func chooseLead(_ provider: ChatProvider) {
        guard let old = current else { return }
        ChatProvider.preferred = provider
        guard provider != old.provider else { focusComposer(); return }
        if old.record.isEmpty && old.record.forkFrom == nil && !old.isRunning {
            var record = old.record
            record.agent = provider.rawValue
            record.model = nil
            record.effort = nil
            let draft = composer.text
            old.session.terminate()
            drop(old)
            sessions.update(record)
            show(session: record, repo: old.target.repo)
            current?.attachments = old.attachments
            current?.planFirst = old.planFirst
            composer.text = draft
            refresh()
        } else {
            let record = SessionRecord(repo: old.target.repo.id, agent: provider.rawValue,
                                       readOnlyRef: old.target.readOnlyRef, author: old.target.author)
            sessions.update(record)
            show(session: record, repo: old.target.repo)
        }
        onActivity?()
        focusComposer()
    }
}

/// Same two steps in the first chat and in Settings. Status belongs to each CLI separately.
struct ProviderSetup: View {
    @ObservedObject var accounts = ProviderAccounts.shared
    let lead: ChatProvider
    var newThread = false
    var select: ((ChatProvider) -> Void)?
    @State private var confirming: ChatProvider?

    var body: some View {
        VStack(alignment: .leading, spacing: Space.m) {
            ForEach(ChatProvider.allCases, id: \.rawValue) { provider in
                let state = accounts.state(provider)
                VStack(alignment: .leading, spacing: Space.m) {
                    HStack(spacing: Space.m) {
                        Image(systemName: provider == .claude ? "asterisk" : "terminal")
                            .font(.system(size: IconSize.glyph, weight: .medium))
                            .foregroundStyle(Color.themeStrong).frame(width: IconSize.box)
                        VStack(alignment: .leading, spacing: Space.xs) {
                            Text(provider.product).textStyle(TextStyle.callout.weight(.medium)).foregroundStyle(Color.themeStrong)
                            Text(state.title).textStyle(TextStyle.caption)
                                .foregroundStyle(state.ready ? Color.themeAdded : Color.themeMuted)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        Spacer(minLength: Space.s)
                        switch state {
                        case .checking: ProgressView().controlSize(.small)
                        case .installing, .signingIn:
                            Button("Cancel") { accounts.cancel(provider) }.buttonStyle(.flat(.secondary))
                        case .missing:
                            Button("Install…") { confirming = provider }.buttonStyle(.flat(.secondary))
                        case .ready:
                            if let select {
                                if lead == provider {
                                    Button("Continue") { select(provider) }.buttonStyle(.flat(.primary))
                                        .accessibilityLabel("Continue with " + provider.name)
                                } else {
                                    Button(newThread ? "New chat" : "Use " + provider.name) { select(provider) }
                                        .buttonStyle(.flat(.secondary)).accessibilityLabel("Use " + provider.name)
                                }
                            } else if lead == provider {
                                Text("Default").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                            } else {
                                Button("Make default") { ChatProvider.preferred = provider; accounts.check(provider) }
                                    .buttonStyle(.flat(.secondary))
                            }
                        case .failed, .signedOut, .otherLogin, .unknown:
                            Button(provider.executable == nil ? "Retry" : "Sign in") {
                                if provider.executable == nil { accounts.check(provider) }
                                else { accounts.begin(provider, install: false) }
                            }.buttonStyle(.flat(.secondary)).accessibilityLabel("Sign in to " + provider.subscription)
                        }
                    }
                    if confirming == provider && state == .missing {
                        Text("Run the official installer on this Mac?").textStyle(TextStyle.body)
                        Text(provider.installCommand).textStyle(TextStyle.mono).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                        HStack {
                            Button("Cancel") { confirming = nil }.buttonStyle(.flat(.secondary))
                            Button("Run installer") { confirming = nil; accounts.begin(provider, install: true) }
                                .buttonStyle(.flat(.primary))
                        }
                    } else if case .failed = state {
                        let command = provider.executable == nil ? provider.installCommand : ([provider.rawValue] + provider.login).joined(separator: " ")
                        Text(command).textStyle(TextStyle.mono).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                    } else if state == .signedOut || state == .otherLogin || state == .signingIn {
                        Text("Use your \(provider.subscription) subscription. The CLI handles sign-in in your browser.")
                            .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
                        if state == .signingIn {
                            Text("If the browser doesn’t open, cancel and run this in Terminal. Then click Check again.")
                                .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
                            Text(([provider.rawValue] + provider.login).joined(separator: " "))
                                .textStyle(TextStyle.mono).textSelection(.enabled)
                        }
                    }
                }
                .padding(Space.l)
                .background(RoundedRectangle(cornerRadius: Radius.m).fill(Color.themeBackground))
                .foregroundStyle(Color.themeText)
            }
            Button("Check again") { for p in ChatProvider.allCases { accounts.check(p) } }
                .buttonStyle(.flat(.secondary))
        }.onAppear { accounts.checkOnce() }
    }
}

struct ProviderSheet: View {
    let lead: ChatProvider
    let newThread: Bool
    let select: (ChatProvider) -> Void
    let close: () -> Void
    var body: some View {
        VStack(alignment: .leading, spacing: Space.l) {
            Text("Chat providers").textStyle(TextStyle.title3).foregroundStyle(Color.themeStrong)
            Text(newThread
                 ? "\(lead.name) leads this conversation. Choosing the other provider opens a new chat. Use Council for a second opinion on an answer."
                 : "Use either subscription for chat. Connect both for second opinions. Your choice becomes the default for new chats.")
                .textStyle(TextStyle.body).foregroundStyle(Color.themeText).fixedSize(horizontal: false, vertical: true)
            ProviderSetup(lead: lead, newThread: newThread, select: select)
            HStack {
                Text("Setup is optional. Editing works offline.").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                Spacer()
                Button("Done", action: close).buttonStyle(.flat(.secondary)).keyboardShortcut(.cancelAction)
            }
        }.padding(Space.xl).frame(width: Metric.sheetWidth).background(Color.themeRaised)
    }
}
