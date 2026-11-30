import Foundation

/// Choices about a launch that are not read from files: what the composer, Settings or a mode decide.
/// Nil means "leave it to Claude Code". `SessionAssembler` is the only source of these flags.
struct LaunchOptions: Equatable {
    /// Turns off Claude Code hooks for this session, so only initd answers permission prompts.
    var disableAllHooks = false
    var model: String?
    var effort: String?
    /// "plan", "manual", …; the one `--permission-mode` of the launch.
    var permissionMode: String?
    /// initd's own tools (`InitdTool`), served by the app on localhost; nil when the server is not listening.
    var tools: InitdToolAccess?
}

/// Where a session reaches initd's tool server, and the token that names the session to it.
struct InitdToolAccess: Equatable {
    var port: UInt16
    var token: String
}

/// Everything a session starts with: the appended prompt and the arguments that carry it.
struct SessionLaunch: Equatable {
    let prompt: SessionPrompt
    /// Flags after `SessionAssembler.baseArguments` and any `--resume`, in a fixed order.
    let arguments: [String]
    /// The single `--settings` object, keys sorted; nil when there is nothing to set.
    let settingsJSON: String?
}

extension SessionAssembler {
    /// Tools a read-only conversation may never use.
    static let readOnlyBlockedTools = ["Edit", "Write", "NotebookEdit"]

    static func launch(_ inputs: SessionInputs, _ options: LaunchOptions = LaunchOptions()) -> SessionLaunch {
        let prompt = prompt(inputs, tools: options.tools != nil)
        var arguments: [String] = []
        if inputs.readOnly != nil { arguments += ["--disallowedTools"] + readOnlyBlockedTools }
        if let tools = options.tools {
            arguments += ["--mcp-config", MCPServing.config(port: tools.port, token: tools.token)]
            arguments += ["--allowedTools"] + InitdTool.allowedWithoutAsking(readOnly: inputs.readOnly != nil)
        }
        if !prompt.text.isEmpty { arguments += ["--append-system-prompt", prompt.text] }
        let settings = settingsJSON(options)
        if let settings { arguments += ["--settings", settings] }
        if let mode = options.permissionMode, !mode.isEmpty { arguments += ["--permission-mode", mode] }
        if let model = options.model, !model.isEmpty { arguments += ["--model", model] }
        if let effort = options.effort, !effort.isEmpty { arguments += ["--effort", effort] }
        return SessionLaunch(prompt: prompt, arguments: arguments, settingsJSON: settings)
    }

    /// One JSON object for `--settings`, built as a dictionary so keys are merged rather than strings joined.
    static func settingsJSON(_ options: LaunchOptions) -> String? {
        var settings: [String: Any] = [:]
        if options.disableAllHooks { settings["disableAllHooks"] = true }
        guard !settings.isEmpty,
              let data = try? JSONSerialization.data(withJSONObject: settings, options: [.sortedKeys, .withoutEscapingSlashes])
        else { return nil }
        return String(data: data, encoding: .utf8)
    }
}
