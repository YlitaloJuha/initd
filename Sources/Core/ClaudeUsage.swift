import Foundation

/// The reply to `get_context_usage` (verified with CLI 2.1.330): how full the context window is, by the CLI's count.
struct ContextUsage: Equatable {
    var totalTokens: Int
    var maxTokens: Int
    /// 0…100, as the CLI rounds it.
    var percentage: Int
    var model: String?
    var autoCompactThreshold: Int?

    init(totalTokens: Int, maxTokens: Int, percentage: Int, model: String? = nil, autoCompactThreshold: Int? = nil) {
        self.totalTokens = totalTokens
        self.maxTokens = maxTokens
        self.percentage = percentage
        self.model = model
        self.autoCompactThreshold = autoCompactThreshold
    }

    /// Reads the control response's `response` object; nil when it is not a context usage reply.
    init?(_ payload: JSONValue?) {
        guard let payload, let total = payload["totalTokens"]?.int, let max = payload["maxTokens"]?.int, max > 0 else { return nil }
        totalTokens = total
        maxTokens = max
        percentage = payload["percentage"]?.int ?? Int((Double(total) / Double(max) * 100).rounded())
        model = payload["model"]?.string
        autoCompactThreshold = payload["autoCompactThreshold"]?.int
    }
}

/// What the status bar says about Claude for the conversation in front: model, context and plan usage. Pure, so the
/// thresholds and the words are tested; the view only draws it.
struct ClaudeStatus: Equatable {
    /// The resolved model id from `system/init`, else the one asked for.
    var model: String?
    var effort: String?
    /// Tokens in the context window and its size, from `get_context_usage` or the last result.
    var contextTokens: Int?
    var contextWindow: Int?
    /// The CLI's own percentage when it gave one; it counts what the token arithmetic cannot see.
    var contextPercent: Int?
    /// Claude Code's estimate for this session so far, in US dollars.
    var costUSD: Double?
    var fiveHour: RateLimit.Window?
    var sevenDay: RateLimit.Window?
    var provider = ChatProvider.claude

    /// From this share up, context and usage earn the accent: they need the user soon.
    static let attention = 0.8

    /// The share of the context window in use, 0…1; nil until known.
    var context: Double? {
        if let contextPercent { return Double(contextPercent) / 100 }
        guard let contextTokens, let contextWindow, contextWindow > 0 else { return nil }
        return Double(contextTokens) / Double(contextWindow)
    }

    /// The fuller of the two plan windows, 0…1; nil when the CLI has not said (an API key has no such windows).
    var usage: Double? {
        [fiveHour?.utilization, sevenDay?.utilization].compactMap { $0 }.max()
    }

    var contextNeedsYou: Bool { (context ?? 0) >= Self.attention }
    var usageNeedsYou: Bool { (usage ?? 0) >= Self.attention }

    var modelName: String? { provider == .codex ? model : model.map(ModelCatalog.name(for:)) }

    /// "38 %".
    var contextText: String? { context.map(StatusText.context) }

    /// "Usage 45 %": the fuller window.
    var usageText: String? { usage.map { "Usage " + StatusText.context($0) } }

    /// Hover text for the context slot: "182,000 of 1,000,000 tokens · $1.24 this session (estimate) · claude-opus-5-5".
    var contextHelp: String {
        var parts: [String] = []
        if let contextTokens, let contextWindow {
            parts.append("\(Self.grouped(contextTokens)) of \(Self.grouped(contextWindow)) tokens")
        } else if let contextText {
            parts.append("\(contextText) of the context window")
        }
        if let costUSD, costUSD > 0 {
            parts.append(costUSD < 0.01 ? "under $0.01 this session (estimate)" : String(format: "$%.2f this session (estimate)", costUSD))
        }
        if let model { parts.append(model) }
        return parts.isEmpty ? "Context window in use" : parts.joined(separator: " · ")
    }

    /// `/status`: what the status bar's three slots say, in one line. "Opus 5.5, effort high · 182,000 of 1,000,000
    /// tokens · … · Five-hour window 45 %, resets in 2 h". Parts nobody has said yet are left out.
    func summary(now: Date = Date()) -> String {
        var parts = [(modelName ?? provider.product + "'s default model") + (effort.map { ", effort " + $0 } ?? "")]
        let context = contextHelp
        if context != "Context window in use" {
            parts.append(model.map { context.replacingOccurrences(of: " · " + $0, with: "") } ?? context)
        }
        let usage = usageHelp(now: now)
        if usage != "Plan usage" { parts.append(usage) }
        return parts.joined(separator: " · ")
    }

    /// Hover text for the usage slot: one part per window, with when it resets.
    func usageHelp(now: Date = Date()) -> String {
        var parts: [String] = []
        if let fiveHour { parts.append("Five-hour window \(StatusText.context(fiveHour.utilization))" + Self.resets(fiveHour.resetsAt, now: now)) }
        if let sevenDay { parts.append("Seven-day window \(StatusText.context(sevenDay.utilization))" + Self.resets(sevenDay.resetsAt, now: now)) }
        return parts.isEmpty ? "Plan usage" : parts.joined(separator: " · ")
    }

    /// ", resets in 2 h 10 min"; empty when unknown or past.
    static func resets(_ epoch: Int?, now: Date) -> String {
        guard let epoch else { return "" }
        let seconds = Int(Date(timeIntervalSince1970: TimeInterval(epoch)).timeIntervalSince(now))
        guard seconds > 0 else { return "" }
        let minutes = seconds / 60
        if minutes < 60 { return ", resets in \(max(minutes, 1)) min" }
        let hours = minutes / 60
        if hours < 48 { return minutes % 60 == 0 ? ", resets in \(hours) h" : ", resets in \(hours) h \(minutes % 60) min" }
        return ", resets in \(hours / 24) days"
    }

    static func grouped(_ number: Int) -> String {
        let formatter = NumberFormatter()
        formatter.numberStyle = .decimal
        formatter.groupingSeparator = ","
        formatter.usesGroupingSeparator = true
        return formatter.string(from: NSNumber(value: number)) ?? "\(number)"
    }
}
