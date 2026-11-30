import AppKit
import SwiftUI

/// Launch actions for detail popovers and intent motion: pictures of what hover and a press show, since neither can
/// be scripted with real input here.
extension MainWindowController {
    func detailsLaunchAction(_ name: String, _ argument: String) -> Bool {
        switch name {
        // "popsheet:<file.png>": detail popovers as they show (title, lines, note, keys), dark and light, at 2x.
        case "popsheet":
            Self.writePopSheet(to: argument)
        // "intentsheet:<file.png>": each intent's icon through its motion, frame by frame, and the failure shake.
        // Motion cannot be pictured; its frames can.
        case "intentsheet":
            Self.writeIntentSheet(to: argument)
        // "intentpress:<intent>[|fail]": plays that intent's motion (or its shake) on every button of it in view, as a
        // press would.
        case "intentpress":
            let parts = argument.split(separator: "|").map(String.init)
            guard let intent = parts.first.flatMap(Intent.init(rawValue:)) else { return true }
            // With `-intentSlow <factor>` the motion is slow enough for `shot.sh` to picture it under way.
            let failed = parts.count > 1 && parts[1] == "fail"
            // A moment later: a tool window opened by the action before has its buttons in view by then.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                if failed { IntentFeedback.failed(intent) } else { IntentFeedback.played(intent) }
            }
        // "tipload:<file>": the popovers that ask git (sync, changes, branch) for the repo in front, loaded as on
        // hover (off the main thread), written as text.
        case "tipload":
            guard let repo = files.repo else { return true }
            let status = self.status
            let sync = TipLoads.sync(repo: repo.url, ahead: status.ahead, behind: status.behind, hasUpstream: status.hasUpstream, branch: status.branch)
            let changes = TipLoads.changes(repo: repo.url, count: status.changes)
            let branch = TipLoads.branch(repo: repo.url, name: status.branch ?? "", base: TipDetail(status.branch ?? "Branch"))
            let file = files.changes.first.map { TipLoads.fileStatus(repo: repo.url, path: $0.path, letter: $0.status) }
            Task.detached {
                var out: [String] = []
                for load in [sync, changes, branch] + (file.map { [$0] } ?? []) {
                    out.append((await load()?.text ?? "nothing") + "\n")
                }
                try? out.joined(separator: "\n").write(toFile: argument, atomically: true, encoding: .utf8)
            }
        // "tiplive[:<file.png>]": the status bar's sync popover shown for real, over the window's bottom-right corner, through
        // `Tooltips` itself: the panel, its placing, and the commits filling in from git once they load.
        case "tiplive":
            guard let content = window?.contentView, let repo = files.repo else { return true }
            let status = self.status
            let corner = NSRect(x: content.bounds.maxX - Metric.tooltipWidth, y: content.bounds.minY, width: Metric.row, height: Metric.statusBar)
            let tip = TipContent(detail: TipText.sync(ahead: status.ahead, behind: status.behind, hasUpstream: status.hasUpstream, branch: status.branch),
                                 load: TipLoads.sync(repo: repo.url, ahead: status.ahead, behind: status.behind, hasUpstream: status.hasUpstream, branch: status.branch),
                                 part: "tiplive", rect: corner)
            Tooltips.shared.hovering(true, view: content, content: tip)
            // After the wind-up and the git answer: the panel as drawn, filled in.
            if !argument.isEmpty {
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { Tooltips.shared.writePicture(to: argument) }
            }
        default:
            return false
        }
        return true
    }

    private static func writePopSheet(to path: String) {
        let samples: [(TipDetail, [String])] = [
            (TipText.sync(ahead: 2, behind: 0, hasUpstream: true, branch: "main", toPush: ["Round cart totals to the cent", "Test the rounding"]), []),
            (TipText.turnCost(0.0123, durationMs: 21_400, inputTokens: 12_400, outputTokens: 820, cacheRead: 9_000, model: "claude-haiku-5-5", steps: 3), []),
            (TipText.fileStatus("M", staged: false, added: 2, removed: 0), []),
            (TipText.lineCounts(added: 42, removed: 7, files: 3), []),
            (TipText.checks(passed: 4, failed: 1, pending: 0, failing: ["lint"]), []),
            (TipText.review("CHANGES_REQUESTED", by: "ana"), []),
            (TipText.changes(3, staged: 1, untracked: 1), []),
            (TipDetail("Run demo", lines: ["npm test", "Last run passed in 4.2 s"]), Tooltips.keys(for: #selector(runConfiguration(_:)))),
            (TipDetail("Stop"), []),
        ]
        let column = VStack(alignment: .leading, spacing: Space.m) {
            ForEach(samples.indices, id: \.self) { TooltipView(detail: samples[$0].0, keys: samples[$0].1) }
        }
        let pair = HStack(alignment: .top, spacing: 0) {
            column.padding(Space.xl).background(Color.themeSide).environment(\.colorScheme, .dark)
            column.padding(Space.xl).background(Color.themeSide).environment(\.colorScheme, .light)
        }
        draw(pair.fixedSize(), to: path)
    }

    private static func writeIntentSheet(to path: String) {
        let steps: [CGFloat] = [0, 0.15, 0.3, 0.4, 0.55, 0.7, 0.85, 1]
        let rows: [(String, String, IntentMotion)] = Intent.allCases.map { ($0.rawValue, $0.symbol, $0.motion) } + [("failed push", Intent.push.symbol, .shake)]
        let sheet = VStack(alignment: .leading, spacing: Space.s) {
            ForEach(rows.indices, id: \.self) { index in
                let row = rows[index]
                HStack(spacing: Space.l) {
                    Text(row.0 + " · " + row.2.rawValue)
                        .textStyle(TextStyle.caption)
                        .foregroundStyle(Color.themeMuted)
                        .frame(width: Metric.tooltipWidth / 2, alignment: .leading)
                    ForEach(steps.indices, id: \.self) { step in
                        Icon(row.1)
                            .foregroundStyle(Color.themeText)
                            .intentPose(row.2, at: steps[step])
                            .frame(width: Metric.row, height: Metric.row)
                            .background(RoundedRectangle(cornerRadius: Radius.m).strokeBorder(Color.themeBorder, lineWidth: Stroke.hairline))
                    }
                }
            }
        }
        draw(sheet.padding(Space.xl).background(Color.themeSide).environment(\.colorScheme, .dark).fixedSize(), to: path)
    }

    private static func draw(_ view: some View, to path: String) {
        let host = NSHostingView(rootView: view)
        host.frame = NSRect(origin: .zero, size: host.fittingSize)
        let window = NSWindow(contentRect: host.frame, styleMask: .borderless, backing: .buffered, defer: false)
        window.contentView = host
        host.layoutSubtreeIfNeeded()
        guard let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { return }
        host.cacheDisplay(in: host.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }
}

extension Intent {
    /// The icon an intent's button usually carries, for the `intentsheet` picture.
    var symbol: String {
        switch self {
        case .commit: return "smallcircle.filled.circle"
        case .commitAndPush, .push: return "arrow.up"
        case .pull, .fetch: return "arrow.down"
        case .merge: return "arrow.triangle.merge"
        case .checkout, .createBranch: return "arrow.triangle.branch"
        case .run: return "play.fill"
        case .stop: return "stop.fill"
        case .send: return "arrow.up.circle.fill"
        case .approve, .answer: return "checkmark"
        case .createPullRequest: return "arrow.triangle.pull"
        case .review: return "sparkle"
        case .rollback: return "arrow.uturn.backward"
        }
    }
}
