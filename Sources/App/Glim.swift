import AppKit
import Combine
import SwiftUI

/// The sizes Glim is drawn at, in pixels per cell of its drawing (one cell is one point). Whole numbers only, so
/// every cell lands on whole pixels at 1x and 2x.
enum GlimCell {
    /// Status bar, sidebar rows, the menu bar: one point per cell, 13 × 15 pt.
    static let small = 1
    /// Beside the working line, acting out what Claude is doing: big enough for its eyes to move.
    static let working = 2
    /// The empty conversation.
    static let empty = 3
    /// The About window.
    static let about = 6
}

/// Draws Glim (the drawings in `Sources/Core/GlimArt.swift`) into images: crisp, one flat rectangle per cell, colours
/// only from `Theme`. Images are cached; asking twice costs a dictionary lookup.
extension Glim {
    /// How an image is coloured.
    enum Look: Hashable {
        /// The theme's colours for the dark or light appearance.
        case dark, light
        /// Alpha only, for the menu bar: the system draws it black or white. A drawing with accent pixels (needs you)
        /// is drawn by `menuBarImage` instead, so the accent survives.
        case template

        /// The look for a SwiftUI colour scheme.
        static func of(_ scheme: ColorScheme) -> Look { scheme == .dark ? .dark : .light }
    }

    /// The theme colour for each ink. `Glim.swatch` names the same values for the icon script.
    static func colour(_ ink: Ink) -> NSColor {
        switch ink {
        case .body: return Theme.text
        case .lampOff: return Theme.indentGuide
        case .lampOn: return Theme.strong
        case .lampDim: return Theme.faint
        case .accent: return Theme.accent
        case .glow: return Theme.accentBorder
        case .fault: return Theme.removed
        }
    }

    private struct Key: Hashable {
        let rows: [String]
        let cell: Int
        let look: Look
    }

    private static var cache: [Key: NSImage] = [:]

    /// One frame of a state. Every state is cropped to the same box, so swapping states never moves the figure.
    static func image(_ state: State, frame: Int = 0, cell: Int = GlimCell.small, look: Look) -> NSImage {
        let frames = frames(state)
        return image(frames[frame % frames.count], box: stateBox, cell: cell, look: look)
    }

    /// Any drawing, cropped to `box`, as an image with a 1x and a 2x bitmap so it stays pixel-exact on both.
    static func image(_ drawing: Drawing, box: Box, cell: Int, look: Look) -> NSImage {
        let key = Key(rows: drawing.rows, cell: cell, look: look)
        if let cached = cache[key] { return cached }
        let size = NSSize(width: box.width * cell, height: box.height * cell)
        let image = NSImage(size: size)
        for scale in [1, 2] {
            if let rep = bitmap(drawing, box: box, cell: cell * scale, look: look) {
                rep.size = size
                image.addRepresentation(rep)
            }
        }
        image.isTemplate = look == .template
        cache[key] = image
        return image
    }

    /// The menu bar image for needs you: the figure in the menu bar's own ink (white on a dark bar, black on a light
    /// one), the accent kept. Drawn when the bar draws it, so it follows the bar's appearance as it changes.
    static func menuBarImage(_ state: State, frame: Int = 0) -> NSImage {
        let frames = frames(state)
        let drawing = frames[frame % frames.count]
        let box = stateBox
        return NSImage(size: NSSize(width: box.width, height: box.height), flipped: true) { _ in
            let dark = NSAppearance.currentDrawing().bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            let ink = dark ? NSColor.white : NSColor.black
            NSGraphicsContext.current?.shouldAntialias = false
            for pixel in drawing.pixels where pixel.ink != .glow {
                let colour = pixel.ink == .accent ? Theme.accent : ink.withAlphaComponent(pixel.ink.templateAlpha)
                colour.setFill()
                NSRect(x: pixel.column - box.column, y: pixel.row - box.row, width: 1, height: 1).fill()
            }
            return true
        }
    }

    /// Whether the menu bar can show this state as a template image (everything but the accent).
    static func isTemplate(_ state: State) -> Bool { !usesAccent(state) }

    private static func bitmap(_ drawing: Drawing, box: Box, cell: Int, look: Look) -> NSBitmapImageRep? {
        let width = box.width * cell, height = box.height * cell
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width, pixelsHigh: height, bitsPerSample: 8, samplesPerPixel: 4,
                                         hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
              let context = NSGraphicsContext(bitmapImageRep: rep) else { return nil }
        let appearance = NSAppearance(named: look == .light ? .aqua : .darkAqua) ?? NSAppearance.currentDrawing()
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = context
        context.shouldAntialias = false
        context.imageInterpolation = .none
        appearance.performAsCurrentDrawingAppearance {
            for pixel in drawing.pixels {
                // The glow needs room: at one pixel per cell it only blurs the lamp's edge.
                if pixel.ink == .glow, cell < Glim.glowFromCell { continue }
                let colour = look == .template ? NSColor.black.withAlphaComponent(pixel.ink.templateAlpha) : Glim.colour(pixel.ink)
                colour.setFill()
                // Bitmap rows count from the bottom; the drawing's from the top.
                let row = pixel.row - box.row, column = pixel.column - box.column
                NSRect(x: column * cell, y: height - (row + 1) * cell, width: cell, height: cell).fill()
            }
        }
        NSGraphicsContext.restoreGraphicsState()
        return rep
    }
}

/// The one clock every animated Glim follows: the menu bar, the status bar and every sidebar row step together, and
/// there is no timer at all while nothing animates. A surface calls `start()` when it begins showing the working
/// loop and `stop()` when it stops. With Reduce Motion on, the clock stays still and everyone shows frame 0.
final class GlimClock: ObservableObject {
    static let shared = GlimClock()

    /// The frame to show now: 0, 1, 0, 1…
    @Published private(set) var frame = 0

    private var users = 0
    private var timer: Timer?
    /// `-glimLog <file>` writes each tick (and start and stop) with its time, to check the timing without watching.
    private let log: FileHandle?

    private init() {
        if let path = UserDefaults.standard.string(forKey: "glimLog") {
            FileManager.default.createFile(atPath: path, contents: nil)
            log = FileHandle(forWritingAtPath: path)
        } else {
            log = nil
        }
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil,
                                                          queue: .main) { [weak self] _ in self?.update() }
    }

    /// True when the loop should stand still: Reduce Motion, or `-glimStill YES` to picture it.
    var isStill: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion || UserDefaults.standard.bool(forKey: "glimStill") }

    /// Whether the timer runs now (for reports).
    var isRunning: Bool { timer != nil }

    func start() {
        users += 1
        update()
    }

    func stop() {
        users = max(0, users - 1)
        update()
    }

    private func update() {
        let run = users > 0 && !isStill
        if run, timer == nil {
            write("start")
            let timer = Timer(timeInterval: Glim.frameDuration, repeats: true) { [weak self] _ in
                guard let self else { return }
                self.frame = (self.frame + 1) % 2
                self.write("frame \(self.frame)")
            }
            timer.tolerance = Glim.frameDuration / 10
            // Common modes, so the menu bar item keeps breathing while its menu is open.
            RunLoop.main.add(timer, forMode: .common)
            self.timer = timer
        } else if !run, let timer {
            timer.invalidate()
            self.timer = nil
            write("stop")
            if frame != 0 { frame = 0 }
        }
    }

    private func write(_ event: String) {
        guard let log else { return }
        log.write(Data(String(format: "%.3f %@\n", Date().timeIntervalSince1970, event).data(using: .utf8) ?? Data()))
    }
}

/// Glim in a SwiftUI view, in the view's appearance. The working loop follows `GlimClock`; other states are still,
/// except that a turn finishing well (the state becoming ready) plays two little hops (`Glim.hop`) first.
/// Decoration: it is hidden from VoiceOver, so give the element around it the words.
struct GlimView: View {
    let state: Glim.State
    var cell = GlimCell.small
    /// When the hop started, while it plays.
    @State private var hopStart: Date?

    var body: some View {
        Group {
            if let hopStart {
                TimelineView(.periodic(from: hopStart, by: Glim.tick)) { context in
                    GlimDrawingFrame(drawing: Glim.drawing(once: Glim.hop, at: Int(context.date.timeIntervalSince(hopStart) / Glim.tick)), cell: cell)
                }
            } else if state == .working {
                AnimatedGlim(state: state, cell: cell)
            } else {
                GlimFrame(state: state, frame: 0, cell: cell)
            }
        }
        .onChange(of: state) { _, new in
            guard new == .ready, !GlimClock.shared.isStill else { return }
            let start = Date()
            hopStart = start
            DispatchQueue.main.asyncAfter(deadline: .now() + Double(Glim.length(of: Glim.hop)) * Glim.tick) {
                if hopStart == start { hopStart = nil }
            }
        }
        .accessibilityHidden(true)
    }
}

/// Glim acting out what Claude is doing (`Glim.Action`), beside the working line. Every loop counts in the same
/// beat (`Glim.tick`) from a shared start, and runs only while it shows; with Reduce Motion it stands still on the
/// loop's first drawing. Hidden from VoiceOver: the working line says the same in words.
struct GlimActionView: View {
    let action: Glim.Action
    var cell = GlimCell.small

    var body: some View {
        Group {
            if GlimClock.shared.isStill {
                GlimDrawingFrame(drawing: Glim.loop(action)[0].drawing, cell: cell)
            } else {
                TimelineView(.periodic(from: .distantPast, by: Glim.tick)) { context in
                    let tick = Int(context.date.timeIntervalSinceReferenceDate / Glim.tick)
                    GlimDrawingFrame(drawing: Glim.drawing(in: Glim.loop(action), at: tick), cell: cell)
                }
            }
        }
        .accessibilityHidden(true)
    }
}

/// One drawing in the states' box, so moving between states and actions never moves the figure.
private struct GlimDrawingFrame: View {
    let drawing: Glim.Drawing
    let cell: Int
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let image = Glim.image(drawing, box: Glim.stateBox, cell: cell, look: .of(scheme))
        Image(nsImage: image)
            .interpolation(.none)
            .frame(width: image.size.width, height: image.size.height)
    }
}

/// Any drawing (the app icon's, in the About window) at a size, in the view's appearance.
struct GlimDrawingView: View {
    let drawing: Glim.Drawing
    let cell: Int
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let image = Glim.image(drawing, box: Glim.box(of: [drawing]), cell: cell, look: .of(scheme))
        Image(nsImage: image)
            .interpolation(.none)
            .frame(width: image.size.width, height: image.size.height)
            .accessibilityHidden(true)
    }
}

private struct GlimFrame: View {
    let state: Glim.State
    let frame: Int
    let cell: Int
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let image = Glim.image(state, frame: frame, cell: cell, look: .of(scheme))
        Image(nsImage: image)
            .interpolation(.none)
            .frame(width: image.size.width, height: image.size.height)
    }
}

/// Only this view watches the clock, so a tick redraws the animated figures and nothing else.
private struct AnimatedGlim: View {
    let state: Glim.State
    let cell: Int
    @ObservedObject private var clock = GlimClock.shared

    var body: some View {
        GlimFrame(state: state, frame: clock.frame, cell: cell)
            .onAppear { clock.start() }
            .onDisappear { clock.stop() }
    }
}
