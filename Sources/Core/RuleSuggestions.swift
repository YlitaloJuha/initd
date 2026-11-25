import Foundation

/// One of the CLI's own "allow similar" rules, from a request's `permission_suggestions`, ready to offer.
/// The app never invents a rule: it only shows what the CLI suggested, and sends the chosen entry back unchanged as
/// `updatedPermissions` (field name checked against the CLI 2.1.330 schema for allow decisions).
///
/// Shapes the CLI sends (its PermissionUpdate type): `addRules {rules:[{toolName, ruleContent?}], behavior,
/// destination}`, `setMode {mode, destination}`, `addDirectories {directories, destination}`; also
/// `replaceRules`, `removeRules` and `removeDirectories`, which are never offered here.
struct RuleSuggestion: Equatable {
    /// The entry exactly as the CLI sent it.
    let raw: JSONValue
    /// What it allows, in the CLI's rule syntax where there is one: "Bash(npm run test:*)", "Accept edits".
    let rule: String
    /// Where the rule lives: "this conversation", "this repo", …
    let scope: String

    /// The suggestions worth offering, in the order sent. Blanket rules (all of Bash, any interpreter, any rule
    /// that is not an allow) are dropped: a rule that broad is not "similar", it is everything.
    static func offered(_ suggestions: [JSONValue]) -> [RuleSuggestion] {
        suggestions.compactMap(make)
    }

    private static func make(_ raw: JSONValue) -> RuleSuggestion? {
        let scope = scopeName(raw["destination"]?.string)
        switch raw["type"]?.string {
        case "addRules":
            guard raw["behavior"]?.string == "allow", let rules = raw["rules"]?.array, !rules.isEmpty else { return nil }
            var texts: [String] = []
            for rule in rules {
                guard let tool = rule["toolName"]?.string, !tool.isEmpty else { return nil }
                let content = rule["ruleContent"]?.string
                if isBlanket(tool: tool, content: content) { return nil }
                texts.append(content.map { "\(tool)(\($0))" } ?? tool)
            }
            return RuleSuggestion(raw: raw, rule: texts.joined(separator: ", "), scope: scope)
        case "setMode":
            guard let mode = raw["mode"]?.string else { return nil }
            switch mode {
            case "acceptEdits": return RuleSuggestion(raw: raw, rule: "Accept edits", scope: scope)
            case "plan": return RuleSuggestion(raw: raw, rule: "Plan mode", scope: scope)
            default: return nil // bypassing every prompt is never offered as "similar"
            }
        case "addDirectories":
            guard let folders = raw["directories"]?.array?.compactMap(\.string), !folders.isEmpty else { return nil }
            let names = folders.map { ($0 as NSString).abbreviatingWithTildeInPath }
            return RuleSuggestion(raw: raw, rule: "Access to " + names.joined(separator: ", "), scope: scope)
        default:
            return nil
        }
    }

    /// Shells and interpreters run anything, so a rule naming only them is as broad as allowing every command.
    private static let interpreters: Set<String> = [
        "sh", "bash", "zsh", "fish", "python", "python3", "node", "deno", "bun", "ruby", "perl", "php", "npx", "bunx",
        "uv run", "uvx", "env", "sudo", "eval", "exec", "xargs", "osascript", "swift",
    ]

    static func isBlanket(tool: String, content: String?) -> Bool {
        guard let content = content?.trimmingCharacters(in: .whitespaces), !content.isEmpty, content != "*", content != ":*" else {
            // A tool with no content is the whole tool. Fine for a read-only tool, not for one that runs or writes.
            return !["Read", "Glob", "Grep", "LS", "NotebookRead", "WebSearch"].contains(tool)
        }
        guard tool == "Bash" else { return false }
        var program = content
        for suffix in [":*", " *", "*"] where program.hasSuffix(suffix) { program = String(program.dropLast(suffix.count)) }
        program = program.trimmingCharacters(in: .whitespaces)
        return program.isEmpty || interpreters.contains(program)
    }

    private static func scopeName(_ destination: String?) -> String {
        switch destination {
        case "session", "cliArg": return "this conversation"
        case "localSettings": return "this repo, just you"
        case "projectSettings": return "this repo, shared"
        case "userSettings": return "every repo"
        default: return "this conversation"
        }
    }
}
