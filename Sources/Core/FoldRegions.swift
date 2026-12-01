import Foundation

/// A stretch of a file that folds away in the editor, as in VS Code and JetBrains IDEs. The line it starts on stays
/// in view; `hidden` (from somewhere on that line onwards) is drawn as `placeholder`: `function f() {…}`,
/// `def run(): …`, `## Seed data …`.
struct FoldRegion: Equatable {
    enum Kind: String {
        /// `{ … }`, `[ … ]` or `( … )` over more than one line: hidden from the opener to the closer, both included.
        case brackets
        /// The lines indented under a line (Python, YAML, and languages without brackets).
        case indentation
        /// A markdown heading's section, up to the next heading of the same or a higher level.
        case heading
        /// A markdown code block.
        case fence
        /// `// region` … `// endregion` (and `#region`, `<!-- #region -->`, `// <editor-fold>`).
        case marker
        /// A block comment or a triple-quoted string over more than one line.
        case comment
    }

    var kind: Kind
    /// Where the line it starts on begins (a UTF-16 offset, as all offsets here).
    var lineStart: Int
    /// The characters folded away, drawn as `placeholder`.
    var hidden: NSRange
    var placeholder: String
    /// The lines (0-based) it started and ended on when it was found; edits since may have moved them.
    var startLine: Int
    var endLine: Int
    /// 1 for a region inside no other, 2 for one inside that, and so on (Fold Level).
    var level = 1
}

/// Finds the regions of a file, in one pass per kind, off the main thread. The rules are VS Code's and JetBrains':
/// brackets for languages that have them (skipping strings and comments, which the tokeniser marks), indentation
/// for Python, YAML and the rest, headings and code blocks for markdown, and region markers everywhere. One region
/// per line: the one that reaches furthest, so a line folds what it opens.
enum FoldRegions {
    /// More than this keeps the outermost ones (VS Code stops at 5,000; a generated file can have far more).
    static let maximum = 50_000

    enum Strategy: Equatable { case none, brackets, indentation, markdown }

    static func strategy(for language: SyntaxLanguage?) -> Strategy {
        guard let language else { return .indentation }
        switch language {
        case .diff: return .none
        case .markdown: return .markdown
        case .swift, .javascript, .typescript, .tsx, .json, .css, .scss, .go, .rust, .c, .cpp, .objc, .java, .kotlin, .csharp, .php:
            return .brackets
        default:
            return .indentation
        }
    }

    /// Tokens whose brackets are not code.
    private static let notCode: Set<SyntaxKind> = [.comment, .string, .escape, .regex, .key, .attributeValue]

    /// Every region of `text`, sorted by where its hidden text starts. `tokens` are the tokeniser's for the same
    /// text, when already at hand (the edit buffer keeps them); otherwise the text is read here.
    static func find(in text: NSString, language: SyntaxLanguage?, tokens: [SyntaxToken]? = nil) -> [FoldRegion] {
        let strategy = strategy(for: language)
        guard strategy != .none, text.length > 0 else { return [] }
        let tokens = strategy == .markdown ? [] : tokens ?? language.map { Tokenizer.tokens(in: text, language: $0) } ?? []
        var units = [UInt16](repeating: 0, count: text.length)
        text.getCharacters(&units, range: NSRange(location: 0, length: text.length))
        return units.withUnsafeBufferPointer { buffer in
            let text = Units(buffer)
            var found: [FoldRegion] = []
            switch strategy {
            case .brackets:
                found += brackets(text, tokens: tokens)
                found += comments(text, tokens: tokens)
            case .indentation:
                found += indentation(text)
                found += brackets(text, tokens: tokens)
                found += comments(text, tokens: tokens)
            case .markdown:
                found += markdown(text)
            case .none:
                break
            }
            // In markdown a `#` starts a heading, not a comment: only `<!-- #region -->` there.
            found += markers(text, leads: strategy == .markdown ? [Array("<!--".utf16)] : commentLeads)
            return arranged(found)
        }
    }

    // MARK: The text

    /// The file's UTF-16 and its line starts.
    struct Units {
        let u: UnsafeBufferPointer<UInt16>
        let lines: LineIndex
        var count: Int { u.count }

        init(_ u: UnsafeBufferPointer<UInt16>) {
            self.u = u
            lines = LineIndex(utf16: u)
        }

        var lineCount: Int { lines.starts.count }
        func start(_ line: Int) -> Int { lines.starts[line] }

        /// Where a line's text ends, before its line break.
        func contentEnd(_ line: Int) -> Int {
            let start = lines.starts[line]
            var end = line + 1 < lines.starts.count ? lines.starts[line + 1] : u.count
            if end > start, u[end - 1] == 10 { end -= 1 }
            if end > start, u[end - 1] == 13 { end -= 1 }
            return end
        }

        /// The first character of a line that is not a space or a tab, or nil for a blank line.
        func firstText(_ line: Int) -> Int? {
            var at = lines.starts[line]
            let end = contentEnd(line)
            while at < end, u[at] == 32 || u[at] == 9 { at += 1 }
            return at < end ? at : nil
        }

        /// How far a line is indented, in columns (a tab to the next multiple of four), or nil for a blank line.
        func indent(_ line: Int) -> Int? {
            var at = lines.starts[line]
            let end = contentEnd(line)
            var columns = 0
            while at < end {
                switch u[at] {
                case 32: columns += 1
                case 9: columns += IndentStyle.tabWidth - columns % IndentStyle.tabWidth
                default: return columns
                }
                at += 1
            }
            return nil
        }

        func hasPrefix(_ prefix: [UInt16], at at: Int, before end: Int) -> Bool {
            guard at + prefix.count <= end else { return false }
            for k in 0..<prefix.count where u[at + k] != prefix[k] { return false }
            return true
        }

        /// A region from the end of `first`'s text to the end of `last`'s: the first line stays, the rest hides.
        func linesRegion(_ kind: FoldRegion.Kind, from first: Int, to last: Int, placeholder: String = "…") -> FoldRegion? {
            guard last > first else { return nil }
            let from = contentEnd(first), to = contentEnd(last)
            guard to > from else { return nil }
            return FoldRegion(kind: kind, lineStart: start(first), hidden: NSRange(location: from, length: to - from),
                              placeholder: placeholder, startLine: first, endLine: last)
        }
    }

    // MARK: Brackets

    private static let openers: [UInt16: UInt16] = [0x28: 0x29, 0x5B: 0x5D, 0x7B: 0x7D]
    private static let closers: [UInt16: UInt16] = [0x29: 0x28, 0x5D: 0x5B, 0x7D: 0x7B]

    /// Each opener's match, counted outside strings and comments. A closer with no opener of its kind near the top
    /// of the stack is a stray one and is passed over, so one typo does not shift every region after it.
    static func brackets(_ text: Units, tokens: [SyntaxToken]) -> [FoldRegion] {
        let skipped = tokens.filter { notCode.contains($0.kind) && $0.length > 0 }
        let u = text.u
        let count = u.count
        var stack: [(unit: UInt16, at: Int, line: Int, lineStart: Int)] = []
        var found: [FoldRegion] = []
        var line = 0, lineStart = 0
        var next = 0 // the next skipped token
        var k = 0
        while k < count {
            if next < skipped.count, skipped[next].location <= k {
                // Over a string or comment, counting its line breaks.
                let end = min(skipped[next].end, count)
                while k < end {
                    if u[k] == 10 || (u[k] == 13 && !(k + 1 < count && u[k + 1] == 10)) {
                        line += 1
                        lineStart = k + 1
                    }
                    k += 1
                }
                next += 1
                continue
            }
            let unit = u[k]
            if unit == 10 || (unit == 13 && !(k + 1 < count && u[k + 1] == 10)) {
                line += 1
                lineStart = k + 1
            } else if openers[unit] != nil {
                stack.append((unit, k, line, lineStart))
            } else if let opener = closers[unit] {
                // The nearest opener of this kind, if it is no more than two from the top.
                if let index = stack.lastIndex(where: { $0.unit == opener }), stack.count - index <= 3 {
                    let open = stack[index]
                    stack.removeSubrange(index...)
                    if line > open.line {
                        let placeholder = String(utf16CodeUnits: [opener], count: 1) + "…" + String(utf16CodeUnits: [unit], count: 1)
                        found.append(FoldRegion(kind: .brackets, lineStart: open.lineStart, hidden: NSRange(location: open.at, length: k + 1 - open.at),
                                                placeholder: placeholder, startLine: open.line, endLine: line))
                    }
                }
            }
            k += 1
        }
        return found
    }

    /// Block comments (`/* … */`, `<!-- … -->`, `(* … *)`) and triple-quoted strings over more than one line.
    static func comments(_ text: Units, tokens: [SyntaxToken]) -> [FoldRegion] {
        var found: [FoldRegion] = []
        let u = text.u
        for token in tokens where (token.kind == .comment || token.kind == .string) && token.length >= 6 && token.end <= u.count {
            let first = text.lines.line(containing: token.location)
            let last = text.lines.line(containing: token.end - 1)
            guard last > first else { continue }
            let head = String(utf16CodeUnits: Array(u[token.location..<token.location + 4]), count: 4)
            let tail = String(utf16CodeUnits: Array(u[token.end - 3..<token.end]), count: 3)
            let placeholder: String
            if token.kind == .comment {
                if head.hasPrefix("<!--"), tail == "-->" {
                    placeholder = "<!--…-->"
                } else if head.hasPrefix("/*"), tail.hasSuffix("*/") {
                    placeholder = head.hasPrefix("/**") ? "/**…*/" : "/*…*/"
                } else if head.hasPrefix("(*"), tail.hasSuffix("*)") {
                    placeholder = "(*…*)"
                } else {
                    continue
                }
            } else {
                // A docstring or a multi-line string literal: """ or ''' at both ends.
                guard let quote = ["\"\"\"", "'''"].first(where: { head.hasPrefix($0) && tail == $0 }) else { continue }
                placeholder = quote + "…" + quote
            }
            found.append(FoldRegion(kind: .comment, lineStart: text.start(first), hidden: token.range, placeholder: placeholder,
                                    startLine: first, endLine: last))
        }
        return found
    }

    // MARK: Indentation

    /// A line and the lines after it that are indented further, up to the last of them that is not blank (blank
    /// lines at the end belong to what follows, as VS Code has it for Python).
    static func indentation(_ text: Units) -> [FoldRegion] {
        var found: [FoldRegion] = []
        var stack: [(indent: Int, line: Int)] = []
        var lastText = -1
        for line in 0..<text.lineCount {
            guard let indent = text.indent(line) else { continue }
            while let top = stack.last, indent <= top.indent {
                stack.removeLast()
                if let region = text.linesRegion(.indentation, from: top.line, to: lastText) { found.append(region) }
            }
            stack.append((indent, line))
            lastText = line
        }
        while let top = stack.popLast() {
            if let region = text.linesRegion(.indentation, from: top.line, to: lastText) { found.append(region) }
        }
        return found
    }

    // MARK: Markdown

    /// Headings' sections and fenced code blocks, outside front matter. A section ends before the next heading of
    /// its level or higher, without the blank lines before it.
    static func markdown(_ text: Units) -> [FoldRegion] {
        var found: [FoldRegion] = []
        var headings: [(level: Int, line: Int)] = []
        var fence: (unit: UInt16, line: Int)?
        var first = 0
        let dashes: [UInt16] = Array("---".utf16)
        if text.lineCount > 1, text.contentEnd(0) - text.start(0) == 3, text.hasPrefix(dashes, at: 0, before: text.contentEnd(0)) {
            for line in 1..<text.lineCount where text.contentEnd(line) - text.start(line) == 3 && text.hasPrefix(dashes, at: text.start(line), before: text.contentEnd(line)) {
                first = line + 1
                break
            }
        }
        guard first < text.lineCount else { return [] }
        for line in first..<text.lineCount {
            guard let at = text.firstText(line), at - text.start(line) < 4 else { continue }
            let end = text.contentEnd(line)
            let unit = text.u[at]
            if unit == 0x60 || unit == 0x7E, text.hasPrefix([unit, unit, unit], at: at, before: end) {
                if let open = fence {
                    if open.unit == unit {
                        if let region = text.linesRegion(.fence, from: open.line, to: line) { found.append(region) }
                        fence = nil
                    }
                } else {
                    fence = (unit, line)
                }
                continue
            }
            guard fence == nil, unit == 0x23 else { continue }
            var hashes = 0
            while at + hashes < end, text.u[at + hashes] == 0x23 { hashes += 1 }
            guard (1...6).contains(hashes), at + hashes == end || text.u[at + hashes] == 32 || text.u[at + hashes] == 9 else { continue }
            headings.append((hashes, line))
        }
        for (index, heading) in headings.enumerated() {
            let next = headings[(index + 1)...].first { $0.level <= heading.level }
            var last = (next?.line ?? text.lineCount) - 1
            while last > heading.line, text.firstText(last) == nil { last -= 1 }
            if let region = text.linesRegion(.heading, from: heading.line, to: last) { found.append(region) }
        }
        return found
    }

    // MARK: Region markers

    static let commentLeads: [[UInt16]] = ["<!--", "//", "/*", "(*", "--", "#", ";", "'"].map { Array($0.utf16) }
    private static let startWords: [[UInt16]] = ["region", "<editor-fold"].map { Array($0.utf16) }
    private static let endWords: [[UInt16]] = ["endregion", "end region", "</editor-fold"].map { Array($0.utf16) }

    /// `// region Name` … `// endregion`, `#region` (C#, Python), `<!-- #region -->`, `/* #region */`, and
    /// JetBrains' `// <editor-fold desc="…">` … `// </editor-fold>`. They nest.
    static func markers(_ text: Units, leads: [[UInt16]] = commentLeads) -> [FoldRegion] {
        var found: [FoldRegion] = []
        var open: [Int] = []
        for line in 0..<text.lineCount {
            guard let at = text.firstText(line) else { continue }
            let end = text.contentEnd(line)
            guard let lead = leads.first(where: { text.hasPrefix($0, at: at, before: end) }) else { continue }
            var word = at + lead.count
            while word < end, text.u[word] == 32 || text.u[word] == 9 { word += 1 }
            if word < end, text.u[word] == 0x23 { word += 1 } // `//#region`, `# #region`
            switch markerWord(text, at: word, before: end) {
            case .start?: open.append(line)
            case .end?:
                if let start = open.popLast(), let region = text.linesRegion(.marker, from: start, to: line) { found.append(region) }
            case nil: break
            }
        }
        return found
    }

    private enum Marker { case start, end }

    /// The marker word at `at`, case-insensitively, not followed by a letter (`regional` is not one).
    private static func markerWord(_ text: Units, at: Int, before end: Int) -> Marker? {
        func matches(_ word: [UInt16]) -> Bool {
            guard at + word.count <= end else { return false }
            for k in 0..<word.count {
                var unit = text.u[at + k]
                if unit >= 0x41, unit <= 0x5A { unit += 0x20 }
                if unit != word[k] { return false }
            }
            guard at + word.count < end else { return true }
            let after = text.u[at + word.count]
            return !(after >= 0x61 && after <= 0x7A) && !(after >= 0x41 && after <= 0x5A) && !(after >= 0x30 && after <= 0x39)
        }
        if endWords.contains(where: matches) { return .end }
        if startWords.contains(where: matches) { return .start }
        return nil
    }

    // MARK: Putting them together

    /// One region per start line (the one reaching furthest; of two that end on the same line, the inner one, so
    /// `foo({` folds to `foo({…})`), sorted, with their levels, and no more than `maximum`.
    static func arranged(_ found: [FoldRegion]) -> [FoldRegion] {
        let sorted = found.filter { $0.endLine > $0.startLine && $0.hidden.length > 0 }.sorted {
            if $0.startLine != $1.startLine { return $0.startLine < $1.startLine }
            if $0.endLine != $1.endLine { return $0.endLine > $1.endLine }
            return $0.hidden.location > $1.hidden.location
        }
        var regions: [FoldRegion] = []
        regions.reserveCapacity(sorted.count)
        for region in sorted where regions.last?.startLine != region.startLine { regions.append(region) }
        regions.sort { $0.hidden.location < $1.hidden.location }
        var ends: [Int] = []
        for index in regions.indices {
            let hidden = regions[index].hidden
            while let last = ends.last, last <= hidden.location { ends.removeLast() }
            regions[index].level = ends.count + 1
            ends.append(NSMaxRange(hidden))
        }
        guard regions.count > maximum else { return regions }
        let kept = regions.indices.sorted { regions[$0].level != regions[$1].level ? regions[$0].level < regions[$1].level : $0 < $1 }.prefix(maximum)
        return kept.sorted().map { regions[$0] }
    }
}

// MARK: - Following edits

enum FoldEdit {
    /// `range` after an edit that put new text at `edited` (today's offsets), `delta` longer than what it replaced;
    /// nil when the edit touched the range: changed a character in it, or inserted inside it. Inserting just before
    /// or just after it leaves it whole.
    static func moved(_ range: NSRange, edited: NSRange, delta: Int) -> NSRange? {
        let replacedEnd = NSMaxRange(edited) - delta // where the replaced text ended, before the edit
        if NSMaxRange(range) <= edited.location { return range }
        if range.location >= replacedEnd { return NSRange(location: range.location + delta, length: range.length) }
        return nil
    }

    /// A point after the same edit: one inside the replaced text goes to the edit's start.
    static func moved(_ point: Int, edited: NSRange, delta: Int) -> Int {
        let replacedEnd = NSMaxRange(edited) - delta
        if point < edited.location { return point }
        if point >= replacedEnd { return point + delta }
        return edited.location
    }

    /// What became of `range`'s text after an edit that touched it: from where it starts now to where it ends now,
    /// taking in the new text.
    static func covering(_ range: NSRange, edited: NSRange, delta: Int) -> NSRange {
        let start = min(moved(range.location, edited: edited, delta: delta), edited.location)
        let end = max(moved(NSMaxRange(range), edited: edited, delta: delta), NSMaxRange(edited))
        return NSRange(location: start, length: max(0, end - start))
    }
}

// MARK: - Which regions are folded

/// The regions of the text shown and which of them are folded, kept in step with edits. Pure bookkeeping: the
/// editor hides what `outermost` says and draws each fold's placeholder; every change returns the text to lay out
/// again.
struct FoldState {
    /// Every region, sorted by where its hidden text starts.
    private(set) var regions: [FoldRegion] = []
    /// The folded regions, sorted the same way; one inside another stays folded inside it.
    private(set) var folded: [FoldRegion] = []
    /// What is hidden now: the folds inside no other fold, sorted, never overlapping.
    private(set) var outermost: [FoldRegion] = []

    init(regions: [FoldRegion] = [], folded: [FoldRegion] = []) {
        self.regions = regions
        self.folded = folded
        rebuild()
    }

    var isEmpty: Bool { folded.isEmpty }

    // MARK: Looking up

    /// The first of `outermost` that ends after `location`, by binary search.
    func firstOutermost(endingAfter location: Int) -> Int {
        var low = 0, high = outermost.count
        while low < high {
            let middle = (low + high) / 2
            if NSMaxRange(outermost[middle].hidden) <= location { low = middle + 1 } else { high = middle }
        }
        return low
    }

    /// The fold that hides `location`, a place between two characters: inside its hidden text, not at either end.
    func fold(hiding location: Int) -> FoldRegion? {
        let index = firstOutermost(endingAfter: location)
        guard index < outermost.count, outermost[index].hidden.location < location else { return nil }
        return outermost[index]
    }

    /// The fold whose hidden text holds the character at `index` (its first character included).
    func fold(holding index: Int) -> FoldRegion? {
        let found = firstOutermost(endingAfter: index)
        guard found < outermost.count, outermost[found].hidden.location <= index else { return nil }
        return outermost[found]
    }

    /// The region that starts on a line (`line` is the line's range): the one whose hidden text starts there.
    func region(on line: NSRange) -> FoldRegion? {
        var low = 0, high = regions.count
        while low < high {
            let middle = (low + high) / 2
            if regions[middle].hidden.location < line.location { low = middle + 1 } else { high = middle }
        }
        guard low < regions.count, regions[low].hidden.location < max(NSMaxRange(line), line.location + 1) else { return nil }
        return regions[low]
    }

    /// By binary search: Fold looks at every region, and a large file can have thousands of each.
    func isFolded(_ region: FoldRegion) -> Bool {
        var low = 0, high = folded.count
        while low < high {
            let middle = (low + high) / 2
            if folded[middle].hidden.location < region.hidden.location { low = middle + 1 } else { high = middle }
        }
        while low < folded.count, folded[low].hidden.location == region.hidden.location {
            if folded[low].hidden == region.hidden { return true }
            low += 1
        }
        return false
    }

    /// Fold (⌥⌘[): the innermost region around the caret that is open and in view, from the start of its first line
    /// to the end of its hidden text.
    func regionToFold(at caret: Int) -> FoldRegion? {
        regions.last { region in
            region.lineStart <= caret && caret <= NSMaxRange(region.hidden) && !isFolded(region) && fold(holding: region.hidden.location) == nil
        }
    }

    /// Unfold (⌥⌘]): the fold on the caret's line as shown, from the start of its first line to the end of its hidden text.
    func foldToUnfold(at caret: Int) -> FoldRegion? {
        outermost.last { $0.lineStart <= caret && caret <= NSMaxRange($0.hidden) }
    }

    // MARK: Folding and unfolding

    /// Folds a region; returns its text to lay out again, or nil when it was folded already.
    mutating func fold(_ region: FoldRegion) -> NSRange? {
        guard !isFolded(region) else { return nil }
        folded.append(region)
        rebuild()
        return region.hidden
    }

    /// Opens the fold with this hidden text.
    mutating func unfold(_ hidden: NSRange) -> NSRange? {
        guard let index = folded.firstIndex(where: { $0.hidden == hidden }) else { return nil }
        folded.remove(at: index)
        rebuild()
        return hidden
    }

    mutating func foldAll() -> [NSRange] { foldWhere { _ in true } }

    mutating func unfoldAll() -> [NSRange] {
        let opened = folded.map(\.hidden)
        folded = []
        rebuild()
        return opened
    }

    /// Fold Level n: regions at that level and deeper fold, the ones above it open, so the first n - 1 levels show.
    mutating func foldLevel(_ level: Int) -> [NSRange] {
        let opened = folded.filter { $0.level < level }.map(\.hidden)
        folded.removeAll { $0.level < level }
        return opened + foldWhere { $0.level >= level }
    }

    /// A tab's folds coming back after its text changed (Claude rewrote the file): for each fold, given as the line
    /// it started on and that line's text, the region whose first line reads the same, the nearest to that line, as
    /// lines above it may have come or gone. `header` gives a region's first line, trimmed.
    mutating func foldHeaders(_ wanted: [Int: String], header: (FoldRegion) -> String) -> [NSRange] {
        let texts = Set(wanted.values)
        var candidates: [String: [Int]] = [:]
        for (index, region) in regions.enumerated() {
            let text = header(region)
            if texts.contains(text) { candidates[text, default: []].append(index) }
        }
        var chosen = Set<Int>()
        for (line, text) in wanted.sorted(by: { $0.key < $1.key }) {
            let free = (candidates[text] ?? []).filter { !chosen.contains($0) }
            if let nearest = free.min(by: { abs(regions[$0].startLine - line) < abs(regions[$1].startLine - line) }) { chosen.insert(nearest) }
        }
        let hidden = Set(chosen.map { regions[$0].hidden })
        return foldWhere { hidden.contains($0.hidden) }
    }

    private mutating func foldWhere(_ wanted: (FoldRegion) -> Bool) -> [NSRange] {
        let already = Set(folded.map(\.hidden))
        let adding = regions.filter { wanted($0) && !already.contains($0.hidden) }
        guard !adding.isEmpty else { return [] }
        folded += adding
        rebuild()
        return adding.map(\.hidden)
    }

    /// Opens every fold that hides `location` (a jump landed there).
    mutating func reveal(_ location: Int) -> [NSRange] {
        let hiding = folded.filter { $0.hidden.location < location && location < NSMaxRange($0.hidden) }
        guard !hiding.isEmpty else { return [] }
        folded.removeAll { $0.hidden.location < location && location < NSMaxRange($0.hidden) }
        rebuild()
        return hiding.map(\.hidden)
    }

    // MARK: Following the text

    /// How a caret came to a place: by a jump (find, go to line, a declaration), by the arrow keys, or by the pointer.
    enum Landing: Equatable { case jump, key(forward: Bool), pointer }

    /// Where a caret that came to `location` stays: a jump into a fold opens it (`unfold`); the arrow keys step over
    /// the fold, to its far side; the pointer goes to its nearer side.
    func landing(_ location: Int, by landing: Landing) -> (location: Int, unfold: [NSRange]) {
        guard let fold = fold(hiding: location) else { return (location, []) }
        switch landing {
        case .jump:
            return (location, folded.filter { $0.hidden.location < location && location < NSMaxRange($0.hidden) }.map(\.hidden))
        case .key(let forward):
            return (forward ? NSMaxRange(fold.hidden) : fold.hidden.location, [])
        case .pointer:
            let start = fold.hidden.location, end = NSMaxRange(fold.hidden)
            return (location - start <= end - location ? start : end, [])
        }
    }

    /// After an edit (`edited` holds the new text, `delta` longer than the old): regions and folds after it move;
    /// a fold the edit touched opens (returned, as its text is now); a region it touched is dropped until the
    /// regions are found again, unless the edit was well inside it.
    /// Every keystroke comes here, with thousands of regions in a long file: they are moved in place, without copying
    /// them or sorting again (an edit keeps their order).
    mutating func edited(_ edited: NSRange, changeInLength delta: Int) -> [NSRange] {
        guard !regions.isEmpty || !folded.isEmpty else { return [] }
        var opened: [NSRange] = []
        let replacedEnd = NSMaxRange(edited) - delta
        let gone = -1 // the length that marks one to drop
        func move(_ list: inout [FoldRegion], grow: Bool) -> Bool {
            var dropped = false
            list.withUnsafeMutableBufferPointer { items in
                for k in items.indices {
                    let hidden = items[k].hidden
                    if NSMaxRange(hidden) <= edited.location { continue } // before the edit
                    if hidden.location >= replacedEnd {
                        items[k].hidden.location += delta
                    } else if grow, edited.location > hidden.location, replacedEnd < NSMaxRange(hidden) - 1 {
                        items[k].hidden.length += delta // typing inside a block: it is still a block
                    } else {
                        if !grow { opened.append(FoldEdit.covering(hidden, edited: edited, delta: delta)) }
                        items[k].hidden.length = gone
                        dropped = true
                        continue
                    }
                    items[k].lineStart = FoldEdit.moved(items[k].lineStart, edited: edited, delta: delta)
                }
            }
            if dropped { list.removeAll { $0.hidden.length == gone } }
            return dropped
        }
        _ = move(&regions, grow: true)
        if move(&folded, grow: false) {
            rebuild()
        } else {
            _ = move(&outermost, grow: false) // the same folds, moved the same way
        }
        return opened
    }

    /// New regions for the text as it is now. A fold whose region is still there stays folded (and takes the new
    /// region's lines and level); the others open, and are returned.
    mutating func replaceRegions(_ new: [FoldRegion]) -> [NSRange] {
        regions = new
        guard !folded.isEmpty else { return [] }
        var byRange: [NSRange: FoldRegion] = [:]
        for region in new { byRange[region.hidden] = region }
        var opened: [NSRange] = []
        folded = folded.compactMap { fold in
            if let region = byRange[fold.hidden] { return region }
            opened.append(fold.hidden)
            return nil
        }
        rebuild()
        return opened
    }

    private mutating func rebuild() {
        folded.sort { $0.hidden.location != $1.hidden.location ? $0.hidden.location < $1.hidden.location : $0.hidden.length > $1.hidden.length }
        var top: [FoldRegion] = []
        for fold in folded where top.last.map({ fold.hidden.location >= NSMaxRange($0.hidden) }) ?? true { top.append(fold) }
        outermost = top
    }
}
