import SwiftUI

/// The Scripts section in the Files tab, between the changes and the tree: every script running now with its clock
/// and a Stop button, then the last few that ended with how long they took and whether they passed. Hidden while
/// nothing has run.
struct ScriptsList: View {
    @ObservedObject var runs: RunManager

    var body: some View {
        let list = runs.list
        if !list.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                SectionHeader(title: "Scripts", count: list.running.isEmpty ? nil : list.running.count) {
                    if !list.ended.isEmpty {
                        HeaderAction(symbol: "clear", label: "Clear finished scripts") { runs.clearEnded() }
                    }
                }
                // Only running rows change with time; the clock ticks just while one runs.
                TimelineView(.periodic(from: .now, by: list.running.isEmpty ? 3600 : 1)) { context in
                    VStack(spacing: 0) {
                        ForEach(list.runs) { run in
                            ScriptRow(run: run, now: context.date) { runs.stop(run.id) }
                        }
                    }
                }
                Hairline().padding(.top, Space.xs)
            }
        }
    }
}

/// One run, with the anatomy of a change row: a glyph in the icon column (▶ running, ✓ passed, ✗ failed, ■ stopped),
/// the label, what it was run with, and the time in the trailing column in monospaced digits.
private struct ScriptRow: View {
    let run: ScriptRun
    let now: Date
    var stop: () -> Void

    var body: some View {
        HStack(spacing: Metric.iconGap) {
            Image(systemName: StatusBarView.symbol(run))
                .font(.system(size: IconSize.small, weight: .semibold))
                .foregroundStyle(tint)
                .frame(width: IconSize.box)
                .accessibilityHidden(true)
            Text(run.label)
                .textStyle(TextStyle.body)
                .foregroundStyle(run.isRunning ? Color.themeText : .themeMuted)
                .lineLimit(1)
                .truncationMode(.middle)
                .layoutPriority(1)
            if !run.detail.isEmpty {
                Text(run.detail)
                    .textStyle(TextStyle.caption)
                    .foregroundStyle(Color.themeMuted)
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
            Spacer(minLength: Space.xs)
            Text(run.time(at: now))
                .monospacedDigit()
                .textStyle(TextStyle.callout)
                .foregroundStyle(run.isFailed ? Color.themeRemoved : .themeMuted)
                .lineLimit(1)
                .fixedSize()
            if run.isRunning {
                Button(action: stop) {
                    Image(systemName: "stop.fill")
                        .font(.system(size: IconSize.small))
                        .frame(width: Metric.headerAction, height: Metric.headerAction)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(Color.themeMuted)
                .tip("Stop \(run.label)")
                .intentMotion(.stop)
                .accessibilityLabel("Stop \(run.label)")
            } else {
                // The Stop button's slot stays, so every time sits in one column.
                Color.clear.frame(width: Metric.headerAction, height: Metric.headerAction)
            }
        }
        .padding(.leading, Metric.sidebarInset)
        .padding(.trailing, Metric.sidebarInset - (Metric.headerAction - IconSize.small) / 2)
        .frame(height: Metric.rowDense)
        .flatRow()
        .tip(run.spoken(at: now))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(run.spoken(at: now))
    }

    private var tint: Color {
        switch run.outcome {
        case nil: return .themeText
        case .passed: return .themeAdded
        case .failed: return .themeRemoved
        case .stopped: return .themeMuted
        }
    }
}

private extension ScriptRun {
    var isFailed: Bool {
        if case .failed = outcome { return true }
        return false
    }
}
