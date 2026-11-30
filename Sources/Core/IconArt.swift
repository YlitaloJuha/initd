import Foundation

/// The app's own line icons, in the manner of JetBrains' IDE icons: drawn on a 16 × 16 grid, 1 pt strokes with
/// round ends, shapes on half points so they land on whole pixels. One ink per icon; the colour is the call site's
/// (`Icon` in `Sources/App/Icons.swift` renders them as template images), so run can be green and stop red there.
///
/// Each icon is a few parts: a path (an SVG path subset: M, L, H, V, C, Z, absolute), a circle or a rounded
/// rectangle, stroked or filled. Data here, so tests can check every icon parses and stays inside its box.
enum IconArt {
    enum Shape: Equatable {
        case path(String)
        case circle(cx: Double, cy: Double, r: Double)
        case rect(x: Double, y: Double, w: Double, h: Double, r: Double)
    }

    struct Part: Equatable {
        let shape: Shape
        var filled = false
    }

    /// One segment of a parsed path, in grid units, y down.
    enum Segment: Equatable {
        case move(Double, Double)
        case line(Double, Double)
        case curve(Double, Double, Double, Double, Double, Double)
        case close
    }

    static let grid = 16.0
    /// Stroke width in grid units: one point at the 16 pt size.
    static let stroke = 1.0
    /// The bolder stroke of the icons on the window's frame (the tool-window strips, the toolbar, the status bar),
    /// which sit on frosted glass and need more weight to read.
    static let boldStroke = 1.5

    enum Name: String, CaseIterable {
        case pullRequest, add, folder, file, fileText, branch, eye, chevronUpDown, chevronRight, chevronDown
        case gear, run, stop, warning, error, info, pin, history, more, close, sidebarLeft, sidebarRight, refresh
        case commit, push, search, terminal, lock, globe, check, trash, chat, console
    }

    /// The SF Symbol each icon stands in for, so call sites can keep naming the symbol they always named.
    static let symbols: [String: Name] = [
        "arrow.triangle.pull": .pullRequest, "plus": .add,
        "folder": .folder, "folder.fill": .folder, "doc": .file, "doc.text": .fileText, "arrow.triangle.branch": .branch,
        "eye": .eye, "chevron.up.chevron.down": .chevronUpDown, "chevron.right": .chevronRight, "chevron.down": .chevronDown,
        "gearshape": .gear, "play.fill": .run, "stop.fill": .stop, "exclamationmark.triangle.fill": .warning,
        "exclamationmark.triangle": .warning, "xmark.octagon": .error, "info.circle": .info, "pin": .pin,
        "clock.arrow.circlepath": .history, "ellipsis": .more, "xmark": .close, "sidebar.leading": .sidebarLeft,
        "sidebar.trailing": .sidebarRight, "arrow.clockwise": .refresh, "arrow.up": .push, "magnifyingglass": .search,
        "text.magnifyingglass": .search, "terminal": .terminal, "lock": .lock, "globe": .globe, "checkmark": .check,
        "trash": .trash, "bubble.left": .chat, "text.bubble": .chat, "smallcircle.filled.circle": .commit,
        "apple.terminal": .console,
    ]

    static func parts(_ name: Name) -> [Part] {
        func p(_ d: String, filled: Bool = false) -> Part { Part(shape: .path(d), filled: filled) }
        func c(_ x: Double, _ y: Double, _ r: Double, filled: Bool = false) -> Part { Part(shape: .circle(cx: x, cy: y, r: r), filled: filled) }
        func r(_ x: Double, _ y: Double, _ w: Double, _ h: Double, _ radius: Double, filled: Bool = false) -> Part {
            Part(shape: .rect(x: x, y: y, w: w, h: h, r: radius), filled: filled)
        }
        switch name {
        case .pullRequest:
            return [c(4.5, 3.5, 1.5), c(4.5, 12.5, 1.5), p("M4.5 5 V11"), c(11.5, 12.5, 1.5),
                    p("M11.5 11 V6.5 C11.5 5.4 10.6 4.5 9.5 4.5 H7.5"), p("M9 3 L7.5 4.5 L9 6")]
        case .add:
            return [p("M8 3 V13"), p("M3 8 H13")]
        case .folder:
            return [p("M1.5 12.5 V3.5 C1.5 2.95 1.95 2.5 2.5 2.5 H5.8 L7.3 4 H13.5 C14.05 4 14.5 4.45 14.5 5 V12.5 C14.5 13.05 14.05 13.5 13.5 13.5 H2.5 C1.95 13.5 1.5 13.05 1.5 12.5 Z")]
        case .file:
            return [p("M3.5 1.5 H9.5 L12.5 4.5 V14.5 H3.5 Z"), p("M9.5 1.5 V4.5 H12.5")]
        case .fileText:
            return [p("M3.5 1.5 H9.5 L12.5 4.5 V14.5 H3.5 Z"), p("M9.5 1.5 V4.5 H12.5"), p("M5.5 8.5 H10.5"), p("M5.5 11 H10.5")]
        case .branch:
            return [c(4.5, 3.5, 1.5), c(4.5, 12.5, 1.5), c(11.5, 3.5, 1.5), p("M4.5 5 V11"),
                    p("M11.5 5 V6.5 C11.5 8.16 10.16 9.5 8.5 9.5 H6.5 C5.4 9.5 4.5 10.4 4.5 11")]
        case .eye:
            return [p("M1.5 8 C3 5.2 5.3 3.5 8 3.5 C10.7 3.5 13 5.2 14.5 8 C13 10.8 10.7 12.5 8 12.5 C5.3 12.5 3 10.8 1.5 8 Z"), c(8, 8, 2)]
        case .chevronUpDown:
            return [p("M5 6 L8 3 L11 6"), p("M5 10 L8 13 L11 10")]
        case .chevronRight:
            return [p("M6 3.5 L10.5 8 L6 12.5")]
        case .chevronDown:
            return [p("M3.5 6 L8 10.5 L12.5 6")]
        case .gear:
            return [p(cog(teeth: 8, outer: 6.5, inner: 5)), c(8, 8, 2)]
        case .run:
            return [p("M4.5 2.8 L13 8 L4.5 13.2 Z", filled: true)]
        case .stop:
            return [r(3.5, 3.5, 9, 9, 1.5, filled: true)]
        case .warning:
            return [p("M8 1.8 L14.6 13.5 H1.4 Z"), p("M8 6 V9.5"), c(8, 11.6, 0.6, filled: true)]
        case .error:
            return [c(8, 8, 6.5), p("M8 4.5 V8.5"), c(8, 11, 0.6, filled: true)]
        case .info:
            return [c(8, 8, 6.5), p("M8 7.5 V11.5"), c(8, 5, 0.6, filled: true)]
        case .pin:
            return [p("M9 2 L14 7"), p("M10.25 3.25 L7 6.5 H4.5 L9.5 11.5 V9 L12.75 5.75"), p("M7 9 L2 14")]
        case .history:
            return [c(8, 8, 6.5), p("M8 4.5 V8 L10.5 10")]
        case .more:
            return [c(3.5, 8, 1, filled: true), c(8, 8, 1, filled: true), c(12.5, 8, 1, filled: true)]
        case .close:
            return [p("M4 4 L12 12"), p("M12 4 L4 12")]
        case .sidebarLeft:
            return [r(1.5, 2.5, 13, 11, 2), p("M6 2.5 V13.5")]
        case .sidebarRight:
            return [r(1.5, 2.5, 13, 11, 2), p("M10 2.5 V13.5")]
        case .refresh:
            return [p("M13.5 8 C13.5 11.04 11.04 13.5 8 13.5 C4.96 13.5 2.5 11.04 2.5 8 C2.5 4.96 4.96 2.5 8 2.5 C9.9 2.5 11.57 3.47 12.55 4.94"),
                    p("M12.8 1.8 V5.2 H9.4")]
        case .commit:
            return [c(8, 8, 2.5), p("M1.5 8 H5.5"), p("M10.5 8 H14.5")]
        case .push:
            return [p("M8 13.5 V3"), p("M4 7 L8 3 L12 7")]
        case .search:
            return [c(7, 7, 4.5), p("M10.5 10.5 L14 14")]
        case .terminal:
            return [r(1.5, 2.5, 13, 11, 2), p("M4.5 6 L6.5 8 L4.5 10"), p("M8 10 H11")]
        case .lock:
            return [r(3.5, 7.5, 9, 6.5, 1.5), p("M5.5 7.5 V5.5 C5.5 4.12 6.62 3 8 3 C9.38 3 10.5 4.12 10.5 5.5 V7.5")]
        case .globe:
            return [c(8, 8, 6.5), p("M1.5 8 H14.5"), p("M8 1.5 C6 3.5 6 12.5 8 14.5"), p("M8 1.5 C10 3.5 10 12.5 8 14.5")]
        case .check:
            return [p("M3 8.5 L6.5 12 L13 4.5")]
        case .trash:
            return [p("M2.5 4.5 H13.5"), p("M6 4.5 V2.5 H10 V4.5"), p("M4 4.5 L4.8 13.5 H11.2 L12 4.5")]
        case .chat:
            return [p("M2.5 3.5 H13.5 V11 H8 L5 13.5 V11 H2.5 Z")]
        case .console:
            // A console window: a title bar over a prompt and its cursor. Not a ▶, which is the run button's.
            return [r(1.5, 2.5, 13, 11, 2), p("M1.5 5.5 H14.5"), p("M4.5 8 L6.5 9.75 L4.5 11.5"), p("M8 11.5 H11.5")]
        }
    }

    // MARK: Paths

    /// A cog's outline round the centre of the box: `teeth` flat-topped teeth reaching `outer`, valleys at `inner`.
    static func cog(teeth: Int, outer: Double, inner: Double) -> String {
        let centre = grid / 2
        let step = 360.0 / Double(teeth)
        // Half the angle a tooth spans at its top and at its foot: narrower at the top, as a cut tooth is.
        let top = step * 0.2, foot = step * 0.32
        func point(_ degrees: Double, _ radius: Double) -> String {
            let radians = (degrees - 90) * .pi / 180
            return String(format: "%.2f %.2f", centre + radius * cos(radians), centre + radius * sin(radians))
        }
        var d = ""
        for tooth in 0..<teeth {
            let angle = Double(tooth) * step
            d += (tooth == 0 ? "M" : " L") + point(angle - foot, inner)
            d += " L" + point(angle - top, outer) + " L" + point(angle + top, outer) + " L" + point(angle + foot, inner)
        }
        return d + " Z"
    }

    /// The segments of a path, or nil if it uses anything beyond the subset (M, L, H, V, C, Z, absolute).
    static func segments(_ d: String) -> [Segment]? {
        var tokens: [String] = []
        var number = ""
        func flush() { if !number.isEmpty { tokens.append(number); number = "" } }
        for ch in d {
            if ch.isLetter {
                flush()
                tokens.append(String(ch))
            } else if ch == " " || ch == "," {
                flush()
            } else if ch == "-", !number.isEmpty {
                flush()
                number = "-"
            } else {
                number.append(ch)
            }
        }
        flush()

        var out: [Segment] = []
        var x = 0.0, y = 0.0
        var index = 0
        func take(_ count: Int) -> [Double]? {
            guard index + count <= tokens.count else { return nil }
            let values = tokens[index..<index + count].compactMap(Double.init)
            guard values.count == count else { return nil }
            index += count
            return values
        }
        var command = ""
        while index < tokens.count {
            if let first = tokens[index].first, first.isLetter {
                command = tokens[index]
                index += 1
            }
            switch command {
            case "M": guard let v = take(2) else { return nil }; (x, y) = (v[0], v[1]); out.append(.move(x, y)); command = "L"
            case "L": guard let v = take(2) else { return nil }; (x, y) = (v[0], v[1]); out.append(.line(x, y))
            case "H": guard let v = take(1) else { return nil }; x = v[0]; out.append(.line(x, y))
            case "V": guard let v = take(1) else { return nil }; y = v[0]; out.append(.line(x, y))
            case "C":
                guard let v = take(6) else { return nil }
                (x, y) = (v[4], v[5])
                out.append(.curve(v[0], v[1], v[2], v[3], v[4], v[5]))
            case "Z": out.append(.close); command = ""
            default: return nil
            }
        }
        return out
    }

    /// Every point a part reaches (end and control points, and a shape's extent), for the bounds check.
    static func points(_ part: Part) -> [(Double, Double)] {
        switch part.shape {
        case .circle(let cx, let cy, let r): return [(cx - r, cy - r), (cx + r, cy + r)]
        case .rect(let x, let y, let w, let h, _): return [(x, y), (x + w, y + h)]
        case .path(let d):
            return (segments(d) ?? []).flatMap { segment -> [(Double, Double)] in
                switch segment {
                case .move(let x, let y), .line(let x, let y): return [(x, y)]
                case .curve(let a, let b, let c, let d, let e, let f): return [(a, b), (c, d), (e, f)]
                case .close: return []
                }
            }
        }
    }
}
