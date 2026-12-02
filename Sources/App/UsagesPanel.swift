import SwiftUI

/// The Usages tool window's state: the last search (⌥F7) and the line picked in it. Go ▸ Next Usage and Previous
/// Usage (⌥⌘↓, ⌥⌘↑) walk the lines from the keyboard while the list stays where it is.
final class UsagesModel: ObservableObject {
    @Published private(set) var report: UsageReport?
    /// The name being searched for, while git runs.
    @Published private(set) var searching: String?
    /// The line last opened, an index into `hits`.
    @Published private(set) var picked: Int?
    @Published var folded: Set<String> = []

    /// Opens a line in the editor (the window controller's).
    var open: ((UsageHit) -> Void)?
    /// The header's Search again.
    var rerun: (() -> Void)?

    private(set) var hits: [UsageHit] = []

    func begin(_ word: String) {
        searching = word
        report = nil
        hits = []
        picked = nil
        folded = []
    }

    func finish(_ report: UsageReport) {
        searching = nil
        self.report = report
        hits = report.hits
        picked = nil
    }

    func pick(_ index: Int) {
        guard hits.indices.contains(index) else { return }
        picked = index
        let hit = hits[index]
        folded.remove(hit.path)
        open?(hit)
    }

    /// The next or previous line; false at either end.
    @discardableResult
    func step(_ by: Int) -> Bool {
        guard !hits.isEmpty else { return false }
        let next = picked.map { $0 + by } ?? (by > 0 ? 0 : hits.count - 1)
        guard hits.indices.contains(next) else { return false }
        pick(next)
        return true
    }

    var canStep: Bool { !hits.isEmpty }

    func index(of hit: UsageHit) -> Int? { hits.firstIndex(of: hit) }

    /// The list as text, for launch actions: one line a row, the picked one marked ›.
    func reportText() -> String {
        guard let report else { return searching.map { "searching \($0)\n" } ?? "nothing\n" }
        var out = ["usages of \(report.word): \(report.count) in \(report.groups.count) files" + (report.truncated ? " (truncated)" : "")
                   + String(format: ", %.0f ms", report.seconds * 1000)]
        for group in report.groups {
            out.append(group.path + " (\(group.hits.count))")
            for hit in group.hits {
                let mark = picked.map { hits[$0] == hit } == true ? "› " : "  "
                out.append(mark + "\(hit.line): " + hit.text.trimmingCharacters(in: .whitespaces) + (hit.isDefinition ? "  [declaration]" : ""))
            }
        }
        return out.joined(separator: "\n") + "\n"
    }
}

/// The Usages tool window: the last search, or a rename's preview while one is open (`RenamePanel`), as JetBrains'
/// Find window holds both a name's usages and a refactoring's preview.
struct UsagesWindow: View {
    @ObservedObject var usages: UsagesModel
    @ObservedObject var rename: RenameModel

    var body: some View {
        if rename.showsPreview { RenamePanel(model: rename) } else { UsagesPanel(model: usages) }
    }
}

/// Usages, below the conversation, JetBrains' Find window for one name: the files that use it, the declaring ones
/// first, each line with the name marked; a click opens the file at that line and the list stays.
struct UsagesPanel: View {
    @ObservedObject var model: UsagesModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ToolHeader(title: "Usages") {
                if model.canStep {
                    HeaderAction(symbol: "chevron.up", label: "Previous usage") { model.step(-1) }
                    HeaderAction(symbol: "chevron.down", label: "Next usage") { model.step(1) }
                }
                if model.report != nil {
                    HeaderAction(symbol: "arrow.clockwise", label: "Find usages again") { model.rerun?() }
                }
            }
            content
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color.themeSide)
    }

    @ViewBuilder private var content: some View {
        if let word = model.searching {
            line("magnifyingglass", "Finding usages of \(word)…")
        } else if let report = model.report {
            if report.failed {
                line("exclamationmark.triangle", "Could not search for \(report.word): git could not read this folder.")
            } else if report.count == 0 {
                line("magnifyingglass", "No usages of \(report.word) in this repo.")
            } else {
                summary(report)
                list(report)
            }
        } else {
            line("magnifyingglass", "Put the caret on a name in the editor and press ⌥F7 to find where it is used.")
        }
    }

    private func summary(_ report: UsageReport) -> some View {
        HStack(spacing: Space.s) {
            Text(report.word).textStyle(TextStyle.mono.weight(.semibold)).foregroundStyle(Color.themeText)
            Text(Self.counted(report)).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
        .accessibilityElement(children: .combine)
    }

    static func counted(_ report: UsageReport) -> String {
        let lines = report.count == 1 ? "1 line" : "\(report.count.formatted()) lines"
        let files = report.groups.count == 1 ? "1 file" : "\(report.groups.count) files"
        return lines + " in " + files + (report.truncated ? ", the first \(Usages.limit.formatted())" : "")
    }

    private func list(_ report: UsageReport) -> some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(report.groups, id: \.path) { group in
                        fileRow(group)
                        if !model.folded.contains(group.path) {
                            ForEach(group.hits, id: \.line) { hit in
                                hitRow(hit).id(Self.id(hit))
                            }
                        }
                    }
                }
                .padding(.bottom, Space.s)
            }
            .scrollIndicators(.automatic)
            .onChange(of: model.picked) { _, picked in
                guard let picked, model.hits.indices.contains(picked) else { return }
                proxy.scrollTo(Self.id(model.hits[picked]))
            }
        }
    }

    static func id(_ hit: UsageHit) -> String { "\(hit.path):\(hit.line)" }

    private func fileRow(_ group: UsageGroup) -> some View {
        let open = !model.folded.contains(group.path)
        let name = (group.path as NSString).lastPathComponent
        let folder = (group.path as NSString).deletingLastPathComponent
        return Button {
            if open { model.folded.insert(group.path) } else { model.folded.remove(group.path) }
        } label: {
            HStack(spacing: Metric.iconGap) {
                Image(systemName: "chevron.right")
                    .font(.system(size: IconSize.small, weight: .semibold))
                    .rotationEffect(.degrees(open ? 90 : 0))
                    .foregroundStyle(Color.themeMuted)
                    .frame(width: Metric.twistie)
                FileIconView(url: URL(fileURLWithPath: group.path), isDirectory: false)
                Text(name).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1).fixedSize()
                if !folder.isEmpty {
                    Text(folder).textStyle(TextStyle.mono).foregroundStyle(Color.themeMuted).lineLimit(1).truncationMode(.head)
                }
                CountBadge(count: group.hits.count)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, Metric.sidebarInset)
            .frame(height: Metric.rowDense)
            .flatRow()
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(group.path), \(group.hits.count == 1 ? "1 line" : "\(group.hits.count) lines")")
        .accessibilityValue(open ? "expanded" : "collapsed")
    }

    private func hitRow(_ hit: UsageHit) -> some View {
        let picked = model.picked.map { model.hits.indices.contains($0) && model.hits[$0] == hit } ?? false
        return Button {
            if let index = model.index(of: hit) { model.pick(index) }
        } label: {
            HStack(spacing: Space.m) {
                Text("\(hit.line)")
                    .textStyle(TextStyle.mono)
                    .monospacedDigit()
                    .foregroundStyle(Color.themeFaint)
                    .frame(width: Metric.lineNumberColumn, alignment: .trailing)
                Text(Self.code(hit))
                    .lineLimit(1)
                    .truncationMode(.tail)
                if hit.isDefinition {
                    Text("declaration").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize()
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, Metric.sidebarInset)
            .frame(height: Metric.rowDense)
            .flatRow(selected: picked)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\((hit.path as NSString).lastPathComponent) line \(hit.line)\(hit.isDefinition ? ", declaration" : ""): \(hit.text.trimmingCharacters(in: .whitespaces))")
        .accessibilityAddTraits(picked ? [.isButton, .isSelected] : .isButton)
    }

    /// The line without its indentation, in the code font, the name in `strong` semibold.
    static func code(_ hit: UsageHit) -> AttributedString {
        let full = hit.text as NSString
        var start = 0
        while start < full.length, start < hit.column, [32, 9].contains(full.character(at: start)) { start += 1 }
        let shown = full.substring(from: start) as NSString
        let clipped = shown.length > 240 ? shown.substring(to: 240) as NSString : shown
        var text = AttributedString(clipped as String)
        text.font = Font(Theme.codeFont(TextStyle.code) as CTFont)
        text.foregroundColor = Color.themeText
        let at = hit.column - start
        if at >= 0, at < clipped.length, let name = CodeWords.identifier(at: at, in: clipped), name.location == at,
           let range = Range(name, in: text) {
            text[range].font = Font(Theme.codeFont(TextStyle.code.weight(.semibold)) as CTFont)
            text[range].foregroundColor = Color.themeStrong
        }
        return text
    }

    /// A bottom panel is short: one line, not a centred empty state.
    private func line(_ symbol: String, _ text: String) -> some View {
        HStack(spacing: Space.m) {
            Icon(symbol).foregroundStyle(Color.themeMuted)
            Text(text).textStyle(TextStyle.body).foregroundStyle(Color.themeMuted)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(minHeight: Metric.row)
    }
}
