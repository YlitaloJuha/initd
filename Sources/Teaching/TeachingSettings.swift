import Foundation
import Combine

/// The few teaching settings (Settings ▸ Teaching), stored in UserDefaults. Launch arguments override them, for
/// example `-plcSafetyFolders Safety` in a screenshot run.
enum TeachingSettings {
    /// Known terms get a dotted underline and explain themselves when clicked. Default on.
    static let underlineTerms = "teachingUnderlineTerms"
    /// "Why?" buttons next to health checks and other app-written text. Default on.
    static let showWhy = "teachingShowWhy"
    /// Folder names that hold PLC safety code, separated by commas. Empty: the safety check says it can't tell.
    static let plcSafetyFolders = "plcSafetyFolders"
    /// Health checks marked "Not useful", per repo path.
    static let hiddenChecks = "healthHiddenChecks"

    static var underlinesTerms: Bool { UserDefaults.standard.object(forKey: underlineTerms) as? Bool ?? true }
    static var showsWhy: Bool { UserDefaults.standard.object(forKey: showWhy) as? Bool ?? true }

    static var healthOptions: HealthOptions {
        HealthOptions(safetyFolders: HealthOptions.folders(from: UserDefaults.standard.string(forKey: plcSafetyFolders) ?? ""))
    }
}

/// The glossary the app explains terms with: the built-in terms, plus or overridden by the home repo's own
/// `glossary.md` (lines `- **Term**: definition`). ⌘K searches it with `Glossary.search(query, in: GlossaryStore.shared.terms)`.
final class GlossaryStore: ObservableObject {
    static let shared = GlossaryStore()

    @Published private(set) var terms: [GlossaryTerm] = Glossary.terms
    private var loadedFrom: URL??

    /// Reads `<home>/glossary.md` once per home repo; with no home repo, the built-in terms.
    func load(home: URL?) {
        guard loadedFrom != .some(home) else { return }
        loadedFrom = .some(home)
        guard let file = home?.appendingPathComponent("glossary.md"),
              let text = try? String(contentsOf: file, encoding: .utf8)
        else {
            terms = Glossary.terms
            return
        }
        terms = Glossary.merged(with: Glossary.parseOverrides(text))
    }
}
