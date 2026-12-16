import Foundation

/// A provider owns its thread IDs, model choices and login. A review never changes the lead.
enum ChatProvider: String, CaseIterable {
    case claude, codex

    var name: String { self == .claude ? "Claude" : "Codex" }
    var product: String { self == .claude ? "Claude Code" : "Codex" }
    var subscription: String { self == .claude ? "Claude" : "ChatGPT" }
    var other: Self { self == .claude ? .codex : .claude }
    var installCommand: String {
        self == .claude ? "curl -fsSL https://claude.ai/install.sh | bash" : "curl -fsSL https://chatgpt.com/codex/install.sh | sh"
    }
    var login: [String] { self == .claude ? ["auth", "login", "--claudeai"] : ["login"] }
    var status: [String] { self == .claude ? ["auth", "status", "--json"] : ["login", "status"] }

    static var preferred: Self {
        get { Self(rawValue: UserDefaults.standard.string(forKey: "chatLead") ?? "") ?? .claude }
        set { UserDefaults.standard.set(newValue.rawValue, forKey: "chatLead") }
    }

    /// The CLI keeps the account. Never persist its status output or use API billing as a fallback.
    func account(exit: Int32, output: String, error: String) -> ProviderState {
        if exit == -1 || exit == 127 { return .missing }
        if self == .claude, let value = try? JSONSerialization.jsonObject(with: Data(output.utf8)) {
            let data = JSONValue(value)
            if data["loggedIn"]?.bool == false { return .signedOut }
            let method = data["authMethod"]?.string?.lowercased()
            guard exit == 0, data["loggedIn"]?.bool == true else { return .unknown }
            guard method == "claude.ai" || method == "claudeai" else { return .otherLogin }
            return .ready(data["subscriptionType"]?.string?.capitalized ?? "Claude")
        }
        let text = (output + "\n" + error).lowercased()
        if text.contains("not logged in") || text.contains("not signed in") { return .signedOut }
        if self == .codex, exit == 0 {
            if text.contains("logged in using chatgpt") || text.contains("logged in with chatgpt") { return .ready("ChatGPT") }
            if text.contains("api key") || text.contains("api_key") { return .otherLogin }
        }
        return .unknown
    }

    static func subscriptionEnvironment(_ inherited: [String: String]) -> [String: String] {
        var result = inherited
        for key in ["OPENAI_API_KEY", "CODEX_API_KEY", "OPENAI_BASE_URL", "CODEX_ACCESS_TOKEN",
                    "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_BASE_URL",
                    "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY"] {
            result[key] = nil
        }
        return result
    }
}

enum ProviderState: Equatable {
    case checking, missing, installing, signedOut, signingIn, otherLogin, unknown
    case ready(String)
    case failed(String)
    var ready: Bool { if case .ready = self { return true }; return false }
    var busy: Bool { self == .checking || self == .installing || self == .signingIn }
    var title: String {
        switch self {
        case .checking: return "Checking this Mac…"
        case .missing: return "CLI not installed"
        case .installing: return "Installing CLI…"
        case .signedOut: return "Sign in with your subscription"
        case .signingIn: return "Finish sign-in in your browser"
        case .otherLogin: return "Subscription sign-in required"
        case .unknown: return "Couldn’t verify sign-in"
        case .ready(let detail): return "Ready · " + detail
        case .failed(let reason): return reason
        }
    }
}

extension SessionRecord {
    var provider: ChatProvider { ChatProvider(rawValue: agent) ?? .claude }
}
