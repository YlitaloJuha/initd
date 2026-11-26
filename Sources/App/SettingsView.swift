import SwiftUI

/// initd ▸ Settings… — the few things worth choosing: look, model, where your repos live, and teaching.
/// Built from the app's own surfaces (no grouped system form): sections with `SectionHeader`, groups on `raised`
/// with hairlines between rows, menus and checkboxes that never take the system accent.
struct SettingsView: View {
    @ObservedObject var store: WorkspaceStore
    @ObservedObject private var health = HealthStore.shared
    @AppStorage(Settings.appearance) private var appearance = "dark"
    @AppStorage(Settings.codeFont) private var codeFont = ""
    @AppStorage(Settings.serifReplies) private var serifReplies = false
    @AppStorage(Settings.model) private var model = ""
    @AppStorage(Settings.effort) private var effort = ""
    @AppStorage(Settings.ownPrompts) private var ownPrompts = false
    @AppStorage(Settings.watcher) private var watcher = false
    @AppStorage(Settings.watcherContextTokens) private var watcherContext = 0
    @AppStorage(Settings.watcherAutoCompact) private var watcherAutoCompact = false
    @AppStorage(Settings.watcherMuted) private var watcherMuted = ""
    @AppStorage(HomeSettings.shared) private var homeShared = false
    @AppStorage(TeachingSettings.underlineTerms) private var underlineTerms = true
    @AppStorage(TeachingSettings.showWhy) private var showWhy = true
    @AppStorage(TeachingSettings.plcSafetyFolders) private var safetyFolders = ""

    /// Every fixed-width font family installed on this Mac.
    private let monospaced: [String] = NSFontManager.shared.availableFontFamilies.filter { family in
        guard let font = NSFont(name: family, size: TextStyle.code.size)
            ?? NSFontManager.shared.font(withFamily: family, traits: [], weight: 5, size: TextStyle.code.size) else { return false }
        return font.isFixedPitch
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            section("Look") {
                row("Appearance") {
                    SettingsMenu(selection: $appearance, options: [("dark", "Dark"), ("light", "Light"), ("system", "Match System")])
                }
                rule
                row("Code font") {
                    SettingsMenu(selection: $codeFont, options: [("", "System Mono")] + monospaced.map { ($0, $0) })
                }
                rule
                row("Claude's replies", note: "Font changes apply to new messages and newly opened files.") {
                    SettingsMenu(selection: $serifReplies, options: [(false, "Sans-serif"), (true, "Serif")])
                }
            }
            section("Claude") {
                row("Default model", note: "For new conversations; each conversation can choose its own under the message box. Summaries always use a small model.") {
                    SettingsMenu(selection: $model, options: modelOptions)
                }
                rule
                row("Default effort", note: "Medium suits most work. Raise it for hard bugs; it costs more and takes longer.") {
                    SettingsMenu(selection: $effort, options: [("", "Claude Code's default")] + EffortLevel.allCases.map { ($0.rawValue, $0.title) })
                }
                rule
                check("Only initd answers permission prompts", isOn: $ownPrompts,
                      note: "Turns off Claude Code hooks for sessions started here. Leave it off if another tool, such as a permission hook, should keep approving requests for you.")
            }
            section("Model watcher") {
                check("Watch sessions for signs of drift", isOn: $watcher, note: WatcherCopy.toggleNote)
                rule
                row("Context counts as full from", note: "With a full context, fewer signs are enough to ask for a check. A full context alone never is.") {
                    SettingsMenu(selection: $watcherContext, options: WatcherCopy.contextOptions)
                        .accessibilityLabel("Context counts as full from")
                }
                .disabled(!watcher)
                rule
                row("Focused compact", note: "A compact summarises older messages and can't be undone.") {
                    SettingsMenu(selection: $watcherAutoCompact, options: [(false, "Ask first"), (true, "Automatically")])
                        .accessibilityLabel("Focused compact")
                }
                .disabled(!watcher)
                rule
                mutedSignals
            }
            section("Workspace") {
                row("Repos folder") {
                    HStack(spacing: Space.s) {
                        Text(abbreviated(store.root))
                            .textStyle(TextStyle.mono)
                            .foregroundStyle(Color.themeMuted)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .help(store.root?.path ?? "")
                        Button("Choose…") { NSApp.sendAction(#selector(AppDelegate.openWorkspace(_:)), to: nil, from: nil) }
                            .buttonStyle(.flat(.secondary, .compact))
                    }
                }
                rule
                row("Home repo", note: "Its house rules go to every session in your repos.") {
                    SettingsMenu(selection: homeSelection, options: [("", "None")] + store.repos.map { ($0.id, $0.name) })
                }
                rule
                row("Home repo is", note: "When it is shared, lessons you ask Claude to remember stay in a file on this Mac instead of the home repo.") {
                    SettingsMenu(selection: $homeShared, options: [(false, "Just mine"), (true, "Shared with a team")])
                        .accessibilityLabel("Home repo is")
                }
            }
            section("Teaching") {
                check("Underline terms that have explanations", isOn: $underlineTerms,
                      note: "A dotted underline marks a term the app can explain; click it for one sentence and a source.")
                rule
                check("Show Why? links", isOn: $showWhy, note: "Health checks and other notes explain themselves only when you ask.")
                rule
                row("Safety folders in PLC repos", note: "Folder names, separated by commas, that hold safety code in TwinCAT projects. Health checks that Claude can't edit them. Empty: not checked.") {
                    TextField("", text: $safetyFolders, prompt: Text("None set").foregroundStyle(Color.themeFaint))
                        .textFieldStyle(.plain)
                        .textStyle(TextStyle.body)
                        .foregroundStyle(Color.themeText)
                        .padding(.horizontal, Space.m)
                        .frame(width: Metric.nameColumn, height: Metric.field)
                        .background(RoundedRectangle(cornerRadius: Radius.s).fill(Color.themeBackground))
                        .overlay(RoundedRectangle(cornerRadius: Radius.s).strokeBorder(Color.themeInputBorder, lineWidth: Stroke.hairline))
                        .accessibilityLabel("Safety folders in PLC repos")
                }
                rule
                hiddenChecks
            }
        }
        .padding(Space.x3)
        .frame(width: Metric.paletteWidth)
        .fixedSize(horizontal: false, vertical: true)
        .background(Color.themeBackground)
        .background(WindowSurface())
        .tint(Color.themeText)
    }

    /// The home repo as a menu choice; picking one runs the same toggle as File ▸ Use Selected Repo as Home.
    private var homeSelection: Binding<String> {
        Binding(
            get: { store.home?.id ?? "" },
            set: { id in
                if id.isEmpty {
                    if let home = store.home { store.toggleHome(home) }
                } else if let repo = store.repos.first(where: { $0.id == id }), repo.id != store.home?.id {
                    store.toggleHome(repo)
                }
            }
        )
    }

    /// Signals marked "Not useful" on the watcher's card, with a way back.
    @ViewBuilder private var mutedSignals: some View {
        let muted = DriftSignal.Kind.allCases.filter(WatcherSettings.parse(watcherMuted).contains)
        VStack(alignment: .leading, spacing: Space.xs) {
            Text("Signals not counted").textStyle(TextStyle.body).foregroundStyle(Color.themeText)
            if muted.isEmpty {
                Text("None. A signal you mark Not useful on the watcher's card is listed here.")
                    .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
            }
            ForEach(muted, id: \.self) { kind in
                HStack(spacing: Space.s) {
                    Text(kind.title).textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                    Spacer(minLength: Space.s)
                    Button("Count again") { WatcherSettings.setMuted(kind, false) }
                        .buttonStyle(.flat(.ghost, .compact))
                        .padding(.trailing, -Metric.buttonPadCompact)
                        .accessibilityLabel("Count \(kind.title.lowercased()) again")
                }
                .frame(minHeight: Metric.rowDense)
            }
        }
        .padding(.horizontal, Space.l)
        .padding(.vertical, Space.s)
    }

    /// Checks marked "Not useful" in Health, per repo, with a way back.
    @ViewBuilder private var hiddenChecks: some View {
        let all = health.hidden.all
        VStack(alignment: .leading, spacing: Space.xs) {
            Text("Hidden health checks").textStyle(TextStyle.body).foregroundStyle(Color.themeText)
            if all.isEmpty {
                Text("None. A check you mark Not useful in Health is hidden for that repo and listed here.")
                    .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
            }
            ForEach(Array(all.enumerated()), id: \.offset) { _, item in
                HStack(spacing: Space.s) {
                    Text((item.repo as NSString).lastPathComponent).textStyle(TextStyle.mono).foregroundStyle(Color.themeMuted)
                    Text(HealthCatalog.check(item.id).title).textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                    Spacer(minLength: Space.s)
                    Button("Show again") { health.show(item.id, in: item.repo) }
                        .buttonStyle(.flat(.ghost, .compact))
                        .padding(.trailing, -Metric.buttonPadCompact)
                        .accessibilityLabel("Show \(HealthCatalog.check(item.id).title) again in \((item.repo as NSString).lastPathComponent)")
                }
                .frame(minHeight: Metric.rowDense)
            }
        }
        .padding(.horizontal, Space.l)
        .padding(.vertical, Space.s)
    }

    // MARK: Building blocks

    private func section<Content: View>(_ title: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: Space.s) {
            SectionHeader(title, inset: 0)
            VStack(alignment: .leading, spacing: 0) {
                content()
            }
            .background(RoundedRectangle(cornerRadius: Radius.l).fill(Color.themeRaised))
        }
        .padding(.bottom, Space.xl)
    }

    private func row<Control: View>(_ label: String, note: String? = nil, @ViewBuilder control: () -> Control) -> some View {
        VStack(alignment: .leading, spacing: Space.xxs) {
            HStack(spacing: Space.l) {
                Text(label).textStyle(TextStyle.body).foregroundStyle(Color.themeText)
                Spacer(minLength: Space.l)
                control()
            }
            .frame(minHeight: Metric.row)
            if let note { noteText(note) }
        }
        .padding(.horizontal, Space.l)
        .padding(.vertical, Space.s)
    }

    private func check(_ label: String, isOn: Binding<Bool>, note: String? = nil) -> some View {
        VStack(alignment: .leading, spacing: Space.xxs) {
            Toggle(isOn: isOn) { Text(label).textStyle(TextStyle.body).foregroundStyle(Color.themeText) }
                .toggleStyle(.checkbox)
                .frame(minHeight: Metric.row)
            if let note { noteText(note).padding(.leading, Space.xl + Space.xs) }
        }
        .padding(.horizontal, Space.l)
        .padding(.vertical, Space.s)
    }

    /// The one-point rule between rows of a group, inset like the rows.
    private var rule: some View { Hairline().padding(.leading, Space.l) }

    private func noteText(_ text: String) -> some View {
        Text(text).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
    }

    private func abbreviated(_ url: URL?) -> String {
        guard let path = url?.path(percentEncoded: false) else { return "Not chosen" }
        let home = FileManager.default.homeDirectoryForCurrentUser.path(percentEncoded: false)
        let trimmedHome = home.hasSuffix("/") ? String(home.dropLast()) : home
        return path.hasPrefix(trimmedHome) ? "~" + path.dropFirst(trimmedHome.count) : path
    }
}

/// A choice from a short list, drawn as the app's own menu button: the value and a chevron in a `control` capsule.
struct SettingsMenu<Value: Hashable>: View {
    @Binding var selection: Value
    let options: [(Value, String)]

    var body: some View {
        Menu {
            ForEach(Array(options.enumerated()), id: \.offset) { _, option in
                Button {
                    selection = option.0
                } label: {
                    if option.0 == selection { Label(option.1, systemImage: "checkmark") } else { Text(option.1) }
                }
            }
        } label: {
            HStack(spacing: Space.s) {
                Text(options.first { $0.0 == selection }?.1 ?? "")
                    .textStyle(TextStyle.callout.weight(.medium))
                    .foregroundStyle(Color.themeText)
                    .lineLimit(1)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: IconSize.small, weight: .semibold))
                    .foregroundStyle(Color.themeMuted)
            }
            .padding(.horizontal, Metric.buttonPadCompact)
            .frame(height: Metric.buttonCompact)
            .background(RoundedRectangle(cornerRadius: Radius.m).fill(Color.themeControl))
            .contentShape(Rectangle())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .fixedSize()
    }
}

extension Settings {
    /// low, medium, high, xhigh or max; empty means Claude Code's own default.
    static let effort = "effort"
}

/// The model watcher's words in Settings. They claim no more than it can know: it counts symptoms.
enum WatcherCopy {
    static let toggleNote = "Counts symptoms that often come with a struggling session, such as reading the same file again and again "
        + "or repeating a failing command. When they pile up, one check on Opus 5.5 reads a short digest of the session "
        + "(about $0.03 each, at most \(DriftLimits.judgeCalls) per conversation) and may offer a focused compact. "
        + "It can't measure the quality of answers. Off: no extra calls, nothing shown."

    /// 0 stands for the default, so a later change of the default reaches everyone who never chose.
    static let contextOptions: [(Int, String)] = [
        (0, "800,000 tokens (default)"), (200_000, "200,000 tokens"), (400_000, "400,000 tokens"), (600_000, "600,000 tokens"),
    ]
}

extension SettingsView {
    /// Full model ids; an older stored alias ("opus") stays listed so the menu still names it.
    fileprivate var modelOptions: [(String, String)] {
        var options = [("", "Claude Code's default")] + ModelCatalog.choices.map { ($0.id, $0.name) }
        if !model.isEmpty, !options.contains(where: { $0.0 == model }) { options.append((model, ModelCatalog.name(for: model))) }
        return options
    }
}

/// Gives the settings window the sidebar's flat title bar instead of the system's.
private struct WindowSurface: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView { SurfaceView() }
    func updateNSView(_ nsView: NSView, context: Context) {}

    private final class SurfaceView: NSView {
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            window?.titlebarAppearsTransparent = true
            window?.backgroundColor = Theme.side
        }
    }
}
