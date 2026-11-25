import AppKit

/// Claude finished planning (`ExitPlanMode`). The plan itself is in the transcript, rendered as markdown, so it
/// lives in one place and scrolls like any reply; the card asks the one question: build it, or keep planning.
final class PlanCard: NeedsYouCard {
    private let act: (CardAction) -> Void
    private var feedbackRow: ReplyRow!

    init(_ plan: PlanProposal, act: @escaping (CardAction) -> Void) {
        self.act = act
        super.init()

        addTitle("Claude has a plan ready", symbol: "list.bullet.clipboard.fill")
        let explanation = plan.markdown == nil
            ? "Claude finished planning but sent no plan text."
            : "The plan is above. Start building lets Claude change files; keep planning to send it your notes."
        addFull(WrappingLabel.make(explanation, TextStyle.callout, Theme.muted), after: Space.s)

        feedbackRow = ReplyRow(placeholder: "What should change? (optional)", button: "Send notes") { [weak self] text in
            self?.act(.keepPlanning(feedback: text))
        }
        addFull(feedbackRow, after: Space.l)

        let build = cardButton("Start building", shortcut: "⌘↩", kind: .primary, target: self, action: #selector(approve(_:)))
        build.keyEquivalent = "\r"
        build.keyEquivalentModifierMask = [.command]
        let flow = ButtonFlow()
        flow.set([cardButton("Keep planning…", target: self, action: #selector(keepPlanning(_:))), build])
        addFull(flow, after: Space.l)

        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel("Claude has a plan ready")
    }

    @objc private func approve(_ sender: Any?) { act(.approvePlan) }
    @objc private func keepPlanning(_ sender: Any?) {
        if feedbackRow.isHidden { feedbackRow.open() } else { act(.keepPlanning(feedback: feedbackRow.text)) }
    }
}
