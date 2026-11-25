import Foundation

/// Where each line starts, in UTF-16 offsets, so a line number is a binary search instead of a count from the top.
struct LineIndex {
    /// The offset of the first character of each line; the first is always 0.
    private(set) var starts: [Int] = [0]

    init() {}

    /// Lines end at `\n`, `\r\n` or a lone `\r`, as in the text system.
    init(utf16 units: UnsafeBufferPointer<UInt16>) {
        var starts = [0]
        starts.reserveCapacity(units.count / 32 + 1)
        var k = 0
        let count = units.count
        while k < count {
            let unit = units[k]
            if unit == 10 {
                starts.append(k + 1)
            } else if unit == 13 {
                if k + 1 < count && units[k + 1] == 10 { k += 1 }
                starts.append(k + 1)
            }
            k += 1
        }
        self.starts = starts
    }

    init(_ text: String) {
        let units = Array(text.utf16)
        self = units.withUnsafeBufferPointer { LineIndex(utf16: $0) }
    }

    /// Lines counted the way an editor numbers them; text ending in a line break has no extra empty line.
    func lineCount(length: Int) -> Int {
        guard length > 0 else { return 1 }
        return starts.last == length ? starts.count - 1 : starts.count
    }

    /// The zero-based line holding `offset`.
    func line(containing offset: Int) -> Int {
        var low = 0, high = starts.count - 1
        while low < high {
            let middle = (low + high + 1) / 2
            if starts[middle] <= offset { low = middle } else { high = middle - 1 }
        }
        return low
    }
}
