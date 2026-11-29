import AppKit
import SwiftUI

/// The live line at the end of the running turn, just above the composer: Glim acting out what Claude is doing
/// (`Glim.Action`), then "Working for 24 s · Running make test"; while an answer waits, only "Waiting for you". The seconds count once a second. With Reduce Motion
/// on, Glim stands still and the count steps every five seconds, so the line is not ticking all the time. It goes
/// when the turn ends: the turn's footer then has its time and cost.
/// The words come from the stream (`WorkingLine`, set in +Stream and +Permissions).
extension ChatViewController {
    /// Shows, words and times the line for the conversation in front.
    func updateWorkingLine() {
        guard let conversation = current, conversation.isRunning, let started = conversation.transcript.turnStarted else {
            workingLine.isHidden = true
            workingTimer?.invalidate()
            workingTimer = nil
            return
        }
        let doing = conversation.stopRequested ? "Stopping" : conversation.doing ?? WorkingLine.thinking
        let step: TimeInterval = Theme.reduceMotion ? 5 : 1
        var elapsed = Date().timeIntervalSince(started)
        elapsed -= elapsed.truncatingRemainder(dividingBy: step)
        let shown = WorkingLine.shown(elapsed: elapsed, doing: doing, action: conversation.doing == nil ? .thinking : conversation.doingAction,
                                      waiting: conversation.pendingAnswer != nil && !conversation.stopRequested)
        workingLine.show(shown.text, action: shown.action)
        workingLine.isHidden = false
        guard workingTimer == nil else { return }
        // Shown whole steps of the turn's own clock, so every tick moves the count by one step.
        let timer = Timer(timeInterval: step, repeats: true) { [weak self] _ in self?.updateWorkingLine() }
        timer.tolerance = 0.1
        RunLoop.main.add(timer, forMode: .common)
        workingTimer = timer
    }
}

/// The working line: Glim acting out what Claude is doing, then caption text in the muted colour, digits that keep
/// their width as they count.
final class WorkingLineView: NSView {
    private let label = NSTextField(labelWithString: "")
    private let glim = WorkingGlimModel()

    init() {
        super.init(frame: .zero)
        label.font = Theme.font(TextStyle.callout, tabular: true)
        label.textColor = Theme.muted
        label.lineBreakMode = .byTruncatingTail
        label.maximumNumberOfLines = 1
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        label.translatesAutoresizingMaskIntoConstraints = false
        let figure = NSHostingView(rootView: WorkingGlim(model: glim))
        figure.translatesAutoresizingMaskIntoConstraints = false
        figure.setContentHuggingPriority(.required, for: .horizontal)
        addSubview(figure)
        addSubview(label)
        NSLayoutConstraint.activate([
            // On the transcript's text column, which sits `blockPadH` inside the composer's border.
            figure.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Metric.blockPadH),
            figure.topAnchor.constraint(equalTo: topAnchor),
            figure.bottomAnchor.constraint(equalTo: bottomAnchor),
            label.leadingAnchor.constraint(equalTo: figure.trailingAnchor, constant: Space.m),
            label.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -Metric.blockPadH),
            // Level with Glim's feet, where it stands on the line.
            label.lastBaselineAnchor.constraint(equalTo: figure.bottomAnchor, constant: -Space.xxs),
        ])
        isHidden = true
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func show(_ text: String, action: Glim.Action) {
        if glim.action != action { glim.action = action }
        guard label.stringValue != text else { return }
        label.stringValue = text
        setAccessibilityLabel(text)
    }

    var text: String { label.stringValue }
}

/// What Glim beside the working line acts out.
private final class WorkingGlimModel: ObservableObject {
    @Published var action: Glim.Action = .thinking
}

private struct WorkingGlim: View {
    @ObservedObject var model: WorkingGlimModel

    var body: some View {
        GlimActionView(action: model.action, cell: GlimCell.working)
    }
}
