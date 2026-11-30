import Foundation

/// The permission mode a session goes back to: the user's own Claude Code default, so a setting such as
/// `"defaultMode": "auto"` holds in initd too. Sessions launch without `--permission-mode` (Claude Code reads its
/// settings itself); this is only needed when initd puts a session back after Plan first.
enum PermissionDefaults {
    /// Claude Code calls its asking mode "manual" on the command line and reports it as "default".
    static let manual = "manual"

    /// `permissions.defaultMode` from the most specific settings file that sets it: the folder's
    /// `.claude/settings.local.json`, then its `.claude/settings.json`, then `~/.claude/settings.json`. Nil when
    /// none does.
    static func mode(folder: URL, home: URL) -> String? {
        let files = [folder.appendingPathComponent(".claude/settings.local.json"),
                     folder.appendingPathComponent(".claude/settings.json"),
                     home.appendingPathComponent(".claude/settings.json")]
        for file in files {
            guard let data = try? Data(contentsOf: file), let object = try? JSONSerialization.jsonObject(with: data),
                  let mode = JSONValue(object)["permissions"]?["defaultMode"]?.string, !mode.isEmpty else { continue }
            return normal(mode)
        }
        return nil
    }

    /// A mode as initd keeps it: "default" is "manual".
    static func normal(_ mode: String) -> String { mode == "default" ? manual : mode }
}
