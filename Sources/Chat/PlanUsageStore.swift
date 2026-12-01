import Foundation
import Combine

/// The account's plan usage (`PlanUsage`), shared by every conversation and window and kept between launches, so the
/// status bar can always say how much of the five-hour and weekly windows is used, not only after the conversation in
/// front has had a turn.
final class PlanUsageStore: ObservableObject {
    static let shared = PlanUsageStore()
    private static let key = "planUsage"

    @Published private(set) var usage: PlanUsage

    private init() {
        usage = PlanUsage.decode(UserDefaults.standard.data(forKey: Self.key))
    }

    /// A session's `rate_limit_event`.
    func record(_ limit: RateLimit) {
        var next = usage
        next.record(limit)
        guard next != usage else { return }
        usage = next
        UserDefaults.standard.set(next.encoded(), forKey: Self.key)
    }

    /// What is still current now.
    var current: PlanUsage { usage.current() }
}
