import SwiftUI

/// Rename's preview, in the Usages tool window below the conversation (JetBrains shows a refactoring's preview in its
/// Find window): the change on one line, how many places it touches, Claude's word on which places are the symbol,
/// then every place grouped by file, each line showing its change (the old name struck out, the new one after it)
/// with a tick box. Claude's doubtful places start unticked with its reason beside them. A click on a line opens it
/// in the editor; Rename writes the ticked places, and Undo stays here afterwards.
struct RenamePanel: View {
    @ObservedObject var model: RenameModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ToolHeader(title: "Rename") {
                if !model.files.isEmpty {
                    HeaderAction(symbol: model.folded.isEmpty ? "rectangle.compress.vertical" : "rectangle.expand.vertical",
                                 label: model.folded.isEmpty ? "Fold every file" : "Unfold every file") {
                        model.folded = model.folded.isEmpty ? Set(model.files.map(\.path)) : []
                    }
                }
                HeaderAction(symbol: "xmark", label: model.stage == .done ? "Close" : "Cancel the rename") { model.close() }
            }
            summary
            checkLine
            notes
            list
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color.themeSide)
    }

    // MARK: The summary

    @ViewBuilder private var summary: some View {
        HStack(spacing: Space.s) {
            if model.stage == .done, let note = model.note {
                Text(note).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(2)
                Spacer(minLength: Space.s)
                if model.record != nil {
                    Button("Undo") { model.undo() }
                        .buttonStyle(.flat(.ghost, .compact))
                        .fixedSize()
                        .tip("Puts back every file the rename changed, unless it changed again since")
                        .accessibilityLabel("Undo rename")
                }
                Button("Close") { model.close() }
                    .buttonStyle(.flat(.secondary, .compact))
                    .fixedSize()
                    .accessibilityLabel("Close rename")
            } else {
                HStack(spacing: Space.xs) {
                    Text(model.name).textStyle(TextStyle.mono).foregroundStyle(Color.themeMuted)
                    Text("→").textStyle(TextStyle.mono).foregroundStyle(Color.themeFaint)
                    Text(model.newName).textStyle(TextStyle.mono.weight(.semibold)).foregroundStyle(Color.themeStrong)
                }
                .lineLimit(1)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Rename \(model.name) to \(model.newName)")
                Text(counted).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(1)
                Spacer(minLength: Space.s)
                Button("Cancel") { model.close() }
                    .buttonStyle(.flat(.ghost, .compact))
                    .fixedSize()
                    .accessibilityLabel("Cancel rename")
                Button(model.stage == .applying ? "Renaming…" : "Rename") { model.apply() }
                    .buttonStyle(.flat(.primary, .compact))
                    .fixedSize()
                    .disabled(!model.canRename)
                    .tip(model.check == .checking ? "Waits for Claude's check (or Stop it)" : "Writes the ticked places; Undo stays here")
                    .accessibilityLabel("Rename ticked places")
            }
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(minHeight: Metric.row)
    }

    /// "12 places in 4 files", or "10 of 12 places in 4 files" when some are unticked.
    private var counted: String {
        guard let survey = model.survey, !survey.failed, !survey.truncated else { return "" }
        let files = FindResults.count(survey.files.count, "file", "files")
        if model.tickedCount == survey.count { return RenamePlaces.count(survey.count) + " in " + files }
        return "\(TipText.grouped(model.tickedCount)) of \(RenamePlaces.count(survey.count)) in \(files)"
    }

    // MARK: Claude's check

    @ViewBuilder private var checkLine: some View {
        if let survey = model.survey, survey.failed || survey.truncated {
            line("exclamationmark.triangle", survey.failed ? "Git couldn't search this repo." : "More than \(TipText.grouped(RenameSearch.limit)) places: too many to rename here.",
                 colour: .themeRemoved)
        } else {
            HStack(spacing: Space.s) {
                switch model.check {
                case .waiting:
                    Icon("magnifyingglass").foregroundStyle(Color.themeMuted)
                    Text("Finding every \(model.name)…").textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
                case .checking:
                    GlimActionView(action: .reading)
                    Text("Claude is checking which places are this \(model.name)…").textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
                    Spacer(minLength: Space.s)
                    Button("Stop") { model.stopCheck() }
                        .buttonStyle(.flat(.ghost, .compact))
                        .fixedSize()
                        .tip("Stops the check; you decide each place yourself")
                        .accessibilityLabel("Stop Claude's check")
                case .answered(let summary):
                    ClaudeMark()
                    Text(answered(summary)).textStyle(TextStyle.callout).foregroundStyle(Color.themeText).lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                case .settled(let reason):
                    Icon("checkmark").foregroundStyle(Color.themeMuted)
                    Text(reason + " Claude wasn't asked.").textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(2)
                    Spacer(minLength: Space.s)
                    askButton("Check with Claude")
                case .failed(let words):
                    Icon("exclamationmark.triangle").foregroundStyle(Color.themeModified)
                    Text(words).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(1)
                    Spacer(minLength: Space.s)
                    askButton("Check again")
                case .unchecked(let words):
                    if !words.isEmpty {
                        Icon("info.circle").foregroundStyle(Color.themeMuted)
                        Text(words).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(1)
                        Spacer(minLength: Space.s)
                        if model.survey?.judge != nil { askButton("Check with Claude") }
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, Metric.sidebarInset)
            .frame(minHeight: Metric.rowDense)
            .padding(.bottom, Space.xs)
            .accessibilityElement(children: .contain)
        }
    }

    /// Claude's sentence, then what it left out and what it was not shown.
    private func answered(_ summary: String) -> String {
        let out = model.verdicts.count
        var text = summary
        if out > 0 { text += " " + (out == 1 ? "1 place left unticked." : "\(TipText.grouped(out)) places left unticked.") }
        if model.unjudged > 0 { text += " \(RenamePlaces.count(model.unjudged)) were too many to show Claude and stay ticked as found." }
        return text
    }

    private func askButton(_ title: String) -> some View {
        Button { model.askClaude() } label: {
            HStack(spacing: Space.xs) {
                ClaudeMark()
                Text(title)
            }
        }
        .buttonStyle(.flat(.ghost, .compact))
        .fixedSize()
        .disabled(model.stage != .preview)
        .tip("Asks Claude which places are this \(model.name)")
        .accessibilityLabel(title)
    }

    /// Warnings below the check: the new name already in use, files that cannot be changed.
    @ViewBuilder private var notes: some View {
        if model.stage != .done, !model.clashes.isEmpty {
            let names = model.clashes.prefix(3).map { ($0 as NSString).lastPathComponent }.joined(separator: ", ") + (model.clashes.count > 3 ? "…" : "")
            line("exclamationmark.triangle", "\(model.newName) is already a name in \(names): check nothing else is called that.", colour: .themeModified)
        }
        if let unreadable = model.survey?.unreadable, !unreadable.isEmpty {
            line("info.circle", "\(FindResults.count(unreadable.count, "file isn't", "files aren't")) UTF-8 text and \(unreadable.count == 1 ? "is" : "are") left alone.", colour: .themeMuted)
        }
    }

    private func line(_ symbol: String, _ text: String, colour: Color) -> some View {
        HStack(spacing: Space.s) {
            Icon(symbol).foregroundStyle(colour)
            Text(text).textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted).lineLimit(2)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(minHeight: Metric.rowDense)
        .accessibilityElement(children: .combine)
    }

    // MARK: The places

    private var list: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(model.files, id: \.path) { file in
                    RenameFileRow(model: model, file: file)
                    if !model.folded.contains(file.path) {
                        ForEach(file.places, id: \.id) { place in
                            RenamePlaceRow(model: model, place: place, ticked: model.ticked.contains(place.id),
                                           verdict: model.verdicts[place.id], picked: model.picked == place.id)
                        }
                    }
                }
            }
            .padding(.bottom, Space.s)
        }
        .scrollIndicators(.automatic)
        .frame(maxHeight: .infinity)
    }

    /// A place's line as the list shows it: the change when it is ticked, the name marked when it is not.
    static func excerpt(_ place: RenamePlace, name: String, newName: String, renamed: Bool) -> FindExcerpt {
        let match = NSRange(location: place.column, length: (name as NSString).length)
        return FindExcerpt.make(place.text, matches: [match], replacements: renamed ? [newName] : nil)
    }
}

/// A file with places: its tick box (ticked, unticked or partly), icon, name and folder, and the count; a click
/// folds its lines.
private struct RenameFileRow: View {
    @ObservedObject var model: RenameModel
    let file: RenameFile

    var body: some View {
        let open = !model.folded.contains(file.path)
        HStack(spacing: Metric.iconGap) {
            Image(systemName: "chevron.right")
                .font(.system(size: IconSize.small, weight: .semibold))
                .foregroundStyle(Color.themeMuted)
                .rotationEffect(.degrees(open ? 90 : 0))
                .frame(width: IconSize.small)
            TickBox(state: model.tick(of: file), label: "Rename in \(file.name)") { model.toggle(file: file) }
                .disabled(model.stage != .preview)
            FileIconView(kind: FileKind.of(path: file.path, isDirectory: false))
            Text(file.name).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1).layoutPriority(1)
            if !file.folder.isEmpty {
                Text(file.folder).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1).truncationMode(.head)
            }
            Spacer(minLength: Space.xs)
            CountBadge(count: file.places.count)
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
        .flatRow()
        .contentShape(Rectangle())
        .onTapGesture { model.toggleFold(file.path) }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(file.path), \(RenamePlaces.count(file.places.count)), \(model.tick(of: file) == .all ? "ticked" : model.tick(of: file) == .some ? "partly ticked" : "not ticked")")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { model.toggleFold(file.path) }
        .accessibilityAction(named: "Tick or untick") { model.toggle(file: file) }
    }
}

/// One place: its tick box, line number and the line with its change; "declaration" on the declaring line, and
/// Claude's reason on a place it doubts. A click opens the line in the editor.
private struct RenamePlaceRow: View {
    @ObservedObject var model: RenameModel
    let place: RenamePlace
    let ticked: Bool
    let verdict: RenameJudge.Verdict?
    let picked: Bool

    var body: some View {
        let excerpt = RenamePanel.excerpt(place, name: model.name, newName: model.newName, renamed: ticked)
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: Space.s) {
                TickBox(state: ticked ? .all : .none, label: "Rename line \(place.line)") { model.toggle(place) }
                    .disabled(model.stage != .preview)
                Text(String(place.line))
                    .textStyle(TextStyle.mono)
                    .monospacedDigit()
                    .foregroundStyle(picked ? Color.themeMuted : Color.themeFaint)
                Text(excerpt.attributed)
                    .textStyle(TextStyle.mono)
                    .foregroundStyle(ticked ? Color.themeText : Color.themeMuted)
                    .lineLimit(1)
                    .truncationMode(.tail)
                if place.isDeclaration {
                    Text("declaration").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize()
                }
                Spacer(minLength: 0)
            }
            .frame(height: Metric.rowDense)
            // Claude's doubt gets a line of its own under the code: it is what the place needs you to read.
            if let verdict {
                HStack(spacing: Space.xs) {
                    ClaudeMark()
                    Text((verdict.kind == .different ? "Not this one: " : "Not sure: ") + verdict.reason)
                        .textStyle(TextStyle.caption)
                        .foregroundStyle(Color.themeMuted)
                        .lineLimit(1)
                        .truncationMode(.tail)
                    Spacer(minLength: 0)
                }
                .padding(.leading, Metric.tickBox + Space.s)
                .frame(height: Metric.rowTwoLine - Metric.rowDense, alignment: .top)
            }
        }
        .padding(.leading, Metric.sidebarInset + IconSize.small + Metric.iconGap)
        .padding(.trailing, Metric.sidebarInset)
        .frame(height: verdict == nil ? Metric.rowDense : Metric.rowTwoLine)
        .flatRow(selected: picked)
        .contentShape(Rectangle())
        .onTapGesture { model.open(place) }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\((place.path as NSString).lastPathComponent) line \(place.line)\(place.isDeclaration ? ", declaration" : ""): "
                            + "\(excerpt.text), \(ticked ? "ticked" : "not ticked")" + (verdict.map { ", Claude: \($0.reason)" } ?? ""))
        .accessibilityAddTraits(picked ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { model.open(place) }
        .accessibilityAction(named: "Tick or untick") { model.toggle(place) }
    }
}
