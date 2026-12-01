import Foundation

/// What a detail popover says: a title line, a few lines of detail under it and an optional quiet note at the foot
/// ("Click to show them"). The popover is our tooltip (`Tooltips`, Sources/App/Tooltip.swift) with more in it, so it
/// keeps the tooltip's timing; a tip with only a title looks as tooltips always did.
///
/// Every piece of information the interface shows (a count, a mark, a letter, an arrow, a cost) gets one of these,
/// worded here so the words are tested and the views only draw them. Detail that needs git comes later: the popover
/// shows what is known at once and fills in when the rest arrives.
struct TipDetail: Equatable {
    var title: String
    var lines: [String] = []
    var note: String?

    init(_ title: String, lines: [String] = [], note: String? = nil) {
        self.title = title
        self.lines = lines.filter { !$0.isEmpty }
        self.note = note.flatMap { $0.isEmpty ? nil : $0 }
    }

    /// A tip written as text: its first line is the title, the rest are detail. Older tips joined their parts with
    /// " · " on one line; those become lines of their own, so a long one reads as a list.
    init(text: String) {
        var parts = text.components(separatedBy: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        let first = parts.isEmpty ? "" : parts.removeFirst()
        let pieces = first.components(separatedBy: " · ")
        if pieces.count > 1, first.count > Self.splitAt {
            self.init(pieces[0], lines: Array(pieces.dropFirst()) + parts)
        } else {
            self.init(first, lines: parts)
        }
    }

    /// A one-line tip longer than this splits at its " · ".
    static let splitAt = 48

    /// No detail beyond the title: drawn as a plain tooltip.
    var isPlain: Bool { lines.isEmpty && note == nil }

    /// All of it as text, for VoiceOver's help and the `-tipLog` file.
    var text: String { ([title] + lines + [note].compactMap { $0 }).joined(separator: "\n") }

    /// More lines added under these, without repeating one already there.
    func adding(_ more: [String], note: String? = nil) -> TipDetail {
        TipDetail(title, lines: lines + more.filter { !lines.contains($0) }, note: note ?? self.note)
    }
}

/// The words of the detail popovers that are more than a sentence: what each count, mark and letter means.
enum TipText {
    /// How many subjects a list of commits shows before "and 3 more".
    static let listLimit = 5

    // MARK: Sync

    /// The status bar's "↑2 ↓1": what to push and pull, the subjects of each once they load.
    static func sync(ahead: Int, behind: Int, hasUpstream: Bool, branch: String?, toPush: [String] = [], toPull: [String] = []) -> TipDetail {
        guard hasUpstream else {
            return TipDetail("Never pushed", lines: ["\(count(ahead, "commit")) beyond the base branch"] + bullets(toPush, total: ahead),
                             note: branch.map { "Push publishes \($0) to origin" })
        }
        if ahead == 0 && behind == 0 { return TipDetail("Up to date with the remote", lines: branch.map { ["\($0) matches origin"] } ?? []) }
        let title = ahead > 0 ? "\(count(ahead, "commit")) to push" : "\(count(behind, "commit")) to pull"
        var lines = ahead > 0 ? bullets(toPush, total: ahead) : bullets(toPull, total: behind)
        if ahead > 0 && behind > 0 {
            lines.append("\(count(behind, "commit")) to pull")
            lines += bullets(toPull, total: behind)
        }
        return TipDetail(title, lines: lines, note: behind > 0 && ahead > 0 ? "The branch and origin have both moved on" : nil)
    }

    /// "· Fix the cart rounding", up to `listLimit`, then "and 3 more".
    static func bullets(_ subjects: [String], total: Int) -> [String] {
        guard !subjects.isEmpty else { return [] }
        let shown = subjects.prefix(listLimit).map { "· " + $0 }
        let rest = max(total, subjects.count) - shown.count
        return shown + (rest > 0 ? ["and \(rest) more"] : [])
    }

    // MARK: Files

    /// A git status letter in a changes list: "M" says "Modified" and whether it is staged.
    static func fileStatus(_ letter: String, staged: Bool? = nil, added: Int? = nil, removed: Int? = nil, renamedFrom: String? = nil) -> TipDetail {
        let name: String
        let meaning: String
        switch letter {
        case "U", "?": (name, meaning) = ("Untracked", "A new file git does not know yet")
        case "A": (name, meaning) = ("Added", "A new file, staged for the next commit")
        case "D": (name, meaning) = ("Deleted", "Removed since the last commit")
        case "R": (name, meaning) = ("Renamed", renamedFrom.map { "Was \($0)" } ?? "Moved or renamed since the last commit")
        case "C": (name, meaning) = ("Copied", "A copy of another file")
        // As VS Code marks it: both sides changed the file and git could not merge them (`git status --porcelain`
        // never prints ignored files without `--ignored`, which nothing here asks for).
        case "!": (name, meaning) = ("Conflicted", "Git could not merge it: resolve the conflicts, then commit")
        default: (name, meaning) = ("Modified", "Changed since the last commit")
        }
        let title: String
        switch staged {
        case true?: title = name + ", staged"
        case false? where letter != "U" && letter != "?": title = name + ", not staged"
        default: title = name
        }
        var lines = [meaning]
        if let added, let removed { lines.append(lineCounts(added: added, removed: removed).title) }
        return TipDetail(title, lines: lines)
    }

    /// "+2 −0": lines added and removed, in words.
    static func lineCounts(added: Int, removed: Int, files: Int? = nil) -> TipDetail {
        let parts = [added > 0 ? "\(count(added, "line")) added" : nil, removed > 0 ? "\(count(removed, "line")) removed" : nil].compactMap { $0 }
        let title = parts.isEmpty ? "No lines changed" : parts.joined(separator: ", ")
        return TipDetail(title, lines: files.map { ["Across \(count($0, "file"))"] } ?? [])
    }

    /// A summary as the reader's bar shows it: "+3 −1" in words; anything else ("412 lines") as it is.
    static func summary(_ text: String) -> TipDetail {
        let parts = text.split(separator: " ")
        if parts.count == 2, parts[0].hasPrefix("+"), parts[1].hasPrefix("−"),
           let added = Int(parts[0].dropFirst()), let removed = Int(parts[1].dropFirst()) {
            return lineCounts(added: added, removed: removed).adding(["Against the last commit"])
        }
        return TipDetail(text)
    }

    /// The status bar's "3 changed".
    static func changes(_ count: Int, staged: Int? = nil, untracked: Int? = nil) -> TipDetail {
        var lines: [String] = []
        if let staged, staged > 0 { lines.append("\(staged) staged") }
        if let untracked, untracked > 0 { lines.append("\(untracked) untracked") }
        return TipDetail("\(Self.count(count, "file")) with uncommitted changes", lines: lines, note: "Click to show them")
    }

    // MARK: Claude

    /// A turn's cost on its footer: tokens in and out and the model, from the CLI's result.
    static func turnCost(_ cost: Double?, durationMs: Int?, inputTokens: Int?, outputTokens: Int?, cacheRead: Int?, model: String?, steps: Int?) -> TipDetail {
        let title: String
        if let cost, cost > 0 {
            title = (cost < 0.01 ? "Under $0.01" : String(format: "$%.2f", cost)) + " for this turn"
        } else {
            title = "This turn"
        }
        var lines: [String] = []
        if let durationMs { lines.append("Took " + duration(durationMs)) }
        if let inputTokens { lines.append("\(grouped(inputTokens)) tokens in" + (cacheRead.map { $0 > 0 ? ", \(grouped($0)) from cache" : "" } ?? "")) }
        if let outputTokens { lines.append("\(grouped(outputTokens)) tokens out") }
        if let steps, steps > 1 { lines.append("\(steps) model calls") }
        if let model { lines.append(model) }
        return TipDetail(title, lines: lines, note: cost == nil ? nil : "Claude Code's estimate")
    }

    /// "4.2 s", "1 min 12 s", "1 h 3 min".
    static func duration(_ milliseconds: Int) -> String {
        let seconds = Double(milliseconds) / 1000
        if seconds < 60 { return String(format: seconds < 10 ? "%.1f s" : "%.0f s", seconds) }
        let whole = Int(seconds.rounded())
        if whole < 3600 { return whole % 60 == 0 ? "\(whole / 60) min" : "\(whole / 60) min \(whole % 60) s" }
        return "\(whole / 3600) h \(whole % 3600 / 60) min"
    }

    /// The permission mode in the status bar, and what it lets Claude do.
    static func permissionMode(_ mode: String) -> TipDetail {
        let meaning: String
        switch mode.lowercased() {
        case "plan": meaning = "Claude plans first and asks before changing anything"
        case "accept edits", "acceptedits", "edits": meaning = "File edits go ahead; commands still ask"
        case "bypass", "bypasspermissions", "bypass permissions": meaning = "Nothing asks first"
        case "read-only", "read only": meaning = "Claude reads; nothing is changed"
        default: meaning = "Claude asks before edits and commands that need it"
        }
        return TipDetail("Permission mode: " + mode, lines: [meaning], note: "Click to change it")
    }

    /// The status bar's line and column.
    static func position(line: Int, column: Int, endLine: Int, length: Int, totalLines: Int?) -> TipDetail {
        let title = endLine > line ? "Lines \(line) to \(endLine)" : "Line \(line), column \(column)"
        var lines: [String] = []
        if endLine > line { lines.append("\(count(endLine - line + 1, "line")) selected") } else if length > 0 { lines.append("\(count(length, "character")) selected") }
        if let totalLines { lines.append("\(count(totalLines, "line")) in the file") }
        return TipDetail(title, lines: lines)
    }

    // MARK: Pull requests and branches

    /// A pull request's checks: "3 passed, 1 failed", each failing one named.
    static func checks(passed: Int, failed: Int, pending: Int, failing: [String] = []) -> TipDetail {
        let total = passed + failed + pending
        guard total > 0 else { return TipDetail("No checks") }
        let title: String
        if failed > 0 { title = "\(failed) of \(count(total, "check")) failed" } else if pending > 0 { title = "\(pending) of \(count(total, "check")) running" } else { title = "All \(count(total, "check")) passed" }
        var lines = [passed > 0 ? "\(passed) passed" : nil, failed > 0 ? "\(failed) failed" : nil, pending > 0 ? "\(pending) running" : nil].compactMap { $0 }
        lines += bullets(failing, total: failed).map { $0.replacingOccurrences(of: "· ", with: "✗ ") }
        return TipDetail(title, lines: lines)
    }

    /// A reviewer's state on a pull request.
    static func review(_ state: String, by reviewer: String? = nil) -> TipDetail {
        let who = reviewer ?? "A reviewer"
        switch state.uppercased() {
        case "APPROVED": return TipDetail("Approved", lines: ["\(who) approved these changes"])
        case "CHANGES_REQUESTED": return TipDetail("Changes requested", lines: ["\(who) asked for changes before merging"])
        case "REVIEW_REQUIRED": return TipDetail("Review required", lines: ["The base branch needs an approving review"])
        case "COMMENTED": return TipDetail("Commented", lines: ["\(who) left comments without a verdict"])
        case "PENDING": return TipDetail("Review requested", lines: ["Waiting for \(reviewer ?? "a reviewer")"])
        case "DISMISSED": return TipDetail("Review dismissed", lines: ["\(who)'s review no longer counts"])
        default: return TipDetail(state.capitalized)
        }
    }

    /// A branch's "↑2 ↓1" against its upstream, in a branch list.
    static func branchSync(branch: String, ahead: Int, behind: Int, upstream: String?) -> TipDetail {
        guard let upstream else { return TipDetail("Not pushed", lines: ["\(branch) has no branch on the remote"]) }
        if ahead == 0 && behind == 0 { return TipDetail("Up to date", lines: ["Matches \(upstream)"]) }
        let lines = [ahead > 0 ? "\(count(ahead, "commit")) not on \(upstream)" : nil, behind > 0 ? "\(count(behind, "commit")) on \(upstream) not here" : nil].compactMap { $0 }
        return TipDetail(ahead > 0 && behind > 0 ? "Diverged from \(upstream)" : ahead > 0 ? "Ahead of \(upstream)" : "Behind \(upstream)", lines: lines)
    }

    /// A count in a badge: "3" on a tab or a strip.
    static func badge(_ count: Int, of thing: String, meaning: String? = nil) -> TipDetail {
        TipDetail(Self.count(count, thing), lines: meaning.map { [$0] } ?? [])
    }

    // MARK: Status bar

    /// The model slot: its name, the id it resolved to and the effort.
    static func model(_ status: ClaudeStatus) -> TipDetail {
        TipDetail("Model: " + (status.modelName ?? "default"), lines: [status.model, status.effort.map { "Effort: " + $0 }].compactMap { $0 },
                  note: "Click to change it")
    }

    /// The context slot: how full, by tokens; the session's cost so far; when it compacts.
    static func context(_ status: ClaudeStatus) -> TipDetail {
        let title = status.context.map { StatusText.context($0) + " of the context window in use" } ?? "Context window"
        var lines: [String] = []
        if let tokens = status.contextTokens, let window = status.contextWindow {
            lines.append("\(grouped(tokens)) of \(grouped(window)) tokens")
        }
        if let cost = status.costUSD, cost > 0 {
            lines.append((cost < 0.01 ? "Under $0.01" : String(format: "$%.2f", cost)) + " this session (estimate)")
        }
        if (status.context ?? 0) >= ClaudeStatus.attention { lines.append("Nearly full: Claude compacts the conversation soon") }
        return TipDetail(title, lines: lines, note: "Click for compact and clear")
    }

    /// The plan usage slot: each window and when it resets.
    static func usage(_ status: ClaudeStatus, now: Date = Date()) -> TipDetail {
        let title = status.usage.map { "Plan usage " + StatusText.context($0) } ?? "Plan usage"
        var lines: [String] = []
        if let window = status.fiveHour { lines.append("Five-hour window \(StatusText.context(window.utilization))" + ClaudeStatus.resets(window.resetsAt, now: now)) }
        if let window = status.sevenDay { lines.append("Seven-day window \(StatusText.context(window.utilization))" + ClaudeStatus.resets(window.resetsAt, now: now)) }
        return TipDetail(title, lines: lines, note: "The fuller window shows")
    }

    // MARK: Git output

    /// Lines added and removed from `git diff --numstat` output, summed; nil when it says nothing (no such
    /// change). A binary file ("-  -") counts as none.
    static func numstat(_ output: String) -> (added: Int, removed: Int)? {
        var added = 0, removed = 0, any = false
        for line in output.split(separator: "\n") {
            let fields = line.split(separator: "\t", omittingEmptySubsequences: false)
            guard fields.count >= 3 else { continue }
            any = true
            added += Int(fields[0]) ?? 0
            removed += Int(fields[1]) ?? 0
        }
        return any ? (added, removed) : nil
    }

    /// How many files of `git status --porcelain` output are staged (anything in the index column) and untracked.
    static func statusCounts(_ porcelain: String) -> (staged: Int, untracked: Int) {
        var staged = 0, untracked = 0
        for line in porcelain.split(separator: "\n") where line.count > 2 {
            let index = line[line.startIndex]
            if index == "?" { untracked += 1 } else if index != " " { staged += 1 }
        }
        return (staged, untracked)
    }

    /// Subjects, one per line of `git log --format=%s` output.
    static func subjects(_ output: String) -> [String] {
        output.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }

    // MARK: Words

    /// "1 commit", "3 commits".
    static func count(_ n: Int, _ noun: String) -> String { n == 1 ? "1 \(noun)" : "\(n) \(noun)s" }

    /// "1,234,567".
    static func grouped(_ number: Int) -> String {
        let formatter = NumberFormatter()
        formatter.numberStyle = .decimal
        formatter.usesGroupingSeparator = true
        formatter.groupingSeparator = ","
        formatter.groupingSize = 3
        return formatter.string(from: NSNumber(value: number)) ?? String(number)
    }
}
