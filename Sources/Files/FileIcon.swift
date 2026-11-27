import AppKit
import SwiftUI

/// File-type icons, drawn in code from `FileKind` (Sources/Core): tinted SF Symbols for kinds of file, letter tiles
/// for languages, neutral folders, and the accent only for Claude's own files. No icon assets, fonts or logos.
///
/// Every icon is drawn once per kind, size, appearance and pixel scale, then reused, so a tree of thousands of rows
/// costs a dictionary lookup per row. Symbols are centred by their ink, not their padded frame, and scaled down only
/// when they would overflow the box (the wide `chevron.left.forwardslash.chevron.right`, `hammer`).
enum FileIcon {
    /// An icon for a file or folder, drawn for the current appearance. `size` is the icon's side in points.
    /// The image resolves its colours each time it is drawn, so an image view keeps the right colours when the
    /// window's appearance changes; there is no need to ask again.
    static func image(for url: URL, isDirectory: Bool, isExpanded: Bool = false, size: CGFloat = IconSize.box) -> NSImage {
        image(kind(for: url, isDirectory: isDirectory, isExpanded: isExpanded), size: size)
    }

    /// The kind of the file or folder at `url`, decided from its name and its folder's name.
    static func kind(for url: URL, isDirectory: Bool, isExpanded: Bool = false) -> FileKind {
        FileKind.of(name: url.lastPathComponent, isDirectory: isDirectory, isExpanded: isExpanded, parent: url.deletingLastPathComponent().lastPathComponent)
    }

    /// The icon for a kind, for any appearance (see `image(for:…)`).
    static func image(_ kind: FileKind, size: CGFloat = IconSize.box) -> NSImage {
        let key = Key(kind: kind, size: size)
        if let image = adaptive.get(key) { return image }
        let image = NSImage(size: NSSize(width: size, height: size), flipped: false) { rect in
            let dark = NSAppearance.currentDrawing().bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            fixed(kind, size: size, dark: dark).draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
            return true
        }
        // Drawn afresh each time (a copy of a cached bitmap), so a cached rendering never outlives an appearance change.
        image.cacheMode = .never
        image.accessibilityDescription = kind.label
        adaptive.set(key, image)
        return image
    }

    /// The icon for one appearance, with 1x and 2x pixels.
    static func fixed(_ kind: FileKind, size: CGFloat = IconSize.box, dark: Bool) -> NSImage {
        let key = Key(kind: kind, size: size, dark: dark)
        if let image = fixedImages.get(key) { return image }
        let image = NSImage(size: NSSize(width: size, height: size))
        for scale: CGFloat in [1, 2] {
            if let rep = bitmap(key.at(scale)) { image.addRepresentation(rep) }
        }
        image.accessibilityDescription = kind.label
        fixedImages.set(key, image)
        return image
    }

    /// The icon as pixels at one scale, for SwiftUI.
    static func cgImage(_ kind: FileKind, size: CGFloat = IconSize.box, dark: Bool, scale: CGFloat) -> CGImage? {
        bitmap(Key(kind: kind, size: size, dark: dark, scale: max(1, scale.rounded())))?.cgImage
    }

    /// The theme colour of a tint.
    static func color(_ tint: FileKind.Tint) -> NSColor {
        switch tint {
        case .blue: return Theme.iconBlue
        case .yellow: return Theme.iconYellow
        case .amber: return Theme.iconAmber
        case .purple: return Theme.iconPurple
        case .red: return Theme.iconRed
        case .green: return Theme.iconGreen
        case .pink: return Theme.iconPink
        case .slate: return Theme.iconSlate
        case .neutral: return Theme.iconNeutral
        case .accent: return Theme.accent
        }
    }

    // MARK: - Drawing

    /// One icon: the appearance and scale are left out where an image covers them all.
    private struct Key: Hashable {
        let kind: FileKind
        let size: CGFloat
        var dark = false
        var scale: CGFloat = 0

        func at(_ scale: CGFloat) -> Key { Key(kind: kind, size: size, dark: dark, scale: scale) }
    }

    private static let adaptive = Cache<Key, NSImage>()
    private static let fixedImages = Cache<Key, NSImage>()
    private static let bitmaps = Cache<Key, NSBitmapImageRep>()
    private static let inks = Cache<String, NSRect>()

    private static func bitmap(_ key: Key) -> NSBitmapImageRep? {
        if let rep = bitmaps.get(key) { return rep }
        let size = key.size, scale = key.scale
        let pixels = Int((size * scale).rounded())
        guard pixels > 0, let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8, samplesPerPixel: 4,
                                                     hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { return nil }
        rep.size = NSSize(width: size, height: size)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        NSGraphicsContext.current?.imageInterpolation = .high
        let tint = resolved(color(key.kind.tint), dark: key.dark)
        switch key.kind.glyph {
        case .symbol(let name): drawSymbol(name, tint: tint, box: size, scale: scale)
        case .letters(let letters): drawTile(letters, tint: tint, box: size, scale: scale)
        case .folder(let open): drawSymbol(open ? "folder" : "folder.fill", tint: tint, box: size, scale: scale)
        }
        NSGraphicsContext.restoreGraphicsState()
        bitmaps.set(key, rep)
        return rep
    }

    /// A theme colour as a plain sRGB colour for one appearance.
    private static func resolved(_ color: NSColor, dark: Bool) -> NSColor {
        var plain = color
        NSAppearance(named: dark ? .darkAqua : .aqua)?.performAsCurrentDrawingAppearance {
            plain = color.usingColorSpace(.sRGB) ?? color
        }
        return plain
    }

    /// Rounds a coordinate to the pixel grid, so straight edges stay sharp at 1x.
    private static func snap(_ value: CGFloat, _ scale: CGFloat) -> CGFloat { (value * scale).rounded() / scale }

    /// An SF Symbol at the glyph size for this box, regular weight, hierarchical in the tint. Its ink is centred in
    /// the box and shrunk only if it would not fit.
    private static func drawSymbol(_ name: String, tint: NSColor, box: CGFloat, scale: CGFloat) {
        // Our own line icon when there is one (`IconArt`): it fills the box by design, so it is drawn as it is.
        if let ours = IconArt.symbols[name] {
            let rect = NSRect(x: 0, y: 0, width: box, height: box)
            Icons.image(ours, size: box).draw(in: rect)
            tint.set()
            rect.fill(using: .sourceAtop)
            return
        }
        let point = IconSize.glyph * box / IconSize.box
        // Every layer in the full tint. Hierarchical rendering fades the second layer (the ring of `info.circle`, the
        // lines of `list.bullet.indent`) below 3:1 on the light sidebar.
        let configuration = NSImage.SymbolConfiguration(pointSize: point, weight: .regular).applying(.init(paletteColors: [tint, tint, tint]))
        guard let symbol = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(configuration) else { return }
        let ink = inkBounds(symbol, key: "\(name)@\(point)")
        let fit = min(1, box / max(ink.width, ink.height, 1))
        let origin = NSPoint(x: snap(box / 2 - ink.midX * fit, scale), y: snap(box / 2 - ink.midY * fit, scale))
        symbol.draw(in: NSRect(origin: origin, size: NSSize(width: symbol.size.width * fit, height: symbol.size.height * fit)))
    }

    /// Where a symbol actually draws inside its padded frame, in points. Measured once per symbol and size.
    private static func inkBounds(_ image: NSImage, key: String) -> NSRect {
        if let ink = inks.get(key) { return ink }
        let frame = NSRect(origin: .zero, size: image.size)
        let scale: CGFloat = 4
        let width = Int((image.size.width * scale).rounded(.up)), height = Int((image.size.height * scale).rounded(.up))
        guard width > 0, height > 0,
              let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
                                         isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { return frame }
        rep.size = image.size
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        image.draw(in: frame)
        NSGraphicsContext.restoreGraphicsState()
        guard let data = rep.bitmapData else { return frame }
        var minX = width, minY = height, maxX = -1, maxY = -1
        for y in 0..<height {
            let row = data + y * rep.bytesPerRow
            for x in 0..<width where row[x * 4 + 3] > 8 {
                minX = min(minX, x); maxX = max(maxX, x); minY = min(minY, y); maxY = max(maxY, y)
            }
        }
        guard maxX >= 0 else { return frame }
        // Bitmap rows run from the top; the drawing space runs from the bottom.
        let ink = NSRect(x: CGFloat(minX) / scale, y: image.size.height - CGFloat(maxY + 1) / scale,
                         width: CGFloat(maxX - minX + 1) / scale, height: CGFloat(maxY - minY + 1) / scale)
        inks.set(key, ink)
        return ink
    }

    /// A tile filled with the tint, the letters cut out of it, so the row's own fill (hover, selection) shows through.
    private static func drawTile(_ letters: String, tint: NSColor, box: CGFloat, scale: CGFloat) {
        guard let context = NSGraphicsContext.current else { return }
        let ratio = box / IconSize.box
        let side = snap(IconSize.monogram * ratio, scale)
        let tile = NSRect(x: snap((box - side) / 2, scale), y: snap((box - side) / 2, scale), width: side, height: side)
        let font = letterFont(IconSize.monogramLetters * ratio)
        let tracking = IconSize.monogramTracking * ratio
        let text = NSAttributedString(string: letters, attributes: [.font: font, .foregroundColor: NSColor.black, .kern: tracking])
        // Centre the letters on their cap height; the last letter's tracking is not part of the width.
        let width = text.size().width - (letters.count > 1 ? tracking : 0)
        let baseline = snap(tile.midY - font.capHeight / 2, scale)

        context.cgContext.beginTransparencyLayer(auxiliaryInfo: nil)
        tint.setFill()
        NSBezierPath(roundedRect: tile, xRadius: Radius.xs * ratio, yRadius: Radius.xs * ratio).fill()
        context.compositingOperation = .destinationOut
        text.draw(at: NSPoint(x: snap(tile.midX - width / 2, scale), y: baseline + font.descender))
        context.compositingOperation = .sourceOver
        context.cgContext.endTransparencyLayer()
    }

    private static func letterFont(_ size: CGFloat) -> NSFont {
        let heavy = NSFont.systemFont(ofSize: size, weight: .heavy)
        guard let rounded = heavy.fontDescriptor.withDesign(.rounded) else { return heavy }
        return NSFont(descriptor: rounded, size: size) ?? heavy
    }
}

/// A small dictionary that may be read from the drawing of any view, so it locks.
private final class Cache<Key: Hashable, Value> {
    private let lock = NSLock()
    private var values: [Key: Value] = [:]

    func get(_ key: Key) -> Value? {
        lock.lock()
        defer { lock.unlock() }
        return values[key]
    }

    func set(_ key: Key, _ value: Value) {
        lock.lock()
        values[key] = value
        lock.unlock()
    }
}

/// A file or folder's icon in SwiftUI. Decorative: the row's own label names the file.
struct FileIconView: View {
    private let kind: FileKind
    private let size: CGFloat
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.displayScale) private var displayScale

    init(url: URL, isDirectory: Bool, isExpanded: Bool = false, size: CGFloat = IconSize.box) {
        kind = FileIcon.kind(for: url, isDirectory: isDirectory, isExpanded: isExpanded)
        self.size = size
    }

    init(kind: FileKind, size: CGFloat = IconSize.box) {
        self.kind = kind
        self.size = size
    }

    var body: some View {
        Group {
            if let image = FileIcon.cgImage(kind, size: size, dark: colorScheme == .dark, scale: displayScale) {
                Image(decorative: image, scale: max(1, displayScale.rounded()))
            }
        }
        .frame(width: size, height: size)
    }
}
