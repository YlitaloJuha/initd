import AppKit
import SwiftUI

/// Plays an intent button's motion (`Intent` and `IntentMotion` in Core say which button gets which) once per
/// press, and a shake when the app learns the action failed. Navigation and disclosure have no modifier and never
/// move. Reduce Motion stills everything.
///
///     Button("Push") { … }.intentMotion(.push)              // the whole button
///     Icon("arrow.up").intentMotion(.push)                   // or only its icon, inside the label
///     IntentFeedback.failed(.push)                           // the result came back: shake instead
extension Motion {
    /// `IntentMotion`'s sizes, from the tokens.
    static var intentSizes: IntentMotion.Sizes {
        IntentMotion.Sizes(press: Double(intentPress), pop: Double(intentPop), travel: Double(intentTravel), fly: Double(intentFly),
                           shake: Double(shakeTravel), shakeCount: shakeCount)
    }
}

extension Motion {
    /// `-intentSlow <factor>` stretches the intent motions for one launch, so a screen picture can catch one under way.
    static var intentSlowdown: Double { max(UserDefaults.standard.double(forKey: "intentSlow"), 1) }
}

extension Notification.Name {
    /// Posted with an `Intent`'s raw value as the object when that action failed: its buttons shake.
    static let intentFailed = Notification.Name("initd.intentFailed")
    /// The same for a press made by a launch action (`intentpress`): its buttons play their motion.
    static let intentPlayed = Notification.Name("initd.intentPlayed")
}

/// Where the app says how an intent ended, when it knows.
@MainActor
enum IntentFeedback {
    static func failed(_ intent: Intent) {
        NotificationCenter.default.post(name: .intentFailed, object: intent.rawValue)
    }

    /// As if its buttons were pressed: for pictures of the motion (`intentpress`).
    static func played(_ intent: Intent) {
        NotificationCenter.default.post(name: .intentPlayed, object: intent.rawValue)
    }
}

/// The pose of a motion at `progress`, as a transform about the view's centre.
struct IntentPoseEffect: GeometryEffect {
    let motion: IntentMotion
    var progress: CGFloat

    var animatableData: CGFloat {
        get { progress }
        set { progress = newValue }
    }

    func effectValue(size: CGSize) -> ProjectionTransform {
        let pose = motion.pose(at: Double(progress), sizes: Motion.intentSizes)
        let sx = CGFloat(pose.scale * pose.scaleX), sy = CGFloat(pose.scale)
        var transform = CGAffineTransform(translationX: size.width / 2 + CGFloat(pose.dx), y: size.height / 2 + CGFloat(pose.dy))
        transform = transform.scaledBy(x: sx, y: sy)
        transform = transform.translatedBy(x: -size.width / 2, y: -size.height / 2)
        return ProjectionTransform(transform)
    }
}

extension View {
    /// This view plays `intent`'s motion when pressed (a click on it, through to its button) and shakes when the
    /// intent is reported failed. Nothing moves while it is disabled or with Reduce Motion.
    func intentMotion(_ intent: Intent) -> some View {
        modifier(IntentMotionModifier(intent: intent))
    }

    /// Draws `motion` frozen at `progress`: for the `intentsheet` picture.
    func intentPose(_ motion: IntentMotion, at progress: CGFloat) -> some View {
        modifier(IntentPoseEffect(motion: motion, progress: progress))
    }
}

private struct IntentMotionModifier: ViewModifier {
    let intent: Intent
    @Environment(\.isEnabled) private var enabled
    @State private var motion: IntentMotion = .pop
    @State private var progress: CGFloat = 1

    func body(content: Content) -> some View {
        content
            .modifier(IntentPoseEffect(motion: motion, progress: progress))
            .simultaneousGesture(TapGesture().onEnded { if enabled { play(intent.motion) } })
            .onReceive(NotificationCenter.default.publisher(for: .intentFailed)) { note in
                if note.object as? String == intent.rawValue { play(.shake) }
            }
            .onReceive(NotificationCenter.default.publisher(for: .intentPlayed)) { note in
                if note.object as? String == intent.rawValue { play(intent.motion) }
            }
    }

    private func play(_ next: IntentMotion) {
        Tooltips.shared.note("intent \(intent.rawValue) \(next.rawValue)" + (Theme.reduceMotion ? " (still)" : "")) // in `-tipLog`
        guard !Theme.reduceMotion else { return }
        var still = Transaction()
        still.disablesAnimations = true
        withTransaction(still) {
            motion = next
            progress = 0
        }
        // The curve is in the pose itself (`IntentMotion`), so time runs straight through it.
        withAnimation(.linear(duration: (next == .shake ? Motion.shake : Motion.intent) * Motion.intentSlowdown)) { progress = 1 }
    }
}

/// The same motions on an AppKit view (the composer's send button, a text view's buttons): a keyframe animation on
/// its layer, from `IntentMotion`'s samples.
@MainActor
enum IntentAnimator {
    static func play(_ intent: Intent, on view: NSView) { play(intent.motion, on: view) }

    static func play(_ motion: IntentMotion, on view: NSView) {
        guard !Theme.reduceMotion else { return }
        view.wantsLayer = true
        guard let layer = view.layer else { return }
        let bounds = view.bounds
        let samples = motion.samples(16, sizes: Motion.intentSizes)
        // About the view's centre: AppKit layers turn about their corner, so the centre goes out and back again.
        let transforms = samples.map { pose -> NSValue in
            // The pose's y is down, as on screen; an unflipped layer's is up.
            let dy = view.isFlipped ? CGFloat(pose.dy) : -CGFloat(pose.dy)
            var t = CATransform3DMakeTranslation(bounds.midX + CGFloat(pose.dx), bounds.midY + dy, 0)
            t = CATransform3DScale(t, CGFloat(pose.scale * pose.scaleX), CGFloat(pose.scale), 1)
            t = CATransform3DTranslate(t, -bounds.midX, -bounds.midY, 0)
            return NSValue(caTransform3D: t)
        }
        let animation = CAKeyframeAnimation(keyPath: "transform")
        animation.values = transforms
        animation.duration = (motion == .shake ? Motion.shake : Motion.intent) * Motion.intentSlowdown
        animation.calculationMode = .linear
        layer.add(animation, forKey: "intent")
    }
}
