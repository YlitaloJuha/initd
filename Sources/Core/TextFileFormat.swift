import Foundation

/// How a text file is written on disk, so a save gives back the same kind of file: UTF-8 with or without a byte
/// order mark, its line endings, and whether it ends with a line break.
///
/// A file can be edited only when reading it and writing it back unchanged gives the very same bytes
/// (`read` checks this), so a save never rewrites what the user did not touch.
struct TextFileFormat: Equatable {
    enum LineEnding: String, Equatable {
        case lf = "\n", crlf = "\r\n", cr = "\r"
    }

    var byteOrderMark = false
    /// The ending most lines use; `lf` when the file has no line break at all.
    var lineEnding: LineEnding = .lf
    /// More than one kind of ending. The file's own are then saved as they are, and only new lines (Return) use
    /// `lineEnding`; a file with one kind has every line break saved as that kind, pasted ones included.
    var mixedLineEndings = false
    var endsWithLineBreak = false

    private static let bom: [UInt8] = [0xEF, 0xBB, 0xBF]

    /// The text of a file and how it is written. Nil when it is not UTF-8 text, or when writing the text back
    /// would not give the same bytes: such a file stays read-only.
    static func read(_ data: Data) -> (text: String, format: TextFileFormat)? {
        var format = TextFileFormat()
        var body = data
        if data.starts(with: bom) {
            format.byteOrderMark = true
            body = data.dropFirst(bom.count)
        }
        guard !Self.has(0, in: body), let text = String(data: body, encoding: .utf8) else { return nil }
        format.describe(Array(body))
        guard format.write(text) == data else { return nil }
        return (text, format)
    }

    /// The format of text that is not yet on disk (or to look at a text's line endings).
    static func of(_ text: String) -> TextFileFormat {
        var format = TextFileFormat()
        format.describe(Array(text.utf8))
        return format
    }

    /// The bytes to save for `text`: line breaks made the file's own, the final line break kept, the byte order
    /// mark put back.
    func write(_ text: String) -> Data {
        var bytes = Array(text.utf8)
        // LF text with no `\r` at all is already as it should be: no pass over it (a megabyte file opens and saves at
        // once).
        if !mixedLineEndings, lineEnding != .lf || Self.has(13, in: bytes) { bytes = Self.normalised(bytes, to: lineEnding) }
        if endsWithLineBreak, let last = bytes.last, last != 10, last != 13 {
            bytes.append(contentsOf: Array(lineEnding.rawValue.utf8))
        }
        var data = Data(capacity: bytes.count + 3)
        if byteOrderMark { data.append(contentsOf: Self.bom) }
        data.append(contentsOf: bytes)
        return data
    }

    /// Whether `byte` occurs, with `memchr`.
    private static func has<Bytes: ContiguousBytes>(_ byte: UInt8, in bytes: Bytes) -> Bool {
        bytes.withUnsafeBytes { raw in raw.count > 0 && memchr(raw.baseAddress!, Int32(byte), raw.count) != nil }
    }

    // MARK: Line endings

    /// Counts the line endings of UTF-8 bytes and notes the last one. Jumps from break to break with `memchr`, so
    /// a long file is not walked byte by byte.
    private mutating func describe(_ bytes: [UInt8]) {
        var lf = 0, crlf = 0, cr = 0
        bytes.withUnsafeBytes { raw in
            guard let base = raw.baseAddress?.assumingMemoryBound(to: UInt8.self) else { return }
            let count = raw.count
            // Every `\n`; then every `\r`, which is CRLF when a `\n` follows.
            var at = 0
            while at < count, let found = memchr(base + at, 10, count - at) {
                lf += 1
                at = base.distance(to: found.assumingMemoryBound(to: UInt8.self)) + 1
            }
            at = 0
            while at < count, let found = memchr(base + at, 13, count - at) {
                let k = base.distance(to: found.assumingMemoryBound(to: UInt8.self))
                if k + 1 < count, base[k + 1] == 10 { crlf += 1; lf -= 1 } else { cr += 1 }
                at = k + 1
            }
        }
        // The most used ending; a tie goes to LF, then CRLF.
        if crlf > lf, crlf >= cr { lineEnding = .crlf } else if cr > lf, cr > crlf { lineEnding = .cr } else { lineEnding = .lf }
        mixedLineEndings = [lf, crlf, cr].filter { $0 > 0 }.count > 1
        endsWithLineBreak = bytes.last == 10 || bytes.last == 13
    }

    /// Every line break (`\n`, `\r\n` or a lone `\r`) as `ending`.
    private static func normalised(_ bytes: [UInt8], to ending: LineEnding) -> [UInt8] {
        if ending == .lf, !bytes.contains(13) { return bytes }
        let eol = Array(ending.rawValue.utf8)
        var out: [UInt8] = []
        out.reserveCapacity(bytes.count + bytes.count / 16)
        var k = 0
        let count = bytes.count
        while k < count {
            let byte = bytes[k]
            if byte == 13 {
                out.append(contentsOf: eol)
                if k + 1 < count, bytes[k + 1] == 10 { k += 1 }
            } else if byte == 10 {
                out.append(contentsOf: eol)
            } else {
                out.append(byte)
            }
            k += 1
        }
        return out
    }
}
