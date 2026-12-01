import Foundation

/// The plan's usage windows for the whole account, not one conversation: the CLI reports them on any session's turn
/// (`rate_limit_event`), and every session shares them. The newest report wins, it is saved between launches, and a
/// window whose reset time has passed is dropped as no longer known, so the status bar never shows a stale number.
struct PlanUsage: Codable, Equatable {
    struct Window: Codable, Equatable {
        /// 0…1
        var utilization: Double
        /// Seconds since 1970.
        var resetsAt: Int?
    }

    var fiveHour: Window?
    var sevenDay: Window?
    /// When the CLI last said, in seconds since 1970.
    var seen: TimeInterval = 0

    /// Takes a report if it is not older than the one kept. A report without a window keeps the one known.
    mutating func record(_ limit: RateLimit, at now: Date = Date()) {
        let time = now.timeIntervalSince1970
        guard time >= seen else { return }
        if let window = limit.fiveHour { fiveHour = Window(utilization: window.utilization, resetsAt: window.resetsAt) }
        if let window = limit.sevenDay { sevenDay = Window(utilization: window.utilization, resetsAt: window.resetsAt) }
        if limit.fiveHour != nil || limit.sevenDay != nil { seen = time }
    }

    /// The windows still current at `now`: one past its reset has started again, so its number is no longer known.
    func current(at now: Date = Date()) -> PlanUsage {
        var out = self
        let time = Int(now.timeIntervalSince1970)
        if let reset = fiveHour?.resetsAt, reset <= time { out.fiveHour = nil }
        if let reset = sevenDay?.resetsAt, reset <= time { out.sevenDay = nil }
        return out
    }

    var isEmpty: Bool { fiveHour == nil && sevenDay == nil }

    /// As `ClaudeStatus` takes them.
    var windows: (fiveHour: RateLimit.Window?, sevenDay: RateLimit.Window?) {
        (fiveHour.map { RateLimit.Window(utilization: $0.utilization, resetsAt: $0.resetsAt) },
         sevenDay.map { RateLimit.Window(utilization: $0.utilization, resetsAt: $0.resetsAt) })
    }

    /// The status bar's words: "5 h 45 % · week 20 %", the windows the CLI has reported; "Usage" before it has.
    var text: String {
        var parts: [String] = []
        if let fiveHour { parts.append("5 h " + StatusText.context(fiveHour.utilization)) }
        if let sevenDay { parts.append("week " + StatusText.context(sevenDay.utilization)) }
        return parts.isEmpty ? "Usage" : parts.joined(separator: " · ")
    }

    func encoded() -> Data? { try? JSONEncoder().encode(self) }
    static func decode(_ data: Data?) -> PlanUsage { data.flatMap { try? JSONDecoder().decode(PlanUsage.self, from: $0) } ?? PlanUsage() }
}
