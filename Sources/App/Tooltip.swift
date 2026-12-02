import AppKit
import SwiftUI

/// What one tooltip shows: its words (`TipDetail`: a title, lines of detail, a note), the menu command's keys, and
/// detail that needs work to find out (git), loaded off the main thread once it shows and merged in when it comes.
struct TipContent {
    var detail: TipDetail
    var keys: [String] = []
    /// Runs off the main thread when the popover shows; its answer replaces `detail`. Nil answers change nothing.
    var load: (@Sendable () async -> TipDetail?)?
    /// Which part of the view the tip belongs to: a text view has one per range, each a control of its own.
    var part: String = ""
    /// What the popover points at, in the view's coordinates; the whole view when nil.
    var rect: NSRect?
}

/// Tooltips of our own: a short line and, when the control runs a menu command, that command's shortcut as
/// keycaps. The keys are read from the menu item with the same action, so a tooltip never names a shortcut the menu
/// does not have. A tip with detail (`TipDetail`'s lines and note) is drawn as a soft, rounded popover: the title,
/// the lines under it, the note last. Detail that needs git loads off the main thread and fills in as it arrives.
///
/// When they show is `TooltipTiming` (Core): a wind-up of rest on the control when cold, a short dwell while warm,
/// a short linger after the pointer leaves, and cold at once on any click, key or scroll. Every move on a control
/// restarts its wait, so passing over controls (or over icons that appear in a row as the pointer moves down a list)
/// shows nothing. `-tipLog <file>` writes each wait, show and hide with its time.
@MainActor
final class Tooltips {
    static let shared = Tooltips()

    private var panel: NSPanel?
    /// The tooltip waiting for the pointer to rest.
    private var pending: DispatchWorkItem?
    /// The hide after a shown tooltip's control was left.
    private var lingering: DispatchWorkItem?
    /// The view whose tooltip shows or waits; another view's exit does not hide it.
    private weak var owner: NSView?
    private var ownerPart = ""
    /// The view whose tooltip is on screen, lingering included.
    private weak var shownFor: NSView?
    private var shownPart = ""
    /// The detail loading for the tooltip on screen; cancelled when it goes.
    private var loading: Task<Void, Never>?
    private var timing = TooltipTiming()
    /// When the first tooltip's fade in ends (system uptime); fuller words loaded meanwhile wait for it.
    private var fadeEnds: TimeInterval = 0
    /// What each control's popover last loaded (git and the like), so coming back to it shows the full words at once
    /// instead of growing from the short ones again. Still loaded afresh every time, and updated if it changed.
    private var loaded: [LoadedKey: LoadedTip] = [:]
    private let log: FileHandle?

    private struct LoadedKey: Hashable {
        let view: ObjectIdentifier
        let part: String
        /// The words it opens with: when they change (another branch, a new count), what was loaded is out of date.
        let opening: TipDetail
        static func == (a: LoadedKey, b: LoadedKey) -> Bool { a.view == b.view && a.part == b.part && a.opening == b.opening }
        func hash(into hasher: inout Hasher) {
            hasher.combine(view)
            hasher.combine(part)
            hasher.combine(opening.title)
        }
    }

    private struct LoadedTip {
        /// Checked on use: an identifier can be reused by a new view once the old one is gone.
        weak var view: NSView?
        let detail: TipDetail
        let at: TimeInterval
    }

    /// How long a loaded popover is shown at once on coming back; after that it opens short and fills in again.
    private static let loadedFor: TimeInterval = 10 * 60
    private static let loadedLimit = 200

    private func cached(_ content: TipContent, over view: NSView) -> TipDetail? {
        let key = LoadedKey(view: ObjectIdentifier(view), part: content.part, opening: content.detail)
        guard let entry = loaded[key], entry.view === view, Self.now - entry.at < Self.loadedFor else { return nil }
        return entry.detail
    }

    private func remember(_ detail: TipDetail, for content: TipContent, over view: NSView) {
        if loaded.count >= Self.loadedLimit {
            loaded = loaded.filter { $0.value.view != nil && Self.now - $0.value.at < Self.loadedFor }
            if loaded.count >= Self.loadedLimit { loaded.removeAll() }
        }
        loaded[LoadedKey(view: ObjectIdentifier(view), part: content.part, opening: content.detail)] = LoadedTip(view: view, detail: detail, at: Self.now)
    }

    private init() {
        if let path = UserDefaults.standard.string(forKey: "tipLog") {
            FileManager.default.createFile(atPath: path, contents: nil)
            log = FileHandle(forWritingAtPath: path)
        } else {
            log = nil
        }
        // Always on, not only while a tooltip shows: a click just after one went must make it cold too.
        NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .keyDown, .scrollWheel]) { [weak self] event in
            self?.relax()
            return event
        }
    }

    private static var now: TimeInterval { ProcessInfo.processInfo.systemUptime }

    /// The keys of the menu command that runs `action`, as keycaps ("⇧", "⌘", "P"); empty when it has no shortcut.
    static func keys(for action: Selector) -> [String] {
        func find(_ menu: NSMenu?) -> NSMenuItem? {
            for item in menu?.items ?? [] {
                if item.action == action, !item.keyEquivalent.isEmpty { return item }
                if let found = find(item.submenu) { return found }
            }
            return nil
        }
        return find(NSApp.mainMenu).map(MainWindowController.keys(of:)) ?? []
    }

    /// The pointer entered, moved on, or left a control. Called for every move, so the wait counts from rest.
    func hovering(_ inside: Bool, view: NSView, text: String, keys: [String]) {
        hovering(inside, view: view, content: TipContent(detail: TipDetail(text: text), keys: keys))
    }

    /// The same with the whole content: detail, keys, what loads later and which part of the view it is.
    func hovering(_ inside: Bool, view: NSView, content: TipContent) {
        if inside {
            // Its tooltip is up: moving about on the control changes nothing (and coming back stops the linger).
            if shownFor === view, shownPart == content.part, panel?.isVisible == true {
                lingering?.cancel()
                lingering = nil
                owner = view
                ownerPart = content.part
                return
            }
            schedule(content, over: view)
        } else if owner === view, ownerPart == content.part || content.part.isEmpty {
            leave()
        }
    }

    /// Starts (or restarts) the wait for the pointer to rest on `view`.
    private func schedule(_ content: TipContent, over view: NSView) {
        guard !content.detail.title.isEmpty else { return }
        pending?.cancel()
        // A tooltip still lingering from the control before stays up until this one replaces it (or this control is
        // left too): no gap between them, and its hide must not drop this one's wait.
        lingering?.cancel()
        lingering = nil
        let delay = timing.delay(at: Self.now)
        // Once per control, not per move.
        if owner !== view || ownerPart != content.part { write(String(format: "wait %.2f %@", delay, content.detail.title)) }
        owner = view
        ownerPart = content.part
        let work = DispatchWorkItem { [weak self, weak view] in
            guard let self, let view, self.owner === view, self.ownerPart == content.part else { return }
            self.show(content, over: view)
        }
        pending = work
        DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
    }

    /// The pointer left its control: a waiting tooltip is dropped; a shown one stays `linger` longer, unless
    /// another control's tooltip takes its place first.
    private func leave() {
        pending?.cancel()
        pending = nil
        owner = nil
        ownerPart = ""
        guard panel?.isVisible == true, lingering == nil else { return }
        lingering?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.hide() }
        lingering = work
        DispatchQueue.main.asyncAfter(deadline: .now() + TooltipTiming.linger, execute: work)
    }

    /// Puts the tooltip away now; tooltips stay warm for a moment.
    func hide() {
        pending?.cancel()
        pending = nil
        lingering?.cancel()
        lingering = nil
        owner = nil
        ownerPart = ""
        loading?.cancel()
        loading = nil
        guard panel?.isVisible == true else { return }
        panel?.orderOut(nil)
        shownFor = nil
        shownPart = ""
        timing.hidden(at: Self.now)
        write("hide")
    }

    /// A click, a key or a scroll: the user is getting on with something else. Away, and cold at once.
    func relax() {
        let wasWarm = timing.isWarm(at: Self.now)
        hide()
        timing.relax()
        if wasWarm { write("relax") }
    }

    /// The popover on screen now, drawn to a PNG (`tiplive`): a floating panel is not in window pictures.
    func writePicture(to path: String) {
        guard let panel, panel.isVisible, let view = panel.contentView,
              let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
        write("picture " + path)
    }

    /// A line of its own in the `-tipLog` file (the `tipwalk` launch action marks its steps with it).
    func note(_ text: String) { write("· " + text) }

    private func write(_ event: String) {
        guard let log else { return }
        log.write(Data(String(format: "%.3f %@\n", Self.now, event).utf8))
    }

    private func show(_ content: TipContent, over view: NSView) {
        guard let window = view.window, window.isVisible else { return }
        let panel = self.panel ?? makePanel()
        self.panel = panel
        let anchor = window.convertToScreen(view.convert(content.rect ?? view.bounds, to: nil))
        // Only the first tooltip fades in; the next ones along a row of controls swap in at once.
        let cold = !timing.isWarm(at: Self.now) && !panel.isVisible
        let opening = content.load == nil ? content.detail : cached(content, over: view) ?? content.detail
        place(opening, keys: content.keys, in: panel, anchor: anchor, screen: (window.screen ?? NSScreen.main)?.visibleFrame ?? anchor)
        if cold, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            panel.alphaValue = 0
            panel.orderFront(nil)
            fadeEnds = Self.now + Motion.tooltipIn
            NSAnimationContext.runAnimationGroup { context in
                context.duration = Motion.tooltipIn
                context.allowsImplicitAnimation = true
                context.timingFunction = CAMediaTimingFunction(controlPoints: Float(Motion.easeOut.x1), Float(Motion.easeOut.y1),
                                                               Float(Motion.easeOut.x2), Float(Motion.easeOut.y2))
                panel.animator().alphaValue = 1
            }
        } else {
            panel.alphaValue = 1
            panel.orderFront(nil)
        }
        // It takes the place of one still lingering from the control before.
        lingering?.cancel()
        lingering = nil
        shownFor = view
        shownPart = content.part
        timing.shown()
        write("show " + content.detail.text.replacingOccurrences(of: "\n", with: " | "))
        loading?.cancel()
        loading = nil
        guard let load = content.load else { return }
        let part = content.part
        // Off the main thread: git and the like. The answer is drawn only if this tooltip is still the one up.
        loading = Task { [weak self, weak view] in
            let more = await Task.detached(priority: .userInitiated) { await load() }.value
            // Growing while it fades in made the first fade look choppy: the fuller words wait for the fade to end.
            if let self, case let left = self.fadeEnds - Self.now, left > 0 {
                try? await Task.sleep(nanoseconds: UInt64(left * 1_000_000_000))
            }
            guard !Task.isCancelled, let self, let view, let more else { return }
            self.remember(more, for: content, over: view)
            guard self.shownFor === view, self.shownPart == part, let panel = self.panel, panel.isVisible, more != opening else { return }
            self.place(more, keys: content.keys, in: panel, anchor: anchor, screen: (view.window?.screen ?? NSScreen.main)?.visibleFrame ?? anchor)
            self.write("fill " + more.text.replacingOccurrences(of: "\n", with: " | "))
        }
    }

    /// Draws `detail` in the panel and puts it by `anchor`: below, centred on it; above when there is no room below;
    /// always on the screen.
    private func place(_ detail: TipDetail, keys: [String], in panel: NSPanel, anchor: NSRect, screen: NSRect) {
        // The bubble and the words are separate views, kept for the panel's life: when the tooltip moves on to the
        // next control the bubble glides and resizes to it while the words cross-fade inside, so it never reads as
        // one tooltip going and another coming.
        let frame: TipFrame
        if let shown = panel.contentView as? TipFrame {
            frame = shown
        } else {
            frame = TipFrame()
            panel.contentView = frame
        }
        frame.appearance = Theme.appearance
        let moving = panel.isVisible && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        let size = frame.show(detail: detail, keys: keys, fading: moving)
        var origin = NSPoint(x: anchor.midX - size.width / 2, y: anchor.minY - Space.xs - size.height)
        if origin.y < screen.minY { origin.y = anchor.maxY + Space.xs }
        origin.x = min(max(origin.x, screen.minX + Space.xs), screen.maxX - size.width - Space.xs)
        let target = NSRect(origin: origin, size: size)
        guard moving, panel.frame != target else {
            panel.setFrame(target, display: true, animate: false)
            panel.invalidateShadow() // the shadow follows the new size at once rather than catching up
            return
        }
        NSAnimationContext.runAnimationGroup { context in
            context.duration = Motion.tooltipMove
            context.timingFunction = CAMediaTimingFunction(controlPoints: Float(Motion.easeOut.x1), Float(Motion.easeOut.y1),
                                                           Float(Motion.easeOut.x2), Float(Motion.easeOut.y2))
            panel.animator().setFrame(target, display: true)
        } completionHandler: { [weak panel] in
            panel?.invalidateShadow()
        }
    }

    private func makePanel() -> NSPanel {
        let panel = NSPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.level = .popUpMenu
        panel.ignoresMouseEvents = true
        panel.isReleasedWhenClosed = false
        // AppKit's own fade would play on every show; ours plays only on the first (`show`).
        panel.animationBehavior = .none
        panel.collectionBehavior = [.transient, .ignoresCycle, .fullScreenAuxiliary]
        return panel
    }
}

/// The panel's content: the bubble filling it, and the words centred on top. The bubble stretches with the panel
/// as it glides to the next control; the words are swapped with a short cross-fade.
private final class TipFrame: NSView {
    private let bubble = NSHostingView(rootView: TooltipBubble(isPlain: true))
    private let words = NSHostingView(rootView: TooltipView(detail: TipDetail(text: ""), keys: [], drawsBubble: false))

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        bubble.autoresizingMask = [.width, .height]
        words.wantsLayer = true
        words.autoresizingMask = [.minXMargin, .maxXMargin, .minYMargin, .maxYMargin]
        addSubview(bubble)
        addSubview(words)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    /// Puts in the new words and returns the size the panel should take.
    func show(detail: TipDetail, keys: [String], fading: Bool) -> NSSize {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if fading, let layer = words.layer {
            let fade = CATransition()
            fade.type = .fade
            fade.duration = Motion.tooltipMove
            layer.add(fade, forKey: "swap")
        }
        if bubble.rootView.isPlain != detail.isPlain { bubble.rootView = TooltipBubble(isPlain: detail.isPlain) }
        words.rootView = TooltipView(detail: detail, keys: keys, drawsBubble: false)
        words.layoutSubtreeIfNeeded()
        let size = words.fittingSize
        // Centred in the panel's size to come; while the panel is still on its way it stays centred in it.
        words.frame = NSRect(x: ((bounds.width - size.width) / 2).rounded(), y: ((bounds.height - size.height) / 2).rounded(),
                             width: size.width, height: size.height)
        CATransaction.commit()
        return size
    }

    override func resizeSubviews(withOldSize oldSize: NSSize) {
        super.resizeSubviews(withOldSize: oldSize)
        let size = words.frame.size
        words.setFrameOrigin(NSPoint(x: ((bounds.width - size.width) / 2).rounded(), y: ((bounds.height - size.height) / 2).rounded()))
    }
}

/// The tooltip's bubble on its own, filling whatever size it is given.
struct TooltipBubble: View {
    let isPlain: Bool

    var body: some View {
        if isPlain {
            RoundedRectangle(cornerRadius: Radius.l).fill(Color.themeRaised)
                .glassEdge(cornerRadius: Radius.l)
        } else {
            RoundedRectangle(cornerRadius: Radius.bubble, style: .continuous).fill(Color.themeRaised)
                .glassEdge(cornerRadius: Radius.bubble, style: .continuous)
        }
    }
}

/// What a tooltip shows. A plain one: the line, then the shortcut's keys, one keycap each. One with detail is a
/// popover: the title (semibold) with the keys beside it, the lines under it in `muted`, the note in `faint`, on a
/// softer, rounder bubble.
struct TooltipView: View {
    let detail: TipDetail
    let keys: [String]
    /// Off in the live panel, which draws its bubble apart so it can glide and resize (`TipFrame`).
    var drawsBubble = true

    init(detail: TipDetail, keys: [String], drawsBubble: Bool = true) {
        self.detail = detail
        self.keys = keys
        self.drawsBubble = drawsBubble
    }

    init(text: String, keys: [String]) {
        self.init(detail: TipDetail(text: text), keys: keys)
    }

    /// As wide as the widest line, up to `tooltipWidth`; a longer one wraps and the tooltip grows down.
    private var textWidth: CGFloat {
        // Detail lines draw with tabular digits, a touch wider than the measured font: measured with them too.
        func width(_ text: String, _ style: TextSpec) -> CGFloat {
            let font = Theme.font(style)
            let tabular = NSFont(descriptor: font.fontDescriptor.addingAttributes([.featureSettings: [[
                NSFontDescriptor.FeatureKey.typeIdentifier: kNumberSpacingType,
                NSFontDescriptor.FeatureKey.selectorIdentifier: kMonospacedNumbersSelector]]]), size: font.pointSize) ?? font
            return (text as NSString).size(withAttributes: [.font: tabular]).width
        }
        let widest = ([width(detail.title, detail.isPlain ? TextStyle.callout : TextStyle.callout.weight(.semibold))]
            + detail.lines.map { width($0, TextStyle.caption) } + [detail.note.map { width($0, TextStyle.caption) } ?? 0]).max() ?? 0
        return min(widest.rounded(.up) + 1, Metric.tooltipWidth)
    }

    var body: some View {
        if detail.isPlain {
            HStack(alignment: .firstTextBaseline, spacing: Space.m) {
                Text(detail.title)
                    .textStyle(TextStyle.callout)
                    .foregroundStyle(Color.themeText)
                    .frame(width: textWidth, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
                keycaps
            }
            .padding(.horizontal, Space.m)
            .padding(.vertical, Space.s)
            .background { if drawsBubble { TooltipBubble(isPlain: true) } }
            .fixedSize()
        } else {
            VStack(alignment: .leading, spacing: Space.xs) {
                HStack(alignment: .firstTextBaseline, spacing: Space.m) {
                    Text(detail.title)
                        .textStyle(TextStyle.callout.weight(.semibold))
                        .foregroundStyle(Color.themeStrong)
                        .frame(width: textWidth, alignment: .leading)
                        .fixedSize(horizontal: false, vertical: true)
                    keycaps
                }
                if !detail.lines.isEmpty {
                    VStack(alignment: .leading, spacing: Space.xxs) {
                        ForEach(detail.lines.indices, id: \.self) { index in
                            Text(detail.lines[index])
                                .textStyle(TextStyle.caption)
                                .foregroundStyle(Color.themeMuted)
                                .monospacedDigit()
                                .frame(width: textWidth, alignment: .leading)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
                if let note = detail.note {
                    Text(note)
                        .textStyle(TextStyle.caption)
                        .foregroundStyle(Color.themeFaint)
                        .frame(width: textWidth, alignment: .leading)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(.horizontal, Space.l)
            .padding(.vertical, Space.m)
            .background { if drawsBubble { TooltipBubble(isPlain: false) } }
            .fixedSize()
        }
    }

    @ViewBuilder private var keycaps: some View {
        if !keys.isEmpty {
            HStack(spacing: Space.xxs) {
                ForEach(keys.indices, id: \.self) { Kbd(keys[$0]) }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Shortcut " + keys.joined())
        }
    }
}

extension View {
    /// Our tooltip: `text` and, when `action` is a menu command with a shortcut, its keys as keycaps. Also read by
    /// VoiceOver as the control's help. A text of several lines is a popover: the first line its title.
    func tip(_ text: String, action: Selector? = nil) -> some View {
        modifier(TipModifier(detail: TipDetail(text: text), action: action, load: nil))
    }

    /// A detail popover: a title, lines and a note (`TipDetail`, worded in Core), the keys of `action`, and `load`
    /// for what needs work to find out (git): it runs off the main thread once the popover shows and fills it in.
    func tip(_ detail: TipDetail, action: Selector? = nil, load: (@Sendable () async -> TipDetail?)? = nil) -> some View {
        modifier(TipModifier(detail: detail, action: action, load: load))
    }
}

private struct TipModifier: ViewModifier {
    let detail: TipDetail
    let action: Selector?
    let load: (@Sendable () async -> TipDetail?)?
    @State private var anchor = AnchorBox()

    func body(content: Content) -> some View {
        content
            .background(MenuAnchor(box: anchor))
            // Every move, not only entering: the wait counts from the pointer resting (`TooltipTiming`).
            .onContinuousHover { phase in
                guard let view = anchor.view else { return }
                let inside: Bool
                switch phase {
                case .active: inside = true
                case .ended: inside = false
                }
                let keys = inside ? action.map(Tooltips.keys(for:)) ?? [] : []
                Tooltips.shared.hovering(inside, view: view, content: TipContent(detail: detail, keys: keys, load: load))
            }
            .accessibilityHint(detail.text)
    }
}

extension NSView {
    /// Our tooltip on an AppKit view: `text` and, when `action` is a menu command with a shortcut, its keys.
    /// Replaces the view's own `toolTip`.
    func addTip(_ text: String, action: Selector? = nil) {
        addTip(TipDetail(text: text), action: action)
    }

    /// A detail popover on an AppKit view, with `load` for what needs work to find out.
    func addTip(_ detail: TipDetail, action: Selector? = nil, load: (@Sendable () async -> TipDetail?)? = nil) {
        toolTip = nil
        subviews.compactMap { $0 as? TipZone }.forEach { $0.removeFromSuperview() }
        let zone = TipZone(detail: detail, action: action, load: load)
        zone.frame = bounds
        zone.autoresizingMask = [.width, .height]
        addSubview(zone)
        setAccessibilityHelp(detail.text)
    }
}

/// An invisible layer over a view that notices the pointer for `Tooltips` and lets every click through.
private final class TipZone: NSView {
    let detail: TipDetail
    let action: Selector?
    let load: (@Sendable () async -> TipDetail?)?

    init(detail: TipDetail, action: Selector?, load: (@Sendable () async -> TipDetail?)?) {
        self.detail = detail
        self.action = action
        self.load = load
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        // Moves too, so the wait counts from the pointer resting (`TooltipTiming`).
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .mouseMoved, .activeInActiveApp, .inVisibleRect], owner: self))
    }

    private var content: TipContent { TipContent(detail: detail, keys: action.map(Tooltips.keys(for:)) ?? [], load: load) }

    override func mouseEntered(with event: NSEvent) { Tooltips.shared.hovering(true, view: self, content: content) }
    override func mouseMoved(with event: NSEvent) { Tooltips.shared.hovering(true, view: self, content: content) }
    override func mouseExited(with event: NSEvent) { Tooltips.shared.hovering(false, view: self, content: TipContent(detail: detail)) }
}

extension NSAttributedString.Key {
    /// A detail popover on a run of text (`TextTips`): a `TipDetail` in a `TipBox`. Text views that carry it show
    /// our popover for the run under the pointer instead of AppKit's `toolTip`.
    static let tip = NSAttributedString.Key("initd.tip")
}

/// A `TipDetail` as an attribute value.
final class TipBox: NSObject {
    let detail: TipDetail
    init(_ detail: TipDetail) { self.detail = detail }
    override func isEqual(_ object: Any?) -> Bool { (object as? TipBox)?.detail == detail }
    override var hash: Int { detail.title.hashValue }
}

/// Our popovers for runs of text marked `.tip` in a text view. The view calls `moved` from `mouseMoved` and
/// `exited` from `mouseExited`; each run is a control of its own, so moving from one to the next swaps them.
@MainActor
enum TextTips {
    static func moved(_ event: NSEvent, in textView: NSTextView) {
        guard let (range, box) = run(at: event, in: textView), let layout = textView.layoutManager, let container = textView.textContainer else {
            Tooltips.shared.hovering(false, view: textView, content: TipContent(detail: TipDetail("")))
            return
        }
        let glyphs = layout.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
        var rect = layout.boundingRect(forGlyphRange: glyphs, in: container)
        rect.origin.x += textView.textContainerOrigin.x
        rect.origin.y += textView.textContainerOrigin.y
        Tooltips.shared.hovering(true, view: textView, content: TipContent(detail: box.detail, part: "\(range.location):\(range.length)", rect: rect))
    }

    static func exited(_ textView: NSTextView) {
        Tooltips.shared.hovering(false, view: textView, content: TipContent(detail: TipDetail("")))
    }

    private static func run(at event: NSEvent, in textView: NSTextView) -> (NSRange, TipBox)? {
        guard let layout = textView.layoutManager, let container = textView.textContainer, let storage = textView.textStorage, storage.length > 0 else { return nil }
        let point = textView.convert(event.locationInWindow, from: nil)
        let inContainer = NSPoint(x: point.x - textView.textContainerOrigin.x, y: point.y - textView.textContainerOrigin.y)
        let glyph = layout.glyphIndex(for: inContainer, in: container)
        guard layout.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: container).contains(inContainer) else { return nil }
        let character = layout.characterIndexForGlyph(at: glyph)
        guard character < storage.length else { return nil }
        var range = NSRange()
        guard let box = storage.attribute(.tip, at: character, longestEffectiveRange: &range, in: NSRange(location: 0, length: storage.length)) as? TipBox else { return nil }
        return (range, box)
    }
}
