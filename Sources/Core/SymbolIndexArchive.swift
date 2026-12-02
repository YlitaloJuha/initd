import CryptoKit
import Foundation

/// The symbol index as saved between launches, so a big repo can be navigated at once instead of after reading every
/// file again (20 to 30 s for 50,000 files). A saved index is only a starting point: the first refresh checks every
/// file's size and date against the disk, as any refresh does, so a file changed while the app was closed is read
/// again, a new one read and a deleted one dropped. One that cannot be trusted (another format, another scanner,
/// another folder, damaged) is ignored and the index is built from nothing, as on a first launch.
///
/// Our own format, read and written in one pass. Measured on 50,000 files (40,000 of code, 1.35 million symbols): 22 MB,
/// 0.3 s to write, 0.05 s to decode (0.27 s with the index's lookup tables); JSON through Codable was 112 MB and 1.6 to
/// 2.4 s each way, a binary property list 63 MB and 2.8 to 4.4 s. LZFSE would halve the file but take 2.2 s more to
/// write, so it is not compressed. `indexbench` measures it on any folder.
///
///     "ISYM", format (4 bytes, little-endian)
///     the scanner's key, the repo's folder, its skipped folders (one a line), saved at (8 bytes)
///     the languages and kinds by name, so reordering an enum never misreads a file
///     names: every symbol name and container once
///     files: path, language, size, date (8 bytes, exact), symbols: name, kind, line, column, container (0: none)
///     the first 8 bytes of the SHA-256 of everything before
///
/// Numbers are LEB128 varints and text is a varint length and UTF-8.
enum SymbolIndexArchive {
    /// Raise it whenever the layout above changes: a file in another format is ignored, never misread.
    static let format: UInt32 = 1
    static let magic = Array("ISYM".utf8)
    static let checksumLength = 8

    /// Why a saved index was not used.
    enum Rejection: String, Error, Equatable, Sendable {
        case missing = "none saved"
        case format = "saved in another format"
        case scanner = "saved by another scanner"
        case otherFolder = "saved for another folder"
        case damaged = "damaged"
    }

    // MARK: The scanner's key

    /// What the scanner is: its version, its limits and what it finds in a sample of every language. A saved index
    /// from another scanner is thrown away, even when raising `CodeSymbols.version` was forgotten, as long as the
    /// change shows in the samples.
    static let scannerKey = makeScannerKey(version: CodeSymbols.version) { CodeSymbols.symbols(in: $0, fileName: $1) }

    static func makeScannerKey(version: Int, scan: (_ text: String, _ fileName: String) -> [CodeSymbol]) -> String {
        var text = "\(version) \(CodeSymbols.sizeLimit) \(CodeSymbols.lineLimit)\n"
        for (fileName, sample) in samples {
            for symbol in scan(sample, fileName) {
                text += "\(fileName) \(symbol.name) \(symbol.kind.rawValue) \(symbol.line) \(symbol.column) \(symbol.container ?? "-")\n"
            }
        }
        return "\(version)-" + hex(SHA256.hash(data: Data(text.utf8)).prefix(8))
    }

    /// A little of every language the index reads, with the declarations and the traps (comments, strings, locals)
    /// each scanner knows.
    static let samples: [(fileName: String, text: String)] = [
        ("a.swift", """
        import Foundation
        public struct Cart: Equatable {
            var items: [Int] = []
            static let rate = 0.24
            enum State { case open, closed(Int) }
            init(items: [Int]) { self.items = items }
            func total() -> Int {
                let local = 1
                return local
            }
        }
        extension Cart { var count: Int { items.count } }
        protocol Priced { var price: Double { get } }
        typealias Money = Double
        /* func commented() {} */
        let banner = \"\"\"
        func inString() {}
        \"\"\"
        """),
        ("a.ts", """
        export interface Line { price: number }
        export class Cart extends Base implements Priced {
          private items: Line[] = [];
          static readonly rate = 0.24;
          constructor(public owner: string) { super(); }
          get count(): number { return this.items.length; }
          async total(): Promise<number> { const local = 1; return local; }
        }
        export type Money = number;
        export enum State { Open, Closed }
        export const lineTotal = (a: number) => a;
        export default function checkout() {}
        namespace Shop { export function open() {} }
        // function commented() {}
        const banner = `function inString() {}`;
        """),
        ("a.py", """
        import os
        RATE = 0.24
        class Cart(Base):
            items = []
            def total(self):
                local = 1
                return local
            @property
            def count(self):
                return 0
        async def checkout():
            pass
        def line_total(a):
            \"\"\"def in_docstring(): pass\"\"\"
            return a
        """),
        ("a.go", """
        package shop
        type Cart struct {
        \tItems []Line
        }
        type (
        \tMoney float64
        )
        const Rate = 0.24
        var (
        \tbanner = "func inString() {}"
        )
        func (c *Cart) Total() float64 { local := 1; return local }
        func LineTotal(a int) int { return a }
        """),
        ("a.rs", """
        pub struct Cart { pub items: Vec<Line> }
        pub enum State { Open, Closed(i32) }
        pub trait Priced { fn price(&self) -> f64; }
        impl Cart {
            pub fn total(&self) -> f64 { let local = 1.0; local }
        }
        mod shop { pub fn open() {} }
        const RATE: f64 = 0.24;
        macro_rules! cart { () => {} }
        pub type Money = f64;
        """),
        ("a.rb", "module Shop\n  class Cart < Base\n    def total\n      0\n    end\n    def self.open; end\n  end\nend\n"),
        ("a.java", "package shop;\npublic class Cart extends Base {\n    private int count;\n    public double total() { return 0; }\n    interface Priced {}\n}\n"),
        ("a.c", "#include <stdio.h>\n#define RATE 0.24\nstruct cart {\n    int count;\n};\ntypedef struct money {\n    double value;\n} money;\nstatic double line_total(int a) { return a; }\n"),
        ("a.sh", "#!/bin/sh\nbuild() {\n  echo build\n}\nfunction deploy {\n  echo deploy\n}\n"),
        ("Makefile", "all: build\nbuild:\n\tswift build\n.PHONY: all\n"),
    ]

    // MARK: Writing

    /// What a repo's index is saved under besides its folder: the skipped folders, one a line, in order.
    static func skippingText(_ skipping: Set<String>) -> String { skipping.sorted().joined(separator: "\n") }

    static func folderText(_ root: URL) -> String { root.standardizedFileURL.path }

    static func encode(_ index: SymbolIndex, skipping: Set<String>, scanner: String = scannerKey, savedAt: Date = Date()) -> Data {
        var out = Writer()
        out.bytes.reserveCapacity(index.files.count * 64 + index.symbolCount * 6 + 4096)
        out.append(magic)
        out.u32(format)
        out.string(scanner)
        out.string(folderText(index.root))
        out.string(skippingText(skipping))
        out.u64(savedAt.timeIntervalSince1970.bitPattern)

        let languages = CodeLanguage.allCases, kinds = CodeSymbol.Kind.allCases
        out.varint(languages.count)
        for language in languages { out.string(language.rawValue) }
        out.varint(kinds.count)
        for kind in kinds { out.string(kind.rawValue) }
        var languageNumber: [CodeLanguage: UInt8] = [:], kindNumber: [CodeSymbol.Kind: UInt8] = [:]
        for (n, language) in languages.enumerated() { languageNumber[language] = UInt8(n) }
        for (n, kind) in kinds.enumerated() { kindNumber[kind] = UInt8(n) }

        // Every name once: a symbol says which by number.
        var numbers: [String: Int] = [:]
        var names: [String] = []
        func number(_ name: String) -> Int {
            if let known = numbers[name] { return known }
            numbers[name] = names.count
            names.append(name)
            return names.count - 1
        }
        var symbolNames: [Int] = []
        symbolNames.reserveCapacity(index.symbolCount * 2)
        for file in index.files {
            for symbol in file.symbols {
                symbolNames.append(number(symbol.name))
                symbolNames.append(symbol.container.map { number($0) + 1 } ?? 0)
            }
        }
        out.varint(names.count)
        for name in names { out.string(name) }

        out.varint(index.files.count)
        var next = 0
        for file in index.files {
            out.string(file.path)
            out.byte(languageNumber[file.language] ?? 0)
            out.varint(file.size)
            out.u64(file.modified.bitPattern)
            out.varint(file.symbols.count)
            for symbol in file.symbols {
                out.varint(symbolNames[next])
                out.byte(kindNumber[symbol.kind] ?? 0)
                out.varint(symbol.line)
                out.varint(symbol.column)
                out.varint(symbolNames[next + 1])
                next += 2
            }
        }
        let digest = out.bytes.withUnsafeBufferPointer { SHA256.hash(data: UnsafeRawBufferPointer($0)) }
        out.append(Array(digest.prefix(checksumLength)))
        return Data(out.bytes)
    }

    // MARK: Reading

    /// The files of a saved index, if it was saved for this folder and skipped folders, by this scanner, in this
    /// format, and is whole. Never traps on bad bytes: every read is checked, and the checksum catches damage first.
    static func decode(_ data: Data, root: URL, skipping: Set<String>, scanner: String = scannerKey) throws -> (files: [SymbolIndex.File], savedAt: Date) {
        try data.withUnsafeBytes { raw -> ([SymbolIndex.File], Date) in
            let bytes = raw.bindMemory(to: UInt8.self)
            guard let base = bytes.baseAddress, bytes.count >= magic.count + 4 + checksumLength,
                  bytes.prefix(magic.count).elementsEqual(magic) else { throw Rejection.damaged }
            var input = Reader(base: base, end: bytes.count - checksumLength, at: magic.count)
            guard try input.u32() == format else { throw Rejection.format }
            let body = UnsafeRawBufferPointer(start: base, count: bytes.count - checksumLength)
            guard SHA256.hash(data: body).prefix(checksumLength).elementsEqual(bytes.suffix(checksumLength)) else { throw Rejection.damaged }

            guard try input.string() == scanner else { throw Rejection.scanner }
            guard try input.string() == folderText(root), try input.string() == skippingText(skipping) else { throw Rejection.otherFolder }
            let savedAt = Date(timeIntervalSince1970: Double(bitPattern: try input.u64()))

            var languages: [CodeLanguage] = []
            for _ in 0..<(try input.count(atLeast: 1)) {
                guard let language = CodeLanguage(rawValue: try input.string()) else { throw Rejection.scanner }
                languages.append(language)
            }
            var kinds: [CodeSymbol.Kind] = []
            for _ in 0..<(try input.count(atLeast: 1)) {
                guard let kind = CodeSymbol.Kind(rawValue: try input.string()) else { throw Rejection.scanner }
                kinds.append(kind)
            }
            let nameCount = try input.count(atLeast: 1)
            var names: [String] = []
            names.reserveCapacity(nameCount)
            for _ in 0..<nameCount { names.append(try input.string()) }

            let fileCount = try input.count(atLeast: 12)
            var files: [SymbolIndex.File] = []
            files.reserveCapacity(fileCount)
            for _ in 0..<fileCount {
                let path = try input.string()
                let language = try input.byte()
                guard Int(language) < languages.count else { throw Rejection.damaged }
                let size = try input.varint()
                let modified = Double(bitPattern: try input.u64())
                let symbolCount = try input.count(atLeast: 5)
                var symbols: [CodeSymbol] = []
                symbols.reserveCapacity(symbolCount)
                for _ in 0..<symbolCount {
                    let name = try input.varint(), kind = try input.byte(), line = try input.varint(), column = try input.varint()
                    let container = try input.varint()
                    guard name >= 0, name < names.count, Int(kind) < kinds.count, container >= 0, container <= names.count else { throw Rejection.damaged }
                    symbols.append(CodeSymbol(name: names[name], kind: kinds[Int(kind)], line: line, column: column,
                                              container: container == 0 ? nil : names[container - 1]))
                }
                files.append(SymbolIndex.File(path: path, language: languages[Int(language)], size: size, modified: modified, symbols: symbols))
            }
            guard input.at == input.end else { throw Rejection.damaged }
            return (files, savedAt)
        }
    }

    static func hex<S: Sequence>(_ bytes: S) -> String where S.Element == UInt8 {
        bytes.map { String(format: "%02x", $0) }.joined()
    }
}

private struct Writer {
    var bytes: [UInt8] = []

    mutating func append(_ more: [UInt8]) { bytes.append(contentsOf: more) }
    mutating func byte(_ value: UInt8) { bytes.append(value) }

    mutating func varint(_ value: Int) {
        var value = UInt64(bitPattern: Int64(value))
        while value >= 0x80 {
            bytes.append(UInt8(truncatingIfNeeded: value) | 0x80)
            value >>= 7
        }
        bytes.append(UInt8(value))
    }

    mutating func u32(_ value: UInt32) {
        for shift in stride(from: 0, to: 32, by: 8) { bytes.append(UInt8(truncatingIfNeeded: value >> UInt32(shift))) }
    }

    mutating func u64(_ value: UInt64) {
        for shift in stride(from: 0, to: 64, by: 8) { bytes.append(UInt8(truncatingIfNeeded: value >> UInt64(shift))) }
    }

    mutating func string(_ text: String) {
        var text = text
        text.withUTF8 { utf8 in
            varint(utf8.count)
            bytes.append(contentsOf: utf8)
        }
    }
}

/// Reads what `Writer` wrote; any read past the end, or a count the bytes left cannot hold, is damage.
private struct Reader {
    let base: UnsafePointer<UInt8>
    let end: Int
    var at: Int

    mutating func byte() throws -> UInt8 {
        guard at < end else { throw SymbolIndexArchive.Rejection.damaged }
        defer { at += 1 }
        return base[at]
    }

    mutating func varint() throws -> Int {
        var value: UInt64 = 0
        var shift: UInt64 = 0
        while true {
            let byte = try byte()
            value |= UInt64(byte & 0x7F) << shift
            if byte < 0x80 { break }
            shift += 7
            guard shift < 64 else { throw SymbolIndexArchive.Rejection.damaged }
        }
        return Int(truncatingIfNeeded: value)
    }

    /// A count of things each at least `atLeast` bytes long: never more than the bytes left could hold, so a damaged
    /// count cannot ask for a huge allocation.
    mutating func count(atLeast: Int) throws -> Int {
        let count = try varint()
        guard count >= 0, count <= (end - at) / atLeast else { throw SymbolIndexArchive.Rejection.damaged }
        return count
    }

    mutating func u32() throws -> UInt32 {
        var value: UInt32 = 0
        for shift in stride(from: 0, to: 32, by: 8) { value |= UInt32(try byte()) << UInt32(shift) }
        return value
    }

    mutating func u64() throws -> UInt64 {
        var value: UInt64 = 0
        for shift in stride(from: 0, to: 64, by: 8) { value |= UInt64(try byte()) << UInt64(shift) }
        return value
    }

    mutating func string() throws -> String {
        let length = try varint()
        guard length >= 0, length <= end - at else { throw SymbolIndexArchive.Rejection.damaged }
        defer { at += length }
        return String(decoding: UnsafeBufferPointer(start: base + at, count: length), as: UTF8.self)
    }
}

// MARK: - On disk

/// The saved indexes: one file a repo (and set of skipped folders), named by a hash of its folder, in the app's own
/// data folder (`Application Support/initd/SymbolIndex`, the Debug build's in `initd-debug`), never in the repo.
/// Written atomically (a whole new file, then renamed over the old), so a crash mid-save leaves the old one.
struct SymbolIndexDisk: Sendable {
    let folder: URL
    /// A bigger index is not saved: the file list's cap (100,000 files) keeps real repos well under it.
    var fileLimit = 64 * 1024 * 1024
    /// Every saved index together; the ones used longest ago go first.
    var budget = 256 * 1024 * 1024

    init(folder: URL, fileLimit: Int = 64 * 1024 * 1024, budget: Int = 256 * 1024 * 1024) {
        self.folder = folder
        self.fileLimit = fileLimit
        self.budget = budget
    }

    /// What reading a saved index found, and how long each part took.
    struct Loaded: Sendable {
        var index: SymbolIndex?
        var rejection: SymbolIndexArchive.Rejection?
        var savedAt: Date?
        var bytes = 0
        var readSeconds = 0.0
        var decodeSeconds = 0.0
        /// Making the index's name tables from the files.
        var tableSeconds = 0.0
        var seconds: Double { readSeconds + decodeSeconds + tableSeconds }
    }

    /// What a save wrote, or why it wrote nothing.
    struct Saved: Sendable {
        var bytes = 0
        var encodeSeconds = 0.0
        var writeSeconds = 0.0
        var at = Date()
        var failure: String?
        var seconds: Double { encodeSeconds + writeSeconds }
    }

    static let fileExtension = "symbols"

    static func key(root: URL, skipping: Set<String>) -> String {
        let text = SymbolIndexArchive.folderText(root) + "\n" + SymbolIndexArchive.skippingText(skipping)
        return SymbolIndexArchive.hex(SHA256.hash(data: Data(text.utf8)).prefix(8))
    }

    func url(root: URL, skipping: Set<String>) -> URL {
        folder.appendingPathComponent(Self.key(root: root, skipping: skipping)).appendingPathExtension(Self.fileExtension)
    }

    /// The saved index of a repo, unchecked against the disk (`builtAt` is long ago, so the store refreshes it at
    /// once). One that cannot be used is deleted, so it never takes room again. Blocks: call it off the main thread.
    func load(root: URL, skipping: Set<String>, scanner: String = SymbolIndexArchive.scannerKey) -> Loaded {
        let url = url(root: root, skipping: skipping)
        var loaded = Loaded()
        let readStart = Date()
        guard let data = try? Data(contentsOf: url, options: .mappedIfSafe) else {
            loaded.rejection = .missing
            return loaded
        }
        loaded.bytes = data.count
        loaded.readSeconds = Date().timeIntervalSince(readStart)
        let decodeStart = Date()
        do {
            let (files, savedAt) = try SymbolIndexArchive.decode(data, root: root, skipping: skipping, scanner: scanner)
            loaded.decodeSeconds = Date().timeIntervalSince(decodeStart)
            let tableStart = Date()
            loaded.index = SymbolIndex(root: root, files: files, builtAt: .distantPast)
            loaded.tableSeconds = Date().timeIntervalSince(tableStart)
            loaded.savedAt = savedAt
            // Used now: the last to be pruned.
            try? FileManager.default.setAttributes([.modificationDate: Date()], ofItemAtPath: url.path)
        } catch {
            loaded.decodeSeconds = Date().timeIntervalSince(decodeStart)
            loaded.rejection = error as? SymbolIndexArchive.Rejection ?? .damaged
            try? FileManager.default.removeItem(at: url)
        }
        return loaded
    }

    /// Saves a repo's index over the one before, then keeps the folder within its budget. Blocks.
    func save(_ index: SymbolIndex, skipping: Set<String>, scanner: String = SymbolIndexArchive.scannerKey) -> Saved {
        let url = url(root: index.root, skipping: skipping)
        var saved = Saved()
        let encodeStart = Date()
        let data = SymbolIndexArchive.encode(index, skipping: skipping, scanner: scanner)
        saved.encodeSeconds = Date().timeIntervalSince(encodeStart)
        saved.bytes = data.count
        guard data.count <= fileLimit else {
            // The one saved before goes too: it would hold an ever older index of a repo that has outgrown saving.
            try? FileManager.default.removeItem(at: url)
            saved.failure = "too big to save (over \(fileLimit / 1024 / 1024) MB)"
            return saved
        }
        let writeStart = Date()
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try data.write(to: url, options: .atomic)
        } catch {
            saved.failure = "could not write: \(error.localizedDescription)"
        }
        saved.writeSeconds = Date().timeIntervalSince(writeStart)
        saved.at = Date()
        prune(keeping: url)
        return saved
    }

    /// Deletes the saved indexes used longest ago until the rest fit the budget (never `keeping`).
    func prune(keeping: URL? = nil) {
        let keys: [URLResourceKey] = [.fileSizeKey, .contentModificationDateKey]
        guard let entries = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: keys) else { return }
        var saved = entries.filter { $0.pathExtension == Self.fileExtension }.compactMap { url -> (url: URL, size: Int, used: Date)? in
            guard let values = try? url.resourceValues(forKeys: Set(keys)) else { return nil }
            return (url, values.fileSize ?? 0, values.contentModificationDate ?? .distantPast)
        }
        var total = saved.reduce(0) { $0 + $1.size }
        saved.sort { $0.used < $1.used }
        for entry in saved where total > budget && entry.url.standardizedFileURL != keeping?.standardizedFileURL {
            try? FileManager.default.removeItem(at: entry.url)
            total -= entry.size
        }
    }
}

/// When a changed index is written: once a build has settled, then no more than once a minute, since every save
/// rewrites the whole file and an afternoon of edits would otherwise write it hundreds of times. A late save costs
/// only reading those few files again at the next launch: a saved index is always checked against the disk.
enum SymbolIndexSaving {
    /// Quiet this long after a build before writing.
    static let settle: TimeInterval = 2
    /// At least this long between two saves of one repo.
    static let gap: TimeInterval = 60

    static func delay(sinceLastSave: TimeInterval?) -> TimeInterval {
        guard let since = sinceLastSave else { return settle }
        return max(settle, gap - since)
    }
}
