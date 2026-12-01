import Foundation

/// The repo checks' settings (Settings ▸ Checks), stored in UserDefaults. Launch arguments override them, for
/// example `-plcSafetyFolders Safety` in a screenshot run.
enum HealthSettings {
    /// Protected folders: names of folders Claude must not edit, separated by commas. Empty: only a PLC project is
    /// told they aren't set. The key keeps its first name so a value saved before still counts.
    static let plcSafetyFolders = "plcSafetyFolders"
    /// Checks marked "Not useful", per repo path.
    static let hiddenChecks = "healthHiddenChecks"

    static var options: HealthOptions {
        HealthOptions(safetyFolders: HealthOptions.folders(from: UserDefaults.standard.string(forKey: plcSafetyFolders) ?? ""))
    }
}
