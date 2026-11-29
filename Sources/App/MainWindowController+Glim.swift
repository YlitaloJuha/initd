import AppKit
import SwiftUI

/// Glim, the app's keeper, on the surfaces the window controller owns: the status bar's Claude slot (the menu bar item
/// is `Attention`, the session tabs read `ActivityModel`). Plus the launch actions that picture every state.
extension MainWindowController {
    /// Brings the status bar's Claude slot up to date from the conversation in front. Called from `syncNeedsYou`.
    func updateGlim() {
        let claude: StatusBarModel.ClaudeState?
        if let forced = attention.forcedState {
            claude = Self.claudeState(forced)
        } else if let conversation = chat.current {
            let entry = needsYou.entries[conversation.target.id]
            let state = Self.claudeState(Glim.state(entry?.state ?? .idle))
            let inView = main.overlay == nil && !main.conversationHidden
            claude = state == .waiting && !WorkingLine.statusSaysWaiting(conversationInView: inView) ? .waitingInView : state
        } else {
            claude = nil
        }
        if status.claude != claude { status.claude = claude }
    }

    private static func claudeState(_ state: Glim.State) -> StatusBarModel.ClaudeState {
        switch state {
        case .quiet: return .ready
        case .working: return .working
        case .needsYou: return .waiting
        case .ready: return .review
        case .failed: return .failed
        }
    }

    // MARK: Launch actions

    func glimLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        // "glim:quiet|working|needs|ready|failed" holds the menu bar item and the status bar on that state; "glim:off"
        // lets them follow the conversations again. Sidebar mixes come from "needs:…".
        case "glim":
            attention.forcedState = Self.glimState(argument)
            updateGlim()
        case "about":
            NSApp.sendAction(#selector(AppDelegate.showAbout(_:)), to: nil, from: nil)
        // "aboutsnap:<file.png>": the About window drawn into a PNG (for when the screen cannot be pictured).
        case "aboutsnap":
            NSApp.sendAction(#selector(AppDelegate.showAbout(_:)), to: nil, from: nil)
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
                guard let frame = AboutWindow.current?.contentView?.superview,
                      let rep = frame.bitmapImageRepForCachingDisplay(in: frame.bounds) else { return }
                frame.cacheDisplay(in: frame.bounds, to: rep)
                try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: argument))
            }
        // "glimsheet:<file.png>": every state and frame at every size, dark, light and in the menu bar's template ink,
        // at 2x; the same at 1x beside it as "<file>-1x.png".
        case "glimsheet":
            Self.writeGlimSheet(to: argument, scale: 2)
            Self.writeGlimSheet(to: argument.replacingOccurrences(of: ".png", with: "-1x.png"), scale: 1)
        // "glimactions:<file.png>": each action's loop and the hop, step by step with how many beats each holds, at
        // the working line's size, dark and light, at 2x. Motion cannot be pictured; its frames can.
        case "glimactions":
            Self.writeActionSheet(to: argument)
        // "glimmenubar:<file.png>": the menu bar item's own image for each state, on a flat dark and light bar, at 2x.
        // A status item does not show in window pictures, so this draws what the item holds.
        case "glimmenubar":
            writeMenuBarSheet(to: argument)
        // "iconsheet:<file.png>": every line icon of ours (`IconArt`) at 16 and 32 pt, dark and light, at 2x.
        case "iconsheet":
            Self.writeIconSheet(to: argument)
        // "tipsheet:<file.png>": a few tooltips as they show, keys read from the menu (hover can't be scripted).
        case "tipsheet":
            Self.writeTipSheet(to: argument)
        // "tipwalk": a scripted pass over three views through the tooltip code itself, with its real timers: passing
        // over (nothing shows), resting (the wind-up), along a row (dwell, no flicker), a short and a long gap, a
        // click (cold at once), passing while warm. With `-tipLog <file>` every wait, show and hide is written with
        // its time. It calls the hover handlers directly; no mouse events are made.
        case "tipwalk":
            walkTooltips()
        // "glimreport:<file>": what the menu bar item and the status bar show now, and whether the clock runs.
        case "glimreport":
            let lines = [
                "menu bar glim: " + attention.glimState.rawValue,
                "menu bar title: " + attention.menuBarTitle,
                "status bar: " + (status.claude.map { "\($0.glim.rawValue)" } ?? "none"),
                "clock running: \(GlimClock.shared.isRunning)",
                "still (reduce motion): \(GlimClock.shared.isStill)",
                "frame: \(GlimClock.shared.frame)",
            ]
            try? (lines.joined(separator: "\n") + "\n").write(toFile: argument, atomically: true, encoding: .utf8)
        default: return false
        }
        return true
    }

    /// The `tipwalk` script: what a pointer would do, as calls at set times from now.
    private func walkTooltips() {
        guard let content = window?.contentView else { return }
        // Three views of the window to hang tooltips on; the walk only needs distinct anchors.
        var views: [NSView] = []
        func collect(_ view: NSView) {
            for sub in view.subviews where views.count < 3 {
                if sub.frame.width > 20, sub.frame.height > 10, !sub.isHidden { views.append(sub) }
                collect(sub)
            }
        }
        collect(content)
        guard views.count == 3 else { return }
        let tips = Tooltips.shared
        func at(_ time: TimeInterval, _ step: @escaping () -> Void) { DispatchQueue.main.asyncAfter(deadline: .now() + time, execute: step) }
        func enter(_ view: Int, _ text: String, _ time: TimeInterval) { at(time) { tips.hovering(true, view: views[view], text: text, keys: []) } }
        func leave(_ view: Int, _ time: TimeInterval) { at(time) { tips.hovering(false, view: views[view], text: "", keys: []) } }
        func note(_ text: String, _ time: TimeInterval) { at(time) { tips.note(text) } }
        // A pointer moving across a view: a move every 30 ms, then out.
        func pass(_ view: Int, _ text: String, from: TimeInterval, to: TimeInterval) {
            for time in stride(from: from, to: to, by: 0.03) { enter(view, text, time) }
            leave(view, to)
        }
        note("pass over A, cold: nothing shows", 0)
        pass(0, "A", from: 0, to: 0.3)
        note("rest on B, cold: shows after the wind-up", 0.4)
        enter(1, "B", 0.4)
        leave(1, 1.2)
        note("on to C within B's linger: swaps after the dwell, no hide between", 1.25)
        enter(2, "C", 1.25)
        leave(2, 1.6)
        note("short gap, rest on D: still warm, the dwell", 1.9)
        enter(0, "D", 1.9)
        leave(0, 2.2)
        note("long gap, rest on E: cold again, the wind-up", 3.0)
        enter(1, "E", 3.0)
        note("click: away and cold at once", 3.7)
        at(3.7) { tips.relax() }
        note("rest on F just after the click: the wind-up", 3.75)
        enter(2, "F", 3.75)
        leave(2, 4.4)
        note("pass over G while warm: nothing shows", 4.6)
        pass(0, "G", from: 4.6, to: 4.8)
        note("done", 5.3)
    }

    private static func glimState(_ argument: String) -> Glim.State? {
        switch argument {
        case "quiet": return .quiet
        case "working": return .working
        case "needs", "needsYou": return .needsYou
        case "ready": return .ready
        case "failed": return .failed
        default: return nil
        }
    }

    // MARK: Review sheets

    /// Writes a bitmap drawn by `draw` (top-left origin, in points) at `scale` pixels per point.
    private static func writePNG(_ size: NSSize, scale: CGFloat, to path: String, draw: () -> Void) {
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(size.width * scale), pixelsHigh: Int(size.height * scale),
                                         bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                                         bytesPerRow: 0, bitsPerPixel: 0), let context = NSGraphicsContext(bitmapImageRep: rep) else { return }
        rep.size = size
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: context.cgContext, flipped: true)
        // The bitmap context counts pixels from the bottom: scale to points and flip to a top-left origin.
        context.cgContext.translateBy(x: 0, y: size.height * scale)
        context.cgContext.scaleBy(x: scale, y: -scale)
        NSGraphicsContext.current?.imageInterpolation = .none
        draw()
        NSGraphicsContext.restoreGraphicsState()
        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }

    private static func label(_ text: String, at point: NSPoint, colour: NSColor) {
        (text as NSString).draw(at: point, withAttributes: Theme.attributes(TextStyle.caption, color: colour))
    }

    /// One row per action and the hop, one column per step, dark on the left half and light on the right.
    private static func writeActionSheet(to path: String) {
        let rows: [(String, [Glim.Step])] = Glim.Action.allCases.map { ($0.rawValue, Glim.loop($0)) } + [("hop (once)", Glim.hop)]
        let cell = GlimCell.working
        let box = Glim.stateBox
        let figure = NSSize(width: box.width * cell, height: box.height * cell)
        let slot = figure.width + CGFloat(Space.x3)
        let rowHeight = figure.height + CGFloat(Space.x3)
        let left: CGFloat = 110, top: CGFloat = 32
        let steps = rows.map(\.1.count).max() ?? 1
        let half = left + slot * CGFloat(steps)
        let size = NSSize(width: half * 2, height: top + rowHeight * CGFloat(rows.count))
        writePNG(size, scale: 2, to: path) {
            for (side, dark) in [(0, true), (1, false)] {
                let appearance = NSAppearance(named: dark ? .darkAqua : .aqua)!
                appearance.performAsCurrentDrawingAppearance {
                    let x0 = half * CGFloat(side)
                    Theme.background.setFill()
                    NSRect(x: x0, y: 0, width: half, height: size.height).fill()
                    label(dark ? "Dark" : "Light", at: NSPoint(x: x0 + Space.m, y: Space.m), colour: Theme.text)
                    for (index, row) in rows.enumerated() {
                        let y = top + rowHeight * CGFloat(index)
                        label(row.0, at: NSPoint(x: x0 + Space.m, y: y + figure.height / 2 - Space.m), colour: Theme.muted)
                        for (column, step) in row.1.enumerated() {
                            let image = Glim.image(step.drawing, box: box, cell: cell, look: dark ? .dark : .light)
                            let x = x0 + left + slot * CGFloat(column)
                            image.draw(in: NSRect(origin: NSPoint(x: x, y: y), size: figure))
                            label("×\(step.ticks)", at: NSPoint(x: x + figure.width + Space.xxs, y: y + figure.height - Space.l), colour: Theme.faint)
                        }
                    }
                }
            }
        }
    }

    /// One band per look (dark, light, the template on a dark and on a light menu bar), one row per size, one column
    /// per state and frame.
    private static func writeGlimSheet(to path: String, scale: CGFloat) {
        let columns: [(Glim.State, Int, String)] = Glim.State.allCases.flatMap { state in
            Glim.frames(state).indices.map { (state, $0, Glim.frames(state).count > 1 ? "\(state.rawValue) \($0 + 1)" : state.rawValue) }
        }
        let cells = [GlimCell.small, 2, GlimCell.empty, GlimCell.about]
        let box = Glim.stateBox
        let slot = CGFloat(box.width * GlimCell.about) + CGFloat(Space.x3)
        let left: CGFloat = 140, top: CGFloat = 28
        let rowHeights = cells.map { CGFloat(box.height * $0) + CGFloat(Space.xl) }
        let band = rowHeights.reduce(0, +) + CGFloat(Space.xl)
        let looks: [(String, Bool, Bool)] = [("Dark", true, false), ("Light", false, false), ("Menu bar, dark", true, true), ("Menu bar, light", false, true)]
        let size = NSSize(width: left + slot * CGFloat(columns.count), height: top + band * CGFloat(looks.count))
        writePNG(size, scale: scale, to: path) {
            for (index, look) in looks.enumerated() {
                let appearance = NSAppearance(named: look.1 ? .darkAqua : .aqua)!
                appearance.performAsCurrentDrawingAppearance {
                    let y0 = top + band * CGFloat(index)
                    // The template's ground is a flat menu-bar grey; the others sit on the sidebar's fill.
                    (look.2 ? NSColor(white: look.1 ? 0.165 : 0.925, alpha: 1) : Theme.side).setFill()
                    NSRect(x: 0, y: y0, width: size.width, height: band).fill()
                    label(look.0, at: NSPoint(x: Space.m, y: y0 + Space.m), colour: Theme.text)
                    var y = y0 + CGFloat(Space.m)
                    for (row, cell) in cells.enumerated() {
                        label("\(cell) pt per cell", at: NSPoint(x: Space.m, y: y + Space.x3), colour: Theme.muted)
                        for (column, entry) in columns.enumerated() {
                            let image: NSImage
                            if look.2 {
                                image = Glim.isTemplate(entry.0) ? tinted(Glim.image(entry.0, frame: entry.1, cell: cell, look: .template), dark: look.1)
                                    : scaled(Glim.menuBarImage(entry.0, frame: entry.1), cell: cell)
                            } else {
                                image = Glim.image(entry.0, frame: entry.1, cell: cell, look: look.1 ? .dark : .light)
                            }
                            let x = left + slot * CGFloat(column) + ((slot - image.size.width) / 2).rounded(.down)
                            image.draw(in: NSRect(x: x, y: y, width: image.size.width, height: image.size.height), from: .zero, operation: .sourceOver,
                                       fraction: 1, respectFlipped: true, hints: [.interpolation: NSImageInterpolation.none.rawValue])
                        }
                        y += rowHeights[row]
                    }
                }
            }
            NSAppearance(named: .darkAqua)!.performAsCurrentDrawingAppearance {
                Theme.background.setFill()
                NSRect(x: 0, y: 0, width: size.width, height: top).fill()
                for (column, entry) in columns.enumerated() {
                    label(entry.2, at: NSPoint(x: left + slot * CGFloat(column), y: Space.s), colour: Theme.muted)
                }
            }
        }
    }

    /// Every icon in `IconArt`, named, in the muted ink at 16 pt and the text ink at 32 pt, on the sidebar's fill in
    /// each appearance.
    private static func writeIconSheet(to path: String) {
        let names = IconArt.Name.allCases
        let slot: CGFloat = 76, top: CGFloat = 24, band: CGFloat = 96
        let size = NSSize(width: slot * CGFloat(names.count) / 2 + Space.xl, height: top + band * 4)
        writePNG(size, scale: 2, to: path) {
            for (index, dark) in [true, false].enumerated() {
                NSAppearance(named: dark ? .darkAqua : .aqua)!.performAsCurrentDrawingAppearance {
                    let y0 = top + band * 2 * CGFloat(index)
                    Theme.side.setFill()
                    NSRect(x: 0, y: y0 - top, width: size.width, height: band * 2 + top).fill()
                    label(dark ? "Dark" : "Light", at: NSPoint(x: Space.m, y: y0 - top + Space.xs), colour: Theme.text)
                    for (i, name) in names.enumerated() {
                        let x = Space.xl + slot * CGFloat(i % (names.count / 2 + names.count % 2))
                        let y = y0 + band * CGFloat(i / (names.count / 2 + names.count % 2))
                        for (offset, side, ink) in [(CGFloat(0), IconSize.box, Theme.muted), (IconSize.box + Space.m, IconSize.box * 2, Theme.text)] {
                            let rect = NSRect(x: x + offset, y: y, width: side, height: side)
                            // Tinted inside a layer of its own, so the ink covers the icon and not the ground.
                            let context = NSGraphicsContext.current?.cgContext
                            context?.beginTransparencyLayer(in: rect, auxiliaryInfo: nil)
                            Icons.image(name, size: side).draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
                            ink.set()
                            rect.fill(using: .sourceAtop)
                            context?.endTransparencyLayer()
                        }
                        label(name.rawValue, at: NSPoint(x: x, y: y + IconSize.box * 2 + Space.xs), colour: Theme.muted)
                    }
                }
            }
        }
    }

    /// Tooltips of ours, stacked, each drawn by its own view in an offscreen window, dark and light side by side.
    private static func writeTipSheet(to path: String) {
        let samples: [(String, Selector?)] = [
            ("New session", #selector(newSession(_:))),
            ("Pull requests that involve you", #selector(showPullRequests(_:))),
            ("Show or hide the sidebar", #selector(toggleSidebarPane(_:))),
            (ToolWindow.files.title, toggleAction(for: .files)), // a tool-window strip button
            (ToolWindow.changes.title, toggleAction(for: .changes)),
            ("Claude reviews the diff, writes the messages and commits. Nothing is pushed.", #selector(commitChanges(_:))),
            ("A session in another repo needs you", nil),
        ]
        let stack = VStack(alignment: .leading, spacing: Space.m) {
            ForEach(samples.indices, id: \.self) { index in
                TooltipView(text: samples[index].0, keys: samples[index].1.map(Tooltips.keys(for:)) ?? [])
            }
        }
        let pair = HStack(alignment: .top, spacing: 0) {
            stack.padding(Space.xl).background(Color.themeSide).environment(\.colorScheme, .dark)
            stack.padding(Space.xl).background(Color.themeSide).environment(\.colorScheme, .light)
        }
        let host = NSHostingView(rootView: pair.fixedSize())
        host.frame = NSRect(origin: .zero, size: host.fittingSize)
        let window = NSWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
        window.contentView = host
        host.layoutSubtreeIfNeeded()
        guard let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { return }
        host.cacheDisplay(in: host.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }

    /// A template image in the ink the system would give it on a dark or light bar.
    private static func tinted(_ image: NSImage, dark: Bool) -> NSImage {
        NSImage(size: image.size, flipped: false) { rect in
            image.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: [.interpolation: NSImageInterpolation.none.rawValue])
            (dark ? NSColor.white : NSColor.black).withAlphaComponent(0.9).set()
            rect.fill(using: .sourceIn)
            return true
        }
    }

    /// The needs-you menu bar image at a larger cell, nearest neighbour.
    private static func scaled(_ image: NSImage, cell: Int) -> NSImage {
        let size = NSSize(width: image.size.width * CGFloat(cell), height: image.size.height * CGFloat(cell))
        return NSImage(size: size, flipped: false) { rect in
            NSGraphicsContext.current?.imageInterpolation = .none
            image.draw(in: rect)
            return true
        }
    }

    /// The real menu bar item's image for each state, as `Attention` sets it, on flat dark and light bars.
    private func writeMenuBarSheet(to path: String) {
        let saved = attention.forcedState
        var pictures: [(Glim.State, NSBitmapImageRep, NSBitmapImageRep)] = []
        for state in Glim.State.allCases {
            attention.forcedState = state
            if let dark = attention.menuBarPicture(dark: true, scale: 2), let light = attention.menuBarPicture(dark: false, scale: 2) {
                pictures.append((state, dark, light))
            }
        }
        attention.forcedState = saved
        guard let first = pictures.first?.1 else { return }
        let cellSize = first.size
        let size = NSSize(width: 100 + cellSize.width * 2 + CGFloat(Space.m), height: (cellSize.height + CGFloat(Space.xs)) * CGFloat(pictures.count))
        Self.writePNG(size, scale: 2, to: path) {
            NSAppearance(named: .darkAqua)!.performAsCurrentDrawingAppearance {
                Theme.background.setFill()
                NSRect(origin: .zero, size: size).fill()
                for (index, picture) in pictures.enumerated() {
                    let y = (cellSize.height + CGFloat(Space.xs)) * CGFloat(index)
                    Self.label(picture.0.rawValue, at: NSPoint(x: Space.m, y: y + Space.xs), colour: Theme.text)
                    picture.1.draw(in: NSRect(x: 100, y: y, width: cellSize.width, height: cellSize.height), from: .zero, operation: .sourceOver,
                                   fraction: 1, respectFlipped: true, hints: [.interpolation: NSImageInterpolation.none.rawValue])
                    picture.2.draw(in: NSRect(x: 100 + cellSize.width + CGFloat(Space.m), y: y, width: cellSize.width, height: cellSize.height),
                                   from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true,
                                   hints: [.interpolation: NSImageInterpolation.none.rawValue])
                }
            }
        }
    }
}
