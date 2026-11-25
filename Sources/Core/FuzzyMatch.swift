import Foundation

/// The fuzzy matching behind ⌘K. A match has a tier and a score: the tier says what kind of match it is and always
/// decides first, the score orders matches inside a tier. Tiers, best first:
///
///   exact       the name is the query, with or without its extension     `cart` → cart.ts, Cart.tsx
///   prefix      the name starts with the query                           `chat` → ChatViewController.swift
///   wordStarts  every letter starts a word or follows the letter before  `mwc` → MainWindowController.swift
///   substring   the query appears in one piece inside a word             `hat` → chat.md
///   scattered   the letters appear in order, anywhere in the name        `cvr` → ChatViewController
///   path        (files only) the letters appear in the folders, not the name
///
/// Words start after `/ _ - .` and other punctuation, at a lower-to-upper case change (camelCase), and where digits
/// begin or end. A space in the query matches any punctuation, or nothing: `main window` finds MainWindowController.
/// Matching ignores ASCII case. A query with a capital letter in it cares a little ("smart case"): each letter typed
/// in the same case scores one point more, so `Cart` puts Cart.tsx before cart.ts.
/// Everything works on UTF-8 bytes, so a hundred thousand paths can be scored per keystroke.
enum FuzzyMatch {
    enum Tier: Int, Comparable, CustomStringConvertible {
        case path = 1, scattered, substring, wordStarts, prefix, exact

        static func < (a: Tier, b: Tier) -> Bool { a.rawValue < b.rawValue }

        var description: String {
            switch self {
            case .path: return "path"
            case .scattered: return "scattered"
            case .substring: return "substring"
            case .wordStarts: return "wordStarts"
            case .prefix: return "prefix"
            case .exact: return "exact"
            }
        }
    }

    struct Match: Equatable {
        var tier: Tier
        var score: Int
        /// UTF-8 offsets of the matched characters in the target, ascending. Empty when positions were not asked for.
        var positions: [Int]
    }

    /// A query prepared once for matching against many targets.
    struct Pattern {
        /// The query, ASCII-lowercased, trimmed, runs of spaces collapsed to one.
        let folded: [UInt8]
        /// The same, as typed (for the exact-case point).
        let raw: [UInt8]
        /// Without spaces: what the scattered and word-start alignments use.
        let compact: [UInt8]
        let compactRaw: [UInt8]
        /// The words, for the fallback that finds them in any order.
        let words: [(folded: [UInt8], raw: [UInt8])]
        /// A slash means the query is about the path, not only the name.
        let hasSlash: Bool
        /// The query has a capital letter, so letters typed in the same case score a point more.
        let caseMatters: Bool

        var isEmpty: Bool { folded.isEmpty }

        init(_ text: String) {
            let words = text.split(whereSeparator: { $0 == " " || $0 == "\t" }).map { Array($0.utf8) }
            let raw = Array(words.joined(separator: [32]))
            self.raw = raw
            folded = raw.map(FuzzyMatch.fold)
            compactRaw = raw.filter { $0 != 32 }
            compact = compactRaw.map(FuzzyMatch.fold)
            self.words = words.map { (folded: $0.map(FuzzyMatch.fold), raw: $0) }
            hasSlash = raw.contains(47)
            caseMatters = raw.contains(where: FuzzyMatch.isUpper)
        }
    }

    // MARK: Bytes

    @inline(__always) static func fold(_ b: UInt8) -> UInt8 { b &- 65 < 26 ? b | 0x20 : b }
    @inline(__always) static func isUpper(_ b: UInt8) -> Bool { b &- 65 < 26 }
    @inline(__always) static func isLower(_ b: UInt8) -> Bool { b &- 97 < 26 }
    @inline(__always) static func isDigit(_ b: UInt8) -> Bool { b &- 48 < 10 }
    /// Letters, digits and every non-ASCII byte (letters in other scripts) are word characters; the rest is punctuation.
    @inline(__always) static func isWord(_ b: UInt8) -> Bool { isLower(b) || isUpper(b) || isDigit(b) || b >= 128 }

    /// A space in the query stands for any punctuation; anything else must be the same letter, ignoring ASCII case.
    @inline(__always) static func same(_ q: UInt8, _ t: UInt8) -> Bool {
        q == 32 ? !isWord(t) : fold(t) == q
    }

    /// Points for starting a word at `i`: the start of the text, after punctuation, a camelCase hump, a digit run.
    @inline(__always) static func wordStartBonus(_ t: UnsafeBufferPointer<UInt8>, _ i: Int) -> Int {
        let c = t[i]
        guard isWord(c) else { return 0 }
        if i == 0 { return Score.textStart }
        let p = t[i - 1]
        if !isWord(p) { return Score.afterPunctuation }
        if isUpper(c) && isLower(p) { return Score.hump }
        if isUpper(c) && isUpper(p) && i + 1 < t.count && isLower(t[i + 1]) { return Score.hump } // the P in HTMLParser
        if isDigit(c) != isDigit(p) { return Score.hump }
        return 0
    }

    /// The scoring constants. Changing one changes orderings inside a tier; the tests pin the ones that matter.
    enum Score {
        static let letter = 16
        static let exactCase = 1
        static let textStart = 12
        static let afterPunctuation = 10
        static let hump = 9
        static let consecutive = 8
        /// A gap of n skipped characters costs n + 2.
        static let gapOpen = 2
        /// Characters skipped before the first match cost one each, up to this many.
        static let leadingCap = 8
        /// In a title, scattered letters must fall within this many characters per letter typed.
        static let scatterSpan = 3
    }

    // MARK: One-off matching

    /// Matches a title such as a command, repo or branch name. `stem`: the UTF-8 length of the part that also counts as
    /// the whole name for an exact match (a file name without its extension).
    static func match(_ pattern: Pattern, _ target: String, stem: Int? = nil, positions: Bool = true) -> Match? {
        let matcher = Matcher(pattern)
        var target = target
        return target.withUTF8 { matcher.match($0, stem: stem, positions: positions) }
    }

    /// Matches a file by its path relative to the repo: the name first, then the folders. Positions are offsets in the path.
    static func matchFile(_ pattern: Pattern, path: String, positions: Bool = true) -> Match? {
        let matcher = Matcher(pattern)
        var path = path
        return path.withUTF8 { matcher.matchFile($0, nameStart: nameStart(of: $0), positions: positions) }
    }

    static func nameStart(of path: UnsafeBufferPointer<UInt8>) -> Int {
        var i = path.count
        while i > 0 { if path[i - 1] == 47 { return i }; i -= 1 }
        return 0
    }

    /// The length of a file name without its extension, or nil when it has none (`.gitignore` has none).
    static func stemLength(of name: UnsafeBufferPointer<UInt8>) -> Int? {
        var i = name.count - 1
        while i > 0 { if name[i] == 46 { return i }; i -= 1 }
        return nil
    }

    // MARK: The matcher

    /// Matches one pattern against many targets, reusing its buffers. Not thread-safe: one per search.
    final class Matcher {
        let pattern: Pattern
        private var previous: [Int] = []
        private var current: [Int] = []
        /// For each (letter, position): where the letter before it matched. Only filled when positions are wanted.
        private var from: [Int32] = []
        private static let none = Int.min / 4

        /// For "folder words, then a name": a matcher for the last word, and the other words run together.
        private lazy var lastWord: Matcher? = pattern.words.count > 1 ? Matcher(Pattern(String(decoding: pattern.words.last!.raw, as: UTF8.self))) : nil
        private lazy var leadingWords: (folded: [UInt8], raw: [UInt8]) = {
            let leading = pattern.words.dropLast()
            return (Array(leading.map(\.folded).joined()), Array(leading.map(\.raw).joined()))
        }()

        init(_ pattern: Pattern) {
            self.pattern = pattern
        }

        /// A title: see `FuzzyMatch.match`. Scattered letters count only when they sit close together: across a whole
        /// sentence (a pull request title) they are a coincidence, not a match.
        func match(_ t: UnsafeBufferPointer<UInt8>, stem: Int?, positions: Bool) -> Match? {
            guard !pattern.isEmpty, hasEveryWord(t) else { return nil }
            if var found = tiered(t, stem: stem, positions: true, atLeast: .scattered) {
                if found.tier == .scattered, let first = found.positions.first, let last = found.positions.last,
                   last - first + 1 > pattern.compact.count * Score.scatterSpan {
                    return nil
                }
                if !positions { found.positions = [] }
                return found
            }
            return anyOrder(t, positions: positions).map { Match(tier: .scattered, score: $0.score, positions: $0.positions) }
        }

        /// A file path: the name decides the tier when it matches; otherwise the folders may, at the `path` tier.
        /// A query with a slash is matched against the whole path, tiers and all. `atLeast`: matches below this tier
        /// are not wanted (a search whose best twenty are already better), so they are not worked out.
        func matchFile(_ path: UnsafeBufferPointer<UInt8>, nameStart: Int, positions: Bool, atLeast: Tier = .path) -> Match? {
            guard !pattern.isEmpty else { return nil }
            // Cheap rejection first: most paths of a big repo do not contain the letters at all.
            guard hasEveryWord(path) else { return nil }
            if pattern.hasSlash {
                return tiered(path, stem: nil, positions: positions, atLeast: atLeast)
            }
            let name = UnsafeBufferPointer(rebasing: path[nameStart...])
            let shift = { (m: Match) in Match(tier: m.tier, score: m.score, positions: m.positions.map { $0 + nameStart }) }
            let stem = FuzzyMatch.stemLength(of: name)
            if let found = tiered(name, stem: stem, positions: positions, atLeast: atLeast) { return shift(found) }
            // "src cart": the last word names the file, the words before it are in its folders. Ranked by the name.
            if let last = lastWord, nameStart > 0 {
                let folders = UnsafeBufferPointer(rebasing: path[..<nameStart])
                if contains(leadingWords.folded, in: folders), let found = last.tiered(name, stem: stem, positions: positions, atLeast: atLeast) {
                    var match = shift(found)
                    if positions, let lead = align(folders, letters: leadingWords.folded, raw: leadingWords.raw, wordStarts: false, positions: true) {
                        match.positions = lead.positions + match.positions
                    }
                    return match
                }
            }
            guard atLeast <= .scattered else { return nil }
            if hasEveryWord(name), let words = anyOrder(name, positions: positions) {
                return shift(Match(tier: .scattered, score: words.score, positions: words.positions))
            }
            guard atLeast <= .path else { return nil }
            if contains(pattern.compact, in: path), let whole = align(path, wordStarts: false, positions: positions) {
                return Match(tier: .path, score: whole.score, positions: whole.positions)
            }
            return anyOrder(path, positions: positions).map { Match(tier: .path, score: $0.score, positions: $0.positions) }
        }

        // MARK: Tiers

        private func tiered(_ t: UnsafeBufferPointer<UInt8>, stem: Int?, positions: Bool, atLeast: Tier) -> Match? {
            let q = pattern.folded
            guard contains(pattern.compact, in: t) else { return nil }
            if equal(q, t, length: t.count) || (stem.map { equal(q, t, length: $0) } ?? false) {
                let at = Array(0..<q.count)
                return Match(tier: .exact, score: score(of: at, in: t), positions: positions ? at : [])
            }
            if startsWith(q, t) {
                let at = Array(0..<q.count)
                return Match(tier: .prefix, score: score(of: at, in: t), positions: positions ? at : [])
            }
            guard atLeast <= .wordStarts else { return nil }
            if let best = align(t, wordStarts: true, positions: positions) {
                return Match(tier: .wordStarts, score: best.score, positions: best.positions)
            }
            guard atLeast <= .substring else { return nil }
            if let start = firstOccurrence(q, in: t) {
                let at = Array(start..<start + q.count)
                return Match(tier: .substring, score: score(of: at, in: t), positions: positions ? at : [])
            }
            guard atLeast <= .scattered else { return nil }
            if let best = align(t, wordStarts: false, positions: positions) {
                return Match(tier: .scattered, score: best.score, positions: best.positions)
            }
            return nil
        }

        /// Every word of the query appears, letters in order, somewhere in `t`: needed for any kind of match.
        private func hasEveryWord(_ t: UnsafeBufferPointer<UInt8>) -> Bool {
            for word in pattern.words where !contains(word.folded, in: t) { return false }
            return true
        }

        /// The words of a query in any order ("cart test" finds test_cart.py). Each word is aligned on its own.
        private func anyOrder(_ t: UnsafeBufferPointer<UInt8>, positions: Bool) -> (score: Int, positions: [Int])? {
            guard pattern.words.count > 1 else { return nil }
            var total = 0
            var all: Set<Int> = []
            for word in pattern.words {
                guard let found = align(t, letters: word.folded, raw: word.raw, wordStarts: false, positions: positions) else { return nil }
                total += found.score
                all.formUnion(found.positions)
            }
            return (total, all.sorted())
        }

        // MARK: Pieces

        /// True when `q` appears in order in `t` (spaces in `q` are not expected here).
        private func contains(_ q: [UInt8], in t: UnsafeBufferPointer<UInt8>) -> Bool {
            var k = 0
            let m = q.count
            if m == 0 { return true }
            for b in t where FuzzyMatch.fold(b) == q[k] {
                k += 1
                if k == m { return true }
            }
            return false
        }

        /// True when the first `length` bytes of `t` are exactly the query.
        private func equal(_ q: [UInt8], _ t: UnsafeBufferPointer<UInt8>, length: Int) -> Bool {
            guard length == q.count, length <= t.count else { return false }
            return startsWith(q, t)
        }

        private func startsWith(_ q: [UInt8], _ t: UnsafeBufferPointer<UInt8>) -> Bool {
            guard q.count <= t.count else { return false }
            for i in 0..<q.count where !FuzzyMatch.same(q[i], t[i]) { return false }
            return true
        }

        private func firstOccurrence(_ q: [UInt8], in t: UnsafeBufferPointer<UInt8>) -> Int? {
            let m = q.count, n = t.count
            guard m <= n else { return nil }
            var start = 0
            while start + m <= n {
                var i = 0
                while i < m && FuzzyMatch.same(q[i], t[start + i]) { i += 1 }
                if i == m { return start }
                start += 1
            }
            return nil
        }

        /// The score of a given set of matched positions, by the same rules the alignment maximises.
        private func score(of at: [Int], in t: UnsafeBufferPointer<UInt8>) -> Int {
            var total = 0
            let raw = pattern.raw
            for (k, i) in at.enumerated() {
                total += Score.letter + FuzzyMatch.wordStartBonus(t, i) + (pattern.caseMatters && raw[k] == t[i] ? Score.exactCase : 0)
                if k == 0 {
                    total -= min(i, Score.leadingCap)
                } else if i == at[k - 1] + 1 {
                    total += Score.consecutive
                } else {
                    total -= i - at[k - 1] - 1 + Score.gapOpen
                }
            }
            return total
        }

        private func align(_ t: UnsafeBufferPointer<UInt8>, wordStarts: Bool, positions: Bool) -> (score: Int, positions: [Int])? {
            align(t, letters: pattern.compact, raw: pattern.compactRaw, wordStarts: wordStarts, positions: positions)
        }

        /// The best-scoring way to find `letters` in order in `t`: dynamic programming over (letter, position).
        /// With `wordStarts`, a letter may only sit at a word start or directly after the letter before it.
        private func align(_ t: UnsafeBufferPointer<UInt8>, letters q: [UInt8], raw: [UInt8], wordStarts: Bool, positions: Bool) -> (score: Int, positions: [Int])? {
            let m = q.count, n = t.count
            guard m > 0, m <= n else { return nil }
            let none = Self.none
            let caseMatters = pattern.caseMatters
            if previous.count < n {
                previous = Array(repeating: none, count: n)
                current = Array(repeating: none, count: n)
            }
            if positions, from.count < m * n { from = Array(repeating: -1, count: m * n) }

            for k in 0..<m {
                let letter = q[k]
                let lowest = k, highest = n - (m - k) // room for the letters still to come
                // The best "previous letter at j, then a gap" seen so far, kept as score + j so the gap cost is one subtraction.
                var run = none
                var runFrom = -1
                for i in 0..<n {
                    if k > 0, i >= 2 {
                        let j = i - 2
                        let candidate = previous[j]
                        if candidate > none, candidate + j > run { run = candidate + j; runFrom = j }
                    }
                    current[i] = none
                    guard i >= lowest, i <= highest, FuzzyMatch.fold(t[i]) == letter else { continue }
                    let bonus = FuzzyMatch.wordStartBonus(t, i)
                    let own = Score.letter + bonus + (caseMatters && raw[k] == t[i] ? Score.exactCase : 0)
                    if k == 0 {
                        if wordStarts && bonus == 0 { continue }
                        current[i] = own - min(i, Score.leadingCap)
                        if positions { from[i] = -1 }
                        continue
                    }
                    var best = none
                    var source = -1
                    if previous[i - 1] > none {
                        best = previous[i - 1] + Score.consecutive
                        source = i - 1
                    }
                    if !(wordStarts && bonus == 0), run > none {
                        let gapped = run - i - Score.gapOpen + 1 // previous[j] - (i - j - 1) - gapOpen
                        if gapped > best { best = gapped; source = runFrom }
                    }
                    guard best > none else { continue }
                    current[i] = own + best
                    if positions { from[k * n + i] = Int32(source) }
                }
                swap(&previous, &current)
            }
            var bestScore = none
            var end = -1
            for i in 0..<n where previous[i] > bestScore {
                bestScore = previous[i]
                end = i
            }
            guard end >= 0 else { return nil }
            guard positions else { return (bestScore, []) }
            var at = [Int](repeating: 0, count: m)
            var i = end
            for k in stride(from: m - 1, through: 0, by: -1) {
                at[k] = i
                i = Int(from[k * n + i])
            }
            return (bestScore, at)
        }
    }
}
