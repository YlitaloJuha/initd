import Foundation

/// The repo checks' settings (Settings ▸ Checks), stored in UserDefaults. Launch arguments override them, for
/// example `-plcSafetyFolders Safety` in a screenshot run.
enum HealthSettings {
    /// Folder names that hold PLC safety code, separated by commas. Empty: the safety check says it can't tell.
    static let plcSafetyFolders = "plcSafetyFolders"
    /// Checks marked "Not useful", per repo path.
    static let hiddenChecks = "healthHiddenChecks"

    static var options: HealthOptions {
        HealthOptions(safetyFolders: HealthOptions.folders(from: UserDefaults.standard.string(forKey: plcSafetyFolders) ?? ""))
    }
}
