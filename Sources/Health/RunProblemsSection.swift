import SwiftUI

/// The Problems tool window's part for runs: under each run that printed errors or warnings, a row per problem,
/// most recent run first. A row opens the file at the problem's line and column. Running the configuration again
/// starts its group over; its ✕ forgets it now.
struct RunProblemsSection: View {
    @ObservedObject var store = RunProblemStore.shared
    /// The rows shown under one run; the rest are counted.
    static let shownPerRun = 200

    var body: some View {
        ForEach(store.list.groups.filter { !$0.problems.isEmpty }) { group in
            header(group)
            ForEach(Array(group.problems.prefix(Self.shownPerRun).enumerated()), id: \.offset) { _, problem in
                RunProblemRow(problem: problem, source: group.title)
            }
            if group.problems.count > Self.shownPerRun {
                Text("\(group.problems.count - Self.shownPerRun) more not shown")
                    .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                    .padding(.leading, Metric.sidebarInset + Metric.indent)
                    .frame(minHeight: Metric.rowDense)
            }
        }
    }

    private func header(_ group: RunProblemGroup) -> some View {
        HStack(spacing: Space.m) {
            Icon("terminal").foregroundStyle(Color.themeMuted)
            Text(group.title).textStyle(TextStyle.body.weight(.semibold)).foregroundStyle(Color.themeText).lineLimit(1)
            Text(group.summary).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1)
            Spacer(minLength: Space.s)
            HeaderAction(symbol: "xmark", label: "Clear the problems from \(group.title)") { store.clear(configuration: group.id) }
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(minHeight: Metric.row)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("\(group.title): \(group.summary)")
    }
}

/// One error or warning: its mark, the file and line, and the message. A click opens the file there.
private struct RunProblemRow: View {
    let problem: Diagnostic
    let source: String

    private var place: String {
        "\((problem.path as NSString).lastPathComponent):\(problem.line)" + (problem.column.map { ":\($0)" } ?? "")
    }
    private var kind: String { problem.severity == .error ? "Error" : "Warning" }

    var body: some View {
        Button(action: open) {
            HStack(spacing: Space.m) {
                Icon(problem.severity == .error ? "xmark.circle" : "exclamationmark.triangle")
                    .foregroundStyle(problem.severity == .error ? Color.themeRemoved : Color.themeModified)
                Text(problem.message).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1).truncationMode(.tail)
                Text(place).textStyle(TextStyle.mono).foregroundStyle(Color.themeMuted).lineLimit(1).fixedSize()
                Spacer(minLength: 0)
            }
            .padding(.leading, Metric.sidebarInset + Metric.indent)
            .padding(.trailing, Metric.sidebarInset)
            .frame(minHeight: Metric.rowDense)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .flatRow()
        .tip(TipDetail(kind, lines: [problem.message, place], note: "From \(source)"))
        .accessibilityLabel("\(kind) in \(place): \(problem.message)")
        .accessibilityHint("Opens the file at this line")
    }

    private func open() {
        var info: [String: Any] = ["keep": true, "line": problem.line]
        if let column = problem.column { info["column"] = column }
        NotificationCenter.default.post(name: .openFile, object: URL(fileURLWithPath: problem.path), userInfo: info)
    }
}
