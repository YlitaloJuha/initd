import Foundation

/// A comment the user left on lines of a diff in the review.
struct ReviewComment: Equatable {
    /// Repo-relative path.
    var path: String
    /// Line numbers in the file as it is now (the old file's for removed lines).
    var lines: ClosedRange<Int>
    /// The lines commented on, as they read in the diff.
    var quote: String
    var text: String
    /// On removed lines, numbered as in the old file; shown under that line only.
    var oldSide = false

    /// "src/cart.ts:12" or "src/cart.ts:12-14".
    var place: String {
        lines.count == 1 ? "\(path):\(lines.lowerBound)" : "\(path):\(lines.lowerBound)-\(lines.upperBound)"
    }
}

/// Review comments as one message to Claude: the data first, numbered, and the request last.
enum ReviewMessage {
    /// At most this many quoted lines per comment, so a long selection does not bury the comment.
    static let quoteLines = 4

    static func text(_ comments: [ReviewComment]) -> String {
        var out = ["Comments on your changes:"]
        for (index, comment) in comments.enumerated() {
            out.append("\(index + 1). \(comment.place)")
            let quoted = comment.quote.components(separatedBy: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
            for line in quoted.prefix(quoteLines) { out.append("   > " + line) }
            if quoted.count > quoteLines { out.append("   > …") }
            for line in comment.text.trimmingCharacters(in: .whitespacesAndNewlines).components(separatedBy: "\n") { out.append("   " + line) }
        }
        out.append(comments.count == 1 ? "Address the comment and reply briefly." : "Address each numbered comment and reply briefly per number.")
        return out.joined(separator: "\n")
    }
}
