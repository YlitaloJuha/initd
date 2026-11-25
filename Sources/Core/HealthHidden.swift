import Foundation

/// The health checks someone marked "Not useful" for one repo. Kept per repo path, so a check that is noise in one
/// repo still speaks in the others. Stored as a plain dictionary (repo path -> check ids) in the user's settings.
struct HealthHidden: Equatable {
    private(set) var byRepo: [String: Set<String>] = [:]

    init(stored: [String: Any]? = nil) {
        for (repo, value) in stored ?? [:] {
            let ids = (value as? [String] ?? []).filter(HealthCatalog.contains)
            if !ids.isEmpty { byRepo[repo] = Set(ids) }
        }
    }

    /// What to save: repo path -> sorted check ids.
    var stored: [String: [String]] { byRepo.mapValues { $0.sorted() } }

    func isHidden(_ id: String, in repo: String) -> Bool { byRepo[repo]?.contains(id) ?? false }

    func hidden(in repo: String) -> [String] { (byRepo[repo] ?? []).sorted() }

    mutating func hide(_ id: String, in repo: String) {
        byRepo[repo, default: []].insert(id)
    }

    mutating func show(_ id: String, in repo: String) {
        byRepo[repo]?.remove(id)
        if byRepo[repo]?.isEmpty == true { byRepo[repo] = nil }
    }

    /// Every hidden check, by repo path then by the catalogue's order, for the settings list.
    var all: [(repo: String, id: String)] {
        let order = HealthCatalog.all.map(\.id)
        return byRepo.keys.sorted().flatMap { repo in
            (byRepo[repo] ?? []).sorted { (order.firstIndex(of: $0) ?? 0) < (order.firstIndex(of: $1) ?? 0) }.map { (repo, $0) }
        }
    }

    /// A report with the hidden checks taken out, so they neither show nor raise the sidebar mark.
    func filter(_ report: HealthReport, repo: String) -> HealthReport {
        var copy = report
        copy.results = report.results.filter { !isHidden($0.id, in: repo) }
        return copy
    }
}
