import Foundation

/// Choices about a launch that are not read from files: what the composer, Settings or a mode decide.
/// Nil means "leave it to Claude Code" (or, this batch, to `ClaudeSession`'s own base flags).
struct LaunchOptions: Equatable {
    /// Turns off Claude Code hooks for this session, so only initd answers permission prompts.
    var disableAllHooks = false
    /// Denies Edit and Write inside the home repo to sessions in other repos. The `//` absolute-path rule syntax is
    /// not verified against the CLI yet, so the app leaves this off for now.
    var protectHome = false
    var model: String?
    var effort: String?
    /// "plan", "manual", …; passed after `ClaudeSession`'s own `--permission-mode`, so it wins.
    var permissionMode: String?
}

/// Everything a session starts with: the appended prompt and the arguments that carry it.
struct SessionLaunch: Equatable {
    let prompt: SessionPrompt
    /// Flags for `ClaudeSession(directory:extraArguments:)`, in a fixed order.
    let arguments: [String]
    /// The single `--settings` object, keys sorted; nil when there is nothing to set.
    let settingsJSON: String?
}

extension SessionAssembler {
    /// Tools a read-only conversation may never use.
    static let readOnlyBlockedTools = ["Edit", "Write", "NotebookEdit"]

    static func launch(_ inputs: SessionInputs, _ options: LaunchOptions = LaunchOptions()) -> SessionLaunch {
        let prompt = prompt(inputs)
        var arguments: [String] = []
        // The home repo is readable from every session, so Claude can look up its wiki and skills.
        if let home = inputs.homePath, !inputs.isHome { arguments += ["--add-dir", home] }
        if inputs.readOnly != nil { arguments += ["--disallowedTools"] + readOnlyBlockedTools }
        if !prompt.text.isEmpty { arguments += ["--append-system-prompt", prompt.text] }
        let settings = settingsJSON(inputs, options)
        if let settings { arguments += ["--settings", settings] }
        if let mode = options.permissionMode, !mode.isEmpty { arguments += ["--permission-mode", mode] }
        if let model = options.model, !model.isEmpty { arguments += ["--model", model] }
        if let effort = options.effort, !effort.isEmpty { arguments += ["--effort", effort] }
        return SessionLaunch(prompt: prompt, arguments: arguments, settingsJSON: settings)
    }

    /// One JSON object for `--settings`, built as a dictionary so keys are merged rather than strings joined.
    static func settingsJSON(_ inputs: SessionInputs, _ options: LaunchOptions) -> String? {
        var settings: [String: Any] = [:]
        if options.disableAllHooks { settings["disableAllHooks"] = true }
        if options.protectHome, let home = inputs.homePath, !inputs.isHome {
            // Claude Code reads a rule path starting with "//" as absolute from the filesystem root.
            let root = "/" + home
            settings["permissions"] = ["deny": ["Edit(\(root)/**)", "Write(\(root)/**)"]]
        }
        guard !settings.isEmpty,
              let data = try? JSONSerialization.data(withJSONObject: settings, options: [.sortedKeys, .withoutEscapingSlashes])
        else { return nil }
        return String(data: data, encoding: .utf8)
    }
}
