import AppKit
import SwiftUI

/// The app's own line icons (`IconArt`), as template images: the call site gives the colour, as with SF Symbols.
/// Asking by SF Symbol name falls back to the symbol when there is no drawing of ours yet, so a call site can move
/// over without knowing which icons exist.
enum Icons {
    private static var cache: [String: NSImage] = [:]

    /// An icon drawn `size` points square (1 pt lines at 16).
    static func image(_ name: IconArt.Name, size: CGFloat = IconSize.box, bold: Bool = false) -> NSImage {
        let key = "\(name.rawValue)@\(size)" + (bold ? "b" : "")
        if let cached = cache[key] { return cached }
        let image = NSImage(size: NSSize(width: size, height: size), flipped: true) { rect in
            let scale = rect.width / IconArt.grid
            NSColor.black.set()
            for part in IconArt.parts(name) {
                let path = bezier(part.shape, scale: scale)
                if part.filled {
                    path.fill()
                } else {
                    path.lineWidth = (bold ? IconArt.boldStroke : IconArt.stroke) * scale
                    path.lineCapStyle = .round
                    path.lineJoinStyle = .round
                    path.stroke()
                }
            }
            return true
        }
        image.isTemplate = true
        image.accessibilityDescription = nil
        cache[key] = image
        return image
    }

    /// Ours when we have one for the symbol, else the SF Symbol at `size`'s glyph size.
    static func image(symbol: String, size: CGFloat = IconSize.box, accessibility: String? = nil) -> NSImage? {
        if let name = IconArt.symbols[symbol] { return image(name, size: size) }
        return NSImage(systemSymbolName: symbol, accessibilityDescription: accessibility)?
            .withSymbolConfiguration(.init(pointSize: size * IconSize.glyph / IconSize.box, weight: .regular))
    }

    private static func bezier(_ shape: IconArt.Shape, scale: CGFloat) -> NSBezierPath {
        func pt(_ x: Double, _ y: Double) -> NSPoint { NSPoint(x: CGFloat(x) * scale, y: CGFloat(y) * scale) }
        switch shape {
        case .circle(let cx, let cy, let r):
            return NSBezierPath(ovalIn: NSRect(x: CGFloat(cx - r) * scale, y: CGFloat(cy - r) * scale, width: CGFloat(2 * r) * scale, height: CGFloat(2 * r) * scale))
        case .rect(let x, let y, let w, let h, let r):
            let rect = NSRect(x: CGFloat(x) * scale, y: CGFloat(y) * scale, width: CGFloat(w) * scale, height: CGFloat(h) * scale)
            return NSBezierPath(roundedRect: rect, xRadius: CGFloat(r) * scale, yRadius: CGFloat(r) * scale)
        case .path(let d):
            let path = NSBezierPath()
            for segment in IconArt.segments(d) ?? [] {
                switch segment {
                case .move(let x, let y): path.move(to: pt(x, y))
                case .line(let x, let y): path.line(to: pt(x, y))
                case .curve(let a, let b, let c, let d, let e, let f): path.curve(to: pt(e, f), controlPoint1: pt(a, b), controlPoint2: pt(c, d))
                case .close: path.close()
                }
            }
            return path
        }
    }
}

/// An icon in SwiftUI: ours when we have one for the SF Symbol named, else the symbol. Coloured by
/// `foregroundStyle`, `size` points square.
struct Icon: View {
    let symbol: String
    var size: CGFloat = IconSize.box
    /// The frame's bolder stroke (`IconArt.boldStroke`).
    var bold = false

    init(_ symbol: String, size: CGFloat = IconSize.box, bold: Bool = false) {
        self.symbol = symbol
        self.size = size
        self.bold = bold
    }

    var body: some View {
        if let name = IconArt.symbols[symbol] {
            Image(nsImage: Icons.image(name, size: size, bold: bold))
                .renderingMode(.template)
                .frame(width: size, height: size)
        } else {
            Image(systemName: symbol)
                .font(.system(size: size * IconSize.glyph / IconSize.box, weight: bold ? .semibold : .regular))
                .frame(width: size, height: size)
        }
    }
}
