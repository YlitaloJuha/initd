import AppKit

/// The live line at the end of the running turn, just above the composer: "Working for 24 s · Running make test".
/// The seconds count once a second; nothing else moves. With Reduce Motion on, the count steps every five seconds,
/// so the line is not ticking all the time. It goes when the turn ends: the turn's footer then has its time and cost.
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
        workingLine.show(WorkingLine.text(elapsed: elapsed, doing: doing))
        workingLine.isHidden = false
        guard workingTimer == nil else { return }
        // Shown whole steps of the turn's own clock, so every tick moves the count by one step.
        let timer = Timer(timeInterval: step, repeats: true) { [weak self] _ in self?.updateWorkingLine() }
        timer.tolerance = 0.1
        RunLoop.main.add(timer, forMode: .common)
        workingTimer = timer
    }
}

/// The working line: caption text in the muted colour, digits that keep their width as they count.
final class WorkingLineView: NSView {
    private let label = NSTextField(labelWithString: "")

    init() {
        super.init(frame: .zero)
        label.font = Theme.font(TextStyle.callout, tabular: true)
        label.textColor = Theme.muted
        label.lineBreakMode = .byTruncatingTail
        label.maximumNumberOfLines = 1
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        label.translatesAutoresizingMaskIntoConstraints = false
        addSubview(label)
        NSLayoutConstraint.activate([
            // On the transcript's text column, which sits `blockPadH` inside the composer's border.
            label.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Metric.blockPadH),
            label.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -Metric.blockPadH),
            label.topAnchor.constraint(equalTo: topAnchor),
            label.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        isHidden = true
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    func show(_ text: String) {
        guard label.stringValue != text else { return }
        label.stringValue = text
        setAccessibilityLabel(text)
    }

    var text: String { label.stringValue }
}
