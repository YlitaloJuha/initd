// Renders Glim from the drawings in Sources/Core/GlimArt.swift, with CoreGraphics only. Run through scripts/glim-icon.sh.
//
//   icons <folder>        the app icon PNGs for Sources/Assets.xcassets/AppIcon.appiconset
//   legibility <file.png> every state at 16 pt, 1x and 2x, on the menu bar and sidebar greys, dark, light and template,
//                         then the same pixels enlarged six times
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

func colour(_ value: UInt32, _ alpha: Double = 1) -> CGColor {
    CGColor(srgbRed: CGFloat((value >> 16) & 0xFF) / 255, green: CGFloat((value >> 8) & 0xFF) / 255, blue: CGFloat(value & 0xFF) / 255, alpha: alpha)
}

final class Canvas {
    let context: CGContext
    let width: Int, height: Int

    init(_ width: Int, _ height: Int) {
        self.width = width
        self.height = height
        context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        context.translateBy(x: 0, y: CGFloat(height))
        context.scaleBy(x: 1, y: -1) // top-left origin, like the drawings
        context.setShouldAntialias(false)
    }

    func fill(_ rect: CGRect, _ colour: CGColor) {
        context.setFillColor(colour)
        context.fill(rect)
    }

    /// A drawing with its top-left cell at (x, y), `cell` pixels per cell.
    func draw(_ drawing: Glim.Drawing, x: Int, y: Int, cell: Int, ink: (Glim.Ink) -> CGColor?) {
        for pixel in drawing.pixels {
            if pixel.ink == .glow, cell < Glim.glowFromCell { continue }
            guard let c = ink(pixel.ink) else { continue }
            fill(CGRect(x: x + pixel.column * cell, y: y + pixel.row * cell, width: cell, height: cell), c)
        }
    }

    var image: CGImage { context.makeImage()! }

    func save(_ path: String) {
        let url = URL(fileURLWithPath: path)
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)!
        CGImageDestinationAddImage(destination, image, nil)
        CGImageDestinationFinalize(destination)
    }
}

// MARK: App icon

/// The macOS icon shape: a continuous-corner square, 824 of 1024 with 100 of margin.
func squircle(_ rect: CGRect) -> CGPath {
    let path = CGMutablePath(), n: CGFloat = 5, a = rect.width / 2, b = rect.height / 2
    for degree in 0 ... 360 {
        let t = CGFloat(degree) * .pi / 180, c = cos(t), s = sin(t)
        let point = CGPoint(x: rect.midX + a * (c < 0 ? -1 : 1) * pow(abs(c), 2 / n), y: rect.midY + b * (s < 0 ? -1 : 1) * pow(abs(s), 2 / n))
        degree == 0 ? path.move(to: point) : path.addLine(to: point)
    }
    path.closeSubpath()
    return path
}

/// The icon is dark, like the app: the side fill, a one-step lighter edge, Glim awake with its lamp in the accent.
func icon(_ size: Int) -> Canvas {
    let canvas = Canvas(size, size)
    let inset = (CGFloat(size) * 100 / 1024).rounded()
    let shape = CGRect(x: inset, y: inset, width: CGFloat(size) - 2 * inset, height: CGFloat(size) - 2 * inset)
    let path = squircle(shape)
    canvas.context.setShouldAntialias(true)
    canvas.context.setFillColor(colour(Swatch.side.dark))
    canvas.context.addPath(path)
    canvas.context.fillPath()
    canvas.context.setStrokeColor(colour(Swatch.control.dark))
    canvas.context.setLineWidth(max(1, CGFloat(size) / 256))
    canvas.context.addPath(path)
    canvas.context.strokePath()
    canvas.context.setShouldAntialias(false)

    let drawing = size < 32 ? Glim.iconSmall : Glim.icon
    let box = Glim.box(of: [drawing])
    let cell = max(1, size * 32 / 1024)
    let x = Int((shape.midX - CGFloat(box.width * cell) / 2).rounded(.down)) - box.column * cell
    let y = Int((shape.midY - CGFloat(box.height * cell) / 2).rounded(.down)) - box.row * cell
    canvas.draw(drawing, x: x, y: y, cell: cell) { colour(Glim.swatch($0).dark) }
    return canvas
}

func icons(into folder: String) {
    for (points, scale) in [(16, 1), (16, 2), (32, 1), (32, 2), (128, 1), (128, 2), (256, 1), (256, 2), (512, 1), (512, 2)] {
        let name = "icon_\(points)x\(points)" + (scale == 2 ? "@2x" : "") + ".png"
        icon(points * scale).save(folder + "/" + name)
    }
}

// MARK: Legibility

struct Ground {
    let fill: UInt32
    let dark: Bool
    let template: Bool
}

/// The menu bar's flat grey (dark and light) with the template image, then the sidebar's greys with the colours.
let grounds = [
    Ground(fill: 0x2A2A2C, dark: true, template: true), Ground(fill: 0xECECEC, dark: false, template: true),
    Ground(fill: Swatch.side.dark, dark: true, template: false), Ground(fill: Swatch.side.light, dark: false, template: false),
]

func ink(_ ink: Glim.Ink, on ground: Ground) -> CGColor {
    if ground.template {
        // The system draws a template image white on a dark bar and black on a light one; the accent stays coloured.
        if ink == .accent { return colour(Swatch.accent.value(dark: ground.dark)) }
        if ink == .glow { return colour(Swatch.accent.value(dark: ground.dark), ink.templateAlpha) }
        return colour(ground.dark ? 0xFFFFFF : 0x000000, ink.templateAlpha * 0.9)
    }
    return colour(Glim.swatch(ink).value(dark: ground.dark))
}

func legibility(to path: String) {
    let states = Glim.State.allCases.flatMap { state in Glim.frames(state) }
    let box = Glim.stateBox
    let slot = 24, gap = 8
    // 1x then 2x, side by side for each ground.
    let rowWidth = states.count * slot + gap + states.count * slot * 2
    let small = Canvas(rowWidth, grounds.count * slot * 2)
    for (index, ground) in grounds.enumerated() {
        let top = index * slot * 2
        small.fill(CGRect(x: 0, y: top, width: rowWidth, height: slot * 2), colour(ground.fill))
        for (column, drawing) in states.enumerated() {
            small.draw(drawing, x: column * slot + (slot - box.width) / 2 - box.column, y: top + (slot * 2 - box.height) / 2 - box.row, cell: 1) {
                ink($0, on: ground)
            }
            let x2 = states.count * slot + gap + column * slot * 2
            small.draw(drawing, x: x2 + (slot * 2 - box.width * 2) / 2 - box.column * 2, y: top + (slot * 2 - box.height * 2) / 2 - box.row * 2, cell: 2) {
                ink($0, on: ground)
            }
        }
    }
    small.save(path)
    // The same pixels, six times larger, nearest neighbour.
    let large = Canvas(small.width * 6, small.height * 6)
    large.context.interpolationQuality = .none
    // Undo the top-left flip: an image drawn into a flipped context comes out upside down.
    large.context.translateBy(x: 0, y: CGFloat(large.height))
    large.context.scaleBy(x: 1, y: -1)
    large.context.draw(small.image, in: CGRect(x: 0, y: 0, width: large.width, height: large.height))
    large.save(path.replacingOccurrences(of: ".png", with: "-6x.png"))
}

let arguments = CommandLine.arguments
guard arguments.count == 3 else {
    print("usage: glim icons <folder> | glim legibility <file.png>")
    exit(2)
}
switch arguments[1] {
case "icons": icons(into: arguments[2])
case "legibility": legibility(to: arguments[2])
default: print("unknown command \(arguments[1])"); exit(2)
}
