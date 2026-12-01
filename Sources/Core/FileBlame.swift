import Foundation

/// A whole file's blame, for the editor's gutter (View ▸ Git Blame, JetBrains' Annotate with Git Blame): which commit
/// last changed each line, as blocks of lines from the same commit, each labelled with its short date and author.
/// Read from `git blame --porcelain`; with `--contents -` git blames the editor's own text, so unsaved edits line up
/// too. Lines changed since the last commit (git's all-zero hash) are not committed yet.
struct FileBlame: Equatable {
    struct Commit: Equatable {
        /// The full hash.
        let hash: String
        let author: String
        let date: Date
        let summary: String
        /// The file's path inside the repo in that commit; it may have been renamed since.
        let filename: String

        var shortHash: String { String(hash.prefix(7)) }
    }

    struct Block: Equatable {
        /// 1-based, both ends included.
        let lines: ClosedRange<Int>
        /// Nil for lines not committed yet.
        let commit: Commit?
    }

    /// In line order, covering every line.
    let blocks: [Block]

    var lineCount: Int { blocks.last?.lines.upperBound ?? 0 }

    /// The `git blame` arguments for a file inside the repo. With `contents` git reads the text to blame from its
    /// standard input instead of the file on disk.
    static func arguments(path: String, contents: Bool) -> [String] {
        ["-c", "core.quotepath=off", "blame", "--porcelain"] + (contents ? ["--contents", "-"] : []) + ["--", path]
    }

    /// Nil when git said nothing usable (not a repo, a file git does not know).
    init?(porcelain: String) {
        // Git describes a commit once, the first time it comes up; each group of lines names the file again.
        struct Info { var author = "", time: TimeInterval = 0, summary = "", filename = "" }
        var info: [String: Info] = [:]
        var owners: [Int: String] = [:]
        var current: String?
        var maxLine = 0
        for raw in porcelain.split(separator: "\n", omittingEmptySubsequences: false) {
            if raw.hasPrefix("\t") { continue } // the line's own text
            let parts = raw.split(separator: " ", maxSplits: 3)
            if parts.count >= 3, parts[0].count == 40, parts[0].allSatisfy(\.isHexDigit), let final = Int(parts[2]) {
                let hash = String(parts[0])
                current = hash
                if info[hash] == nil { info[hash] = Info() }
                owners[final] = hash
                maxLine = max(maxLine, final)
                continue
            }
            guard let hash = current, let space = raw.firstIndex(of: " ") else { continue }
            let value = String(raw[raw.index(after: space)...])
            switch raw[..<space] {
            case "author": info[hash]?.author = value
            case "author-time": info[hash]?.time = TimeInterval(value) ?? 0
            case "summary": info[hash]?.summary = value
            case "filename": info[hash]?.filename = value
            default: break
            }
        }
        guard maxLine > 0 else { return nil }
        var commits: [String: Commit?] = [:]
        for (hash, value) in info {
            commits[hash] = hash.allSatisfy { $0 == "0" } ? nil
                : Commit(hash: hash, author: value.author, date: Date(timeIntervalSince1970: value.time), summary: value.summary, filename: value.filename)
        }
        var blocks: [Block] = []
        var start = 1
        var owner = owners[1]
        for number in 1...(maxLine + 1) {
            let this = number <= maxLine ? owners[number] : nil
            if number > maxLine || this != owner {
                if number > start { blocks.append(Block(lines: start...(number - 1), commit: owner.flatMap { commits[$0] ?? nil })) }
                start = number
                owner = this
            }
        }
        self.blocks = blocks
    }

    init(blocks: [Block]) {
        self.blocks = blocks
    }

    /// The block holding a line (1-based).
    func block(containing line: Int) -> Block? {
        blockIndex(containing: line).map { blocks[$0] }
    }

    /// The index of the block holding a line, by binary search: the gutter asks for every line it draws.
    func blockIndex(containing line: Int) -> Int? {
        var low = 0, high = blocks.count - 1
        while low <= high {
            let middle = (low + high) / 2
            let block = blocks[middle]
            if line < block.lines.lowerBound { high = middle - 1 } else if line > block.lines.upperBound { low = middle + 1 } else { return middle }
        }
        return nil
    }

    // MARK: Words

    /// "12 Mar 2025": the gutter's short date, in British order.
    static func shortDate(_ date: Date, timeZone: TimeZone = .current) -> String {
        (timeZone == .current ? shortFormatter : formatter("d MMM yyyy", timeZone)).string(from: date)
    }

    /// Made once: a long file's blame has thousands of blocks to label.
    private static let shortFormatter = formatter("d MMM yyyy", .current)

    static func formatter(_ format: String, _ timeZone: TimeZone) -> DateFormatter {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_GB")
        formatter.timeZone = timeZone
        formatter.dateFormat = format
        return formatter
    }

    /// What the gutter writes at the top of a block: its date and author, or that it is not committed yet.
    static func label(_ commit: Commit?, timeZone: TimeZone = .current) -> (date: String, author: String) {
        guard let commit else { return ("Not committed", "") }
        return (shortDate(commit.date, timeZone: timeZone), commit.author)
    }
}

extension TipText {
    /// A blame block's popover: the commit's summary, then its hash, author and date, and what a click does.
    static func blame(_ block: FileBlame.Block, now: Date = Date(), timeZone: TimeZone = .current) -> TipDetail {
        let span = block.lines.count == 1 ? "Line \(block.lines.lowerBound)" : "Lines \(block.lines.lowerBound)–\(block.lines.upperBound)"
        guard let commit = block.commit else {
            return TipDetail("Not committed yet", lines: ["\(span) changed since the last commit"], note: "Click to see the file's uncommitted changes")
        }
        let formatter = FileBlame.formatter("d MMM yyyy, HH:mm", timeZone)
        return TipDetail(commit.summary.isEmpty ? commit.shortHash : commit.summary,
                         lines: ["\(commit.shortHash) · \(commit.author) · \(formatter.string(from: commit.date)) (\(SessionTree.age(commit.date, now: now)))", span],
                         note: "Click to see this commit's changes to the file")
    }
}
