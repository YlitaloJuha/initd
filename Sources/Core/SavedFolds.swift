import CryptoKit
import Foundation

/// A fold kept while its file is closed and between launches, as JetBrains IDEs keep them. When the text is the same
/// as when it was kept, `region` comes back as it was. When the file changed meanwhile (Claude, git, another editor),
/// the region is found again by its lines: its first line, the nearest line with text above it, and the first line
/// with text inside it (`FoldMemory.restore`).
///
/// JetBrains finds a kept fold by its element in the syntax tree and keeps offsets only while the file's date is
/// unchanged; VS Code keeps the line numbers and a checksum of the lines, and drops a fold whose lines moved. With no
/// syntax tree, three lines and where they were are the next best thing; a fold not found with confidence stays open
/// rather than folding the wrong thing.
struct SavedFold: Codable, Equatable {
    /// The region as it was, its lines counted again from its offsets when kept.
    var region: FoldRegion
    /// Its first line, the nearest line with text above that, and the first line with text inside it, each trimmed
    /// (`FoldMemory.Signature`); empty when there is none.
    var header: String
    var before: String
    var first: String
    /// Which of the regions with the same kind and these same three lines it was (0 for the first in the file), and
    /// how many there were: copies of a block are told apart by their order.
    var occurrence: Int
    var occurrences: Int

    var signature: FoldMemory.Signature { .init(kind: region.kind, header: header, before: before, first: first) }
}

/// One file's kept folds, with the text they were folded in as its length and fingerprint: the same text gets them
/// back exactly, at once.
struct SavedFolds: Codable, Equatable {
    var folds: [SavedFold]
    var length: Int
    var fingerprint: String
    /// When they were last kept: the files folded or opened longest ago are the first to go (`FoldBook`).
    var saved: Date
}

enum FoldMemory {
    /// The characters of each line kept: enough to tell lines apart, without keeping a minified file's.
    static let lineLimit = 120
    /// Folds kept per file. Fold All on a generated file folds thousands; past this the outermost are kept, and the
    /// rest are inside them, out of sight.
    static let foldLimit = 1_000
    /// How far a line with text is looked for above a region and inside it.
    static let scanLimit = 50
    /// How far from where it is expected a region may be found when only its first line and one of the other two
    /// still read the same, and other regions start with that line too. With all three it may be anywhere: lines may
    /// come or go above it.
    static let reach = 200

    /// The three lines that find a region again, and its kind (the same lines in another language fold differently).
    struct Signature: Hashable {
        var kind: FoldRegion.Kind
        var header: String
        var before: String
        var first: String
    }

    /// A text's lines, read once.
    struct Lines {
        let units: [UInt16]
        let index: LineIndex

        init(_ text: NSString) {
            units = Self.units(of: text)
            index = units.withUnsafeBufferPointer { LineIndex(utf16: $0) }
        }

        static func units(of text: NSString) -> [UInt16] {
            var units = [UInt16](repeating: 0, count: text.length)
            if !units.isEmpty { text.getCharacters(&units, range: NSRange(location: 0, length: text.length)) }
            return units
        }

        var count: Int { index.starts.count }

        func line(of offset: Int) -> Int { index.line(containing: offset) }

        /// A line without its line break and the spaces around it, at most `lineLimit` long.
        func trimmed(_ line: Int) -> String {
            guard line >= 0, line < count else { return "" }
            var start = index.starts[line]
            var end = line + 1 < count ? index.starts[line + 1] : units.count
            while end > start, Self.isSpace(units[end - 1]) { end -= 1 }
            while start < end, Self.isSpace(units[start]) { start += 1 }
            return String(decoding: units[start..<min(end, start + FoldMemory.lineLimit)], as: UTF16.self)
        }

        func hasText(_ line: Int) -> Bool {
            guard line >= 0, line < count else { return false }
            let end = line + 1 < count ? index.starts[line + 1] : units.count
            for k in index.starts[line]..<end where !Self.isSpace(units[k]) { return true }
            return false
        }

        /// A region's first line, trimmed.
        func header(of region: FoldRegion) -> String { trimmed(line(of: region.lineStart)) }

        private static func isSpace(_ unit: UInt16) -> Bool { unit == 32 || unit == 9 || unit == 10 || unit == 13 || unit == 11 || unit == 12 }
    }

    static func signature(of region: FoldRegion, in lines: Lines) -> Signature {
        let line = lines.line(of: region.lineStart)
        let last = lines.line(of: max(region.hidden.location, NSMaxRange(region.hidden) - 1))
        var before = "", first = ""
        if let above = stride(from: line - 1, through: max(0, line - scanLimit), by: -1).first(where: lines.hasText) { before = lines.trimmed(above) }
        if line < last, let inside = (line + 1...min(last, line + scanLimit)).first(where: lines.hasText) { first = lines.trimmed(inside) }
        return Signature(kind: region.kind, header: lines.trimmed(line), before: before, first: first)
    }

    /// The text's fingerprint: SHA-256 of its UTF-16, shortened. The same text gets its folds back as they were.
    static func fingerprint(_ text: NSString) -> String { fingerprint(Lines.units(of: text)) }

    static func fingerprint(_ units: [UInt16]) -> String {
        let digest = units.withUnsafeBytes { SHA256.hash(data: $0) }
        return digest.prefix(16).map { String(format: "%02x", $0) }.joined()
    }

    // MARK: Keeping

    /// The folds of `text` as kept: each folded region (all of them among `regions`, the regions of the same text)
    /// with its lines and which of its like it is. Nil when nothing is folded. Reads every region whose first line
    /// reads as a folded one's, so it runs off the main thread.
    static func save(folded: [FoldRegion], regions: [FoldRegion], in text: NSString, now: Date = Date()) -> SavedFolds? {
        let length = text.length
        var kept = folded.filter { $0.hidden.length > 0 && $0.lineStart <= $0.hidden.location && NSMaxRange($0.hidden) <= length }
        guard !kept.isEmpty else { return nil }
        if kept.count > foldLimit {
            let order = kept.indices.sorted { kept[$0].level != kept[$1].level ? kept[$0].level < kept[$1].level : $0 < $1 }
            kept = order.prefix(foldLimit).sorted().map { kept[$0] }
        }
        let lines = Lines(text)
        let headers = Set(kept.map { lines.header(of: $0) })
        // The regions like each folded one, in the file's order (`regions` are sorted by where they start).
        var like: [Signature: [NSRange]] = [:]
        for region in regions where NSMaxRange(region.hidden) <= length && headers.contains(lines.header(of: region)) {
            like[signature(of: region, in: lines), default: []].append(region.hidden)
        }
        let folds = kept.map { fold -> SavedFold in
            let signature = signature(of: fold, in: lines)
            let group = like[signature] ?? []
            var region = fold
            // Edits since the regions were found move offsets, not these.
            region.startLine = lines.line(of: fold.lineStart)
            region.endLine = lines.line(of: max(fold.hidden.location, NSMaxRange(fold.hidden) - 1))
            return SavedFold(region: region, header: signature.header, before: signature.before, first: signature.first,
                             occurrence: group.firstIndex(of: fold.hidden) ?? 0, occurrences: max(1, group.count))
        }
        return SavedFolds(folds: folds, length: length, fingerprint: fingerprint(lines.units), saved: now)
    }

    // MARK: Finding them again

    /// The regions (indices into `regions`, found in `text`) that kept folds are now, in a text that changed since
    /// they were kept. A region must be of the same kind and start with the same line, trimmed, and one of the other
    /// two lines must still read the same: a block with only its first line in common (`if ok {`) may be another
    /// block. Then:
    /// - The only region with all three lines, when it was the only one then too, is the fold wherever it went. These
    ///   sure ones say how far lines moved around them, which is where the others are expected.
    /// - Of copies with all three lines, as many now as then, the same in order (the second stays the second).
    /// - Otherwise, of the regions agreeing most, the only one starting with that line in the whole file wherever it
    ///   is, or else the one nearest to where it is expected: anywhere with all three lines, within `reach` with two.
    ///   Two equally near is a guess, and the fold stays open.
    static func restore(_ saved: [SavedFold], regions: [FoldRegion], in text: NSString) -> [Int] {
        guard !saved.isEmpty, !regions.isEmpty else { return [] }
        let lines = Lines(text)
        let length = text.length
        let headers = Set(saved.map(\.header))
        struct Key: Hashable { let kind: FoldRegion.Kind; let header: String }
        struct Candidate { let index: Int; let line: Int; let signature: Signature }
        var byKey: [Key: [Candidate]] = [:]
        var bySignature: [Signature: [Int]] = [:]
        var lineOf: [Int: Int] = [:]
        for (index, region) in regions.enumerated() where NSMaxRange(region.hidden) <= length && region.lineStart <= region.hidden.location {
            let header = lines.header(of: region)
            guard headers.contains(header) else { continue }
            let signature = signature(of: region, in: lines)
            let line = lines.line(of: region.lineStart)
            lineOf[index] = line
            byKey[Key(kind: region.kind, header: header), default: []].append(Candidate(index: index, line: line, signature: signature))
            bySignature[signature, default: []].append(index)
        }
        var chosen = [Int?](repeating: nil, count: saved.count)
        var taken = Set<Int>()
        var anchors: [(line: Int, shift: Int)] = []
        for (k, fold) in saved.enumerated() where fold.occurrences == 1 {
            guard let same = bySignature[fold.signature], same.count == 1, !taken.contains(same[0]), let line = lineOf[same[0]] else { continue }
            chosen[k] = same[0]
            taken.insert(same[0])
            anchors.append((fold.region.startLine, line - fold.region.startLine))
        }
        /// Where a fold is expected: moved as far as the sure fold nearest to it moved.
        func expected(_ fold: SavedFold) -> Int {
            let line = fold.region.startLine
            return line + (anchors.min { abs($0.line - line) < abs($1.line - line) }?.shift ?? 0)
        }
        for (k, fold) in saved.enumerated() where chosen[k] == nil {
            // Copies alike in all three lines, as many as then: the same one in order. Checked first, as Fold All on
            // a generated file keeps thousands of such copies.
            if let same = bySignature[fold.signature], same.count == fold.occurrences, fold.occurrence < same.count,
               !taken.contains(same[fold.occurrence]) {
                chosen[k] = same[fold.occurrence]
                taken.insert(same[fold.occurrence])
                continue
            }
            let all = byKey[Key(kind: fold.region.kind, header: fold.header)] ?? []
            let free = all.filter { !taken.contains($0.index) }
            func agreement(_ candidate: Candidate) -> Int {
                (candidate.signature.before == fold.before ? 1 : 0) + (candidate.signature.first == fold.first ? 1 : 0)
            }
            // None: gone, or its first line changed. One line alone is not enough.
            guard let best = free.map(agreement).max(), best > 0 else { continue }
            var pick: Int?
            if all.count == 1 {
                pick = free[0].index
            } else {
                let line = expected(fold)
                let likely = free.filter { agreement($0) == best }.sorted { abs($0.line - line) < abs($1.line - line) }
                let distance = abs(likely[0].line - line)
                let tied = likely.count > 1 && abs(likely[1].line - line) == distance
                if !tied, best == 2 || distance <= reach { pick = likely[0].index }
            }
            if let pick {
                chosen[k] = pick
                taken.insert(pick)
            }
        }
        return chosen.compactMap { $0 }.sorted()
    }
}

// MARK: - Where they are kept

/// The kept folds of the files folded lately, by path (the repo's folder and the file's path in it). Bounded: past
/// `fileLimit` files, those kept longest ago go.
struct FoldBook: Codable, Equatable {
    static let fileLimit = 300
    var files: [String: SavedFolds] = [:]

    /// Keeps a file's folds, or lets them go when none are folded. True when the book changed.
    @discardableResult
    mutating func set(_ path: String, _ folds: SavedFolds?, limit: Int = fileLimit) -> Bool {
        let new = folds.flatMap { $0.folds.isEmpty ? nil : $0 }
        guard files[path] != new else { return false }
        files[path] = new
        if files.count > limit {
            let oldest = files.sorted { $0.value.saved != $1.value.saved ? $0.value.saved < $1.value.saved : $0.key < $1.key }
            for (path, _) in oldest.prefix(files.count - limit) { files[path] = nil }
        }
        return true
    }
}

/// The book in one small JSON file in the app's own data folder: read once off the main thread, kept in memory, and
/// written a moment after a change. Folds are worked out (`FoldMemory.save`) on its queue too, so the main thread
/// only hands over a copy of the text.
final class FoldStore {
    let url: URL
    private let limit: Int
    private let writeDelay: TimeInterval
    private let queue = DispatchQueue(label: "initd.folds", qos: .userInitiated)
    private let lock = NSLock()
    // Under `lock`.
    private var book = FoldBook()
    private var loaded = false
    /// Files whose folds are being worked out: asking for them waits until they are.
    private var working: [String: Int] = [:]
    // On `queue`.
    private var unwritten = false
    private var writeQueued = false

    init(url: URL, limit: Int = FoldBook.fileLimit, writeDelay: TimeInterval = 0.3) {
        self.url = url
        self.limit = limit
        self.writeDelay = writeDelay
        queue.async { self.load() }
    }

    /// A file's kept folds. Waits only while the book is first read, or while that file's are being worked out.
    func folds(for path: String) -> SavedFolds? {
        if !locked({ loaded && working[path] == nil }) { queue.sync {} }
        return locked { book.files[path] }
    }

    /// How many files have folds kept.
    var fileCount: Int {
        if !locked({ loaded }) { queue.sync {} }
        return locked { book.files.count }
    }

    /// Keeps a file's folds, worked out by `make` on the store's queue (nil lets them go).
    func update(_ path: String, _ make: @escaping () -> SavedFolds?) {
        locked { working[path, default: 0] += 1 }
        queue.async {
            let folds = make()
            let changed = self.locked { () -> Bool in
                self.working[path] = (self.working[path] ?? 1) > 1 ? self.working[path]! - 1 : nil
                return self.book.set(path, folds, limit: self.limit)
            }
            if changed { self.scheduleWrite() }
        }
    }

    /// Writes what is waiting now: the app is quitting.
    func flush() {
        queue.sync { write() }
    }

    private func load() {
        let read = (try? Data(contentsOf: url)).flatMap { try? Self.decoder.decode(FoldBook.self, from: $0) }
        locked {
            if let read { book = read }
            loaded = true
        }
    }

    private func scheduleWrite() {
        unwritten = true
        guard !writeQueued else { return }
        writeQueued = true
        queue.asyncAfter(deadline: .now() + writeDelay) {
            self.writeQueued = false
            self.write()
        }
    }

    private func write() {
        guard unwritten else { return }
        unwritten = false
        let book = locked { self.book }
        guard let data = try? Self.encoder.encode(book) else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: url, options: .atomic)
    }

    private func locked<T>(_ body: () -> T) -> T {
        lock.lock()
        defer { lock.unlock() }
        return body()
    }

    private static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        return encoder
    }()

    private static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }()
}
