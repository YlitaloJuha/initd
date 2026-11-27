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

    // MARK: Following edits

    /// The index after one edit, without reading the whole text again: `edited` is the range that now holds the new
    /// text (today's offsets) and `delta` the change in length, as `NSTextStorage` reports them. Only the lines the
    /// edit touches are read from `text` (the text after the edit); later starts move by `delta`. Typing in a
    /// 30,000-line file then costs a binary search and a shift, not a pass over a megabyte.
    mutating func update(edited: NSRange, changeInLength delta: Int, in text: NSString) {
        let length = text.length
        guard edited.location <= length, NSMaxRange(edited) <= length, length - delta >= 0 else {
            self = LineIndex(text as String)
            return
        }
        // From the start of the line before the edit (a `\r` there may now pair with a `\n`) to the end of the line
        // the edit ends in. That end is after a line break the edit did not touch, so it starts a line before and
        // after the edit alike.
        let low = starts[line(containing: max(0, edited.location - 1))]
        var highNew = length
        if NSMaxRange(edited) < length {
            var end = 0
            text.getLineStart(nil, end: &end, contentsEnd: nil, for: NSRange(location: NSMaxRange(edited), length: 0))
            highNew = end
        }
        let highOld = highNew - delta
        // Starts up to `low` stay; starts from `highOld` on move; the ones between are read again.
        let keep = line(containing: low) + 1
        var tail = starts.count
        if highNew < length {
            var lowIndex = keep, highIndex = starts.count
            while lowIndex < highIndex { // the first start at or after highOld
                let middle = (lowIndex + highIndex) / 2
                if starts[middle] < highOld { lowIndex = middle + 1 } else { highIndex = middle }
            }
            tail = lowIndex
        }
        var fresh: [Int] = []
        let count = highNew - low
        if count > 0 {
            var units = [UInt16](repeating: 0, count: count)
            text.getCharacters(&units, range: NSRange(location: low, length: count))
            // As `init(utf16:)` reads them. A `\r` last in the window is a lone one: the window ends after a whole
            // line break, so a `\n` after it would have been inside.
            var k = 0
            while k < count {
                let unit = units[k]
                if unit == 10 {
                    fresh.append(low + k + 1)
                } else if unit == 13 {
                    if k + 1 < count, units[k + 1] == 10 { k += 1 }
                    fresh.append(low + k + 1)
                }
                k += 1
            }
        }
        // A start equal to `highNew` (the line after the edit) is already among the moved ones.
        if highNew < length, fresh.last == highNew { fresh.removeLast() }
        starts.replaceSubrange(keep..<tail, with: fresh)
        let moved = keep + fresh.count
        if delta != 0, moved < starts.count {
            starts.withUnsafeMutableBufferPointer { buffer in
                for k in moved..<buffer.count { buffer[k] += delta }
            }
        }
    }
}
