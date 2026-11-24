import SwiftUI

/// initd ▸ Settings… — the few things worth choosing: look, fonts, model, and where your repos live.
struct SettingsView: View {
    @ObservedObject var store: WorkspaceStore
    @AppStorage(Settings.appearance) private var appearance = "dark"
    @AppStorage(Settings.codeFont) private var codeFont = ""
    @AppStorage(Settings.serifReplies) private var serifReplies = false
    @AppStorage(Settings.model) private var model = ""
    @AppStorage(Settings.ownPrompts) private var ownPrompts = false

    /// Every fixed-width font family installed on this Mac.
    private let monospaced: [String] = NSFontManager.shared.availableFontFamilies.filter { family in
        guard let font = NSFont(name: family, size: 12) ?? NSFontManager.shared.font(withFamily: family, traits: [], weight: 5, size: 12) else { return false }
        return font.isFixedPitch
    }

    var body: some View {
        Form {
            Section("Look") {
                Picker("Appearance", selection: $appearance) {
                    Text("Dark").tag("dark")
                    Text("Light").tag("light")
                    Text("Match System").tag("system")
                }
                Picker("Code font", selection: $codeFont) {
                    Text("System Mono").tag("")
                    Divider()
                    ForEach(monospaced, id: \.self) { Text($0).tag($0) }
                }
                Picker("Claude's replies", selection: $serifReplies) {
                    Text("Sans-serif").tag(false)
                    Text("Serif").tag(true)
                }
                Text("Font changes apply to new messages and newly opened files.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Section("Claude") {
                Picker("Model", selection: $model) {
                    Text("Claude Code's default").tag("")
                    Text("Opus").tag("opus")
                    Text("Sonnet").tag("sonnet")
                    Text("Haiku").tag("haiku")
                }
                Text("Applies to sessions started after the change. Summaries always use a small model.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Toggle("Only initd answers permission prompts", isOn: $ownPrompts)
                Text("Turns off Claude Code hooks for sessions started here. Leave it off if another tool, such as a permission hook, should keep approving requests for you.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Section("Workspace") {
                LabeledContent("Repos folder") {
                    HStack {
                        Text(store.root?.path(percentEncoded: false) ?? "Not chosen")
                            .lineLimit(1)
                            .truncationMode(.head)
                            .foregroundStyle(.secondary)
                        Button("Choose…") { NSApp.sendAction(#selector(AppDelegate.openWorkspace(_:)), to: nil, from: nil) }
                    }
                }
                LabeledContent("Home repo") {
                    Text(store.home?.name ?? "None (name a repo “home”, or use File ▸ Use Selected Repo as Home)")
                        .foregroundStyle(.secondary)
                }
            }
        }
        .formStyle(.grouped)
        .frame(width: 520)
        .fixedSize(horizontal: false, vertical: true)
    }
}
