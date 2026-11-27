import SwiftUI
import AppKit

/// One line of what something needs, with the command to copy and "Check again". Muted, never red: a missing
/// tool is a fact to act on, not an error. Used for the requirements on first launch, the GitHub CLI wherever pull
/// requests would show, and Claude Code in the empty conversation.
struct RequirementRow: View {
    let tool: Requirements.Tool
    let state: Requirements.State
    /// Show "Check again" beside the command (a list shows it once instead).
    var checkAgain: (() -> Void)?

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Metric.iconGap) {
            glyph.frame(width: IconSize.box)
            VStack(alignment: .leading, spacing: Space.xs) {
                Text(Requirements.line(tool, state))
                    .textStyle(TextStyle.body)
                    .foregroundStyle(state.isReady ? Color.themeText : Color.themeMuted)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
                if let command = Requirements.command(tool, state) {
                    HStack(spacing: Space.m) {
                        CopyCommandButton(command: command)
                        if let checkAgain { CheckAgainButton(action: checkAgain) }
                    }
                }
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .contain)
    }

    @ViewBuilder private var glyph: some View {
        switch state {
        case .checking: ProgressView().controlSize(.mini)
        case .ready, .unclear:
            Image(systemName: "checkmark").font(.system(size: IconSize.glyph)).foregroundStyle(Color.themeAdded).accessibilityLabel("Ready")
        case .missing, .signedOut:
            Image(systemName: "circle").font(.system(size: IconSize.glyph)).foregroundStyle(Color.themeMuted).accessibilityLabel("Needs setting up")
        }
    }
}

/// "Copy commands": puts the command on the clipboard, so it can be pasted into Terminal.
struct CopyCommandButton: View {
    let command: String
    @State private var copied = false

    var body: some View {
        Button {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(command, forType: .string)
            copied = true
        } label: {
            Label(copied ? "Copied" : "Copy commands", systemImage: copied ? "checkmark" : "doc.on.doc").labelStyle(.titleAndIcon)
        }
        .buttonStyle(.flat(.secondary, .compact))
        .tip(command)
        .accessibilityLabel("Copy commands")
    }
}

struct CheckAgainButton: View {
    let action: () -> Void
    var body: some View {
        Button("Check again", action: action).buttonStyle(.flat(.ghost, .compact))
    }
}

/// The GitHub CLI's state where pull requests would show: what to do when it is missing or signed out, nothing when
/// it is ready.
struct GitHubStatusNote: View {
    let state: Requirements.State
    /// False under a headline that already says what is wrong (the pull request desk): then only what to do.
    var saysWhy = true
    var checkAgain: () -> Void

    var body: some View {
        if !state.isReady, state != .checking {
            VStack(alignment: .leading, spacing: Space.l) {
                Text(text)
                    .textStyle(TextStyle.reading)
                    .foregroundStyle(Color.themeMuted)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
                HStack(spacing: Space.m) {
                    if let command = Requirements.command(.github, state) { CopyCommandButton(command: command) }
                    CheckAgainButton(action: checkAgain)
                }
            }
        }
    }

    private var text: String {
        // Reviews and new pull requests are published only from their own buttons, after a confirmation.
        if !saysWhy {
            return state == .missing
                ? "Install it with Homebrew (brew install gh), then sign in with gh auth login. initd changes nothing on GitHub unless you confirm it."
                : "Run gh auth login in Terminal. initd changes nothing on GitHub unless you confirm it."
        }
        return state == .missing
            ? "Pull requests need the GitHub CLI. Install it with Homebrew (brew install gh), then sign in with gh auth login."
            : "Sign in to the GitHub CLI to see pull requests: run gh auth login in Terminal. initd changes nothing on GitHub unless you confirm it."
    }
}
