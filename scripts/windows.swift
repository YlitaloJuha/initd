// Lists the windows of one process: "<window id> <width> <height>" per line, largest first.
// usage: swift scripts/windows.swift <pid>
import CoreGraphics
import Foundation

guard CommandLine.arguments.count > 1, let pid = Int(CommandLine.arguments[1]) else {
    FileHandle.standardError.write("usage: windows.swift <pid>\n".data(using: .utf8)!)
    exit(2)
}
let all = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] ?? []
var found: [(Int, Int, Int)] = []
for window in all where (window[kCGWindowOwnerPID as String] as? Int) == pid && (window[kCGWindowLayer as String] as? Int) == 0 {
    let bounds = window[kCGWindowBounds as String] as? [String: Any] ?? [:]
    let width = Int((bounds["Width"] as? Double) ?? 0), height = Int((bounds["Height"] as? Double) ?? 0)
    if width > 200, height > 120 { found.append((window[kCGWindowNumber as String] as? Int ?? 0, width, height)) }
}
for (id, width, height) in found.sorted(by: { $0.1 * $0.2 > $1.1 * $1.2 }) { print(id, width, height) }
