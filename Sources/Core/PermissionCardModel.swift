import Foundation

/// What the permission card says about a request, decided in one pure place so it can be tested:
/// a plain title, the exact command or path, Claude's reason, the risk tier and the rules on offer.
struct PermissionCardModel: Equatable {
    var title: String
    /// The command, path or address, shown as code. Empty when the request has none.
    var chip: String
    /// The tool's real name, shown small: people who know the tools can check it.
    var tool: String
    /// Claude's own one-line reason (`description`) or the CLI's decision reason, when sent.
    var reason: String?
    var risk: PermissionRisk
    var suggestions: [RuleSuggestion]

    /// `root` is the repo's folder: paths inside it are shown relative to it, the way the file tree shows them.
    init(_ request: PermissionRequest, root: String? = nil) {
        let input = request.input
        tool = request.toolName
        risk = PermissionRisk.of(tool: request.toolName, input: input)
        suggestions = RuleSuggestion.offered(request.suggestions)
        let path = (input["file_path"]?.string ?? input["notebook_path"]?.string).map { Self.relative($0, to: root) }
        switch request.toolName {
        case "Bash":
            title = risk == .destructive ? "Claude wants to run a command that deletes data"
                : risk == .network ? "Claude wants to run a command that goes online" : "Claude wants to run a command"
            chip = input["command"]?.string ?? ""
        case "Edit", "Write", "MultiEdit", "NotebookEdit":
            let name = path.map { ($0 as NSString).lastPathComponent } ?? "a file"
            title = request.toolName == "Write" && path != nil ? "Claude wants to write \(name)" : "Claude wants to edit \(name)"
            chip = path ?? ""
        case "WebFetch":
            let url = input["url"]?.string ?? ""
            let host = URLComponents(string: url)?.host
            title = host.map { "Claude wants to open \($0)" } ?? "Claude wants to open a web page"
            chip = url
        case "WebSearch":
            title = "Claude wants to search the web"
            chip = input["query"]?.string ?? ""
        case InitdTool.run.fullName:
            let file = (input["file"]?.string ?? "a script") as NSString
            title = "Claude wants to run \(file.lastPathComponent) in the Run window"
            chip = InitdTool.runLine(input)
        case InitdTool.stopRun.fullName:
            title = "Claude wants to stop a run"
            chip = input["run"]?.string ?? ""
        default:
            title = "Claude wants to use \(request.label)"
            chip = path ?? input["command"]?.string ?? input["url"]?.string ?? input["path"]?.string ?? input["pattern"]?.string ?? ""
        }
        // Claude's description says why in its own words; for Bash the CLI repeats it in `input.description`.
        let why = request.description ?? input["description"]?.string ?? request.decisionReason
        reason = why.flatMap { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : $0 }
        // A reason that only repeats the command or the file name says nothing new.
        if let why = reason, why == chip || why == (chip as NSString).lastPathComponent { reason = nil }
    }

    static func relative(_ path: String, to root: String?) -> String {
        guard let root, !root.isEmpty else { return path }
        // macOS reaches /var and /tmp through /private; the CLI and the app may each use either spelling.
        func plain(_ p: String) -> String { p.hasPrefix("/private/var/") || p.hasPrefix("/private/tmp/") ? String(p.dropFirst("/private".count)) : p }
        let base = plain(root.hasSuffix("/") ? root : root + "/")
        let full = plain(path)
        return full.hasPrefix(base) ? String(full.dropFirst(base.count)) : path
    }
}
