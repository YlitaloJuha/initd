import Foundation

/// "182 / 200 lines" in the reader's breadcrumb for the files Claude reads as standing instructions. The standard is
/// taught only while such a file is open, and the same 200 the health check (I4) uses.
enum InstructionGauge {
    static let limit = 200
    static let names: Set<String> = ["CLAUDE.md", "AGENTS.md", "SKILL.md", "CLAUDE.local.md"]
    static let help = "Claude's guidance is to keep this file under about 200 lines; longer files are followed less reliably."

    /// The gauge for a file name, or nil when the file is not an instruction file.
    static func text(fileName: String, lines: Int) -> String? {
        names.contains(fileName) ? "\(lines) / \(limit) lines" : nil
    }

    static func isOver(_ lines: Int) -> Bool { lines > limit }
}
