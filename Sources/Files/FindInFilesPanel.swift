import SwiftUI

/// The Find in Files tool window (⇧⌘F; ⇧⌘R opens it with Replace), on the left like VS Code's search: the query
/// with match case, whole words and regular expression toggles, a replace field behind the chevron, a file mask, then
/// the results grouped by file with each matched line and its matches marked. A click or Return opens the file at
/// that line; ↑ and ↓ move through the lines from the query field. With Replace open, each line previews its change
/// (the match struck out, what it becomes after it); Replace all asks first and can be undone from the foot.
///
/// A tool window rather than a popup like JetBrains' Find in Files dialog: the results stay while you open one file
/// after another, and Replace wants a preview you can read through before you commit to it. ⌘K's `#text` stays the
/// quick jump.
struct FindInFilesPanel: View {
    @ObservedObject var store: WorkspaceStore

    var body: some View {
        FindInFilesView(model: .of(store), store: store)
    }
}

private struct FindInFilesView: View {
    @ObservedObject var model: FindInFilesModel
    @ObservedObject var store: WorkspaceStore
    @FocusState private var focus: Field?

    enum Field: Hashable { case query, replacement, mask }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ToolHeader(title: ToolWindow.findInFiles.title) {
                HeaderAction(symbol: "arrow.clockwise", label: "Search again") { model.search() }
                    .disabled(model.query.isEmpty)
                HeaderAction(symbol: model.folded.isEmpty ? "rectangle.compress.vertical" : "rectangle.expand.vertical",
                             label: model.folded.isEmpty ? "Fold every file" : "Unfold every file") { model.foldAll() }
                    .disabled(model.results.isEmpty)
                HeaderAction(symbol: "xmark", label: "Clear the search") {
                    model.query.text = ""
                    model.replacement = ""
                    focus = .query
                }
                .disabled(model.query.isEmpty && model.replacement.isEmpty)
            }
            form
            status
            results
            foot
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color.themeSide)
        // The keyboard comes here when asked (⇧⌘F, ⇧⌘R), not whenever the panel shows: a restored layout must not take
        // it from the message box at launch.
        .onChange(of: model.focusRequest) { _, _ in takeFocus() }
        .onAppear {
            model.appeared()
            if model.focusPending { DispatchQueue.main.async { takeFocus() } }
        }
        .onChange(of: store.activeWorkingCopy?.id) { _, _ in model.placeChanged() }
    }

    private func takeFocus() {
        focus = .query
        model.focusPending = false
    }

    // MARK: The fields

    private var form: some View {
        HStack(alignment: .top, spacing: Space.xs) {
            Button { model.replacing.toggle() } label: {
                Image(systemName: "chevron.right")
                    .font(.system(size: IconSize.small, weight: .semibold))
                    .foregroundStyle(Color.themeMuted)
                    .rotationEffect(.degrees(model.replacing ? 90 : 0))
                    .animation(.token(Motion.easeOut, Motion.disclosure), value: model.replacing)
                    .frame(width: IconSize.box, height: Metric.field)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .tip(model.replacing ? "Hide Replace" : "Replace", action: #selector(MainWindowController.replaceInFiles(_:)))
            .accessibilityLabel(model.replacing ? "Hide replace" : "Show replace")
            VStack(alignment: .leading, spacing: Space.xs) {
                box(.query) {
                    TextField("", text: $model.query.text, prompt: Text("Search").foregroundStyle(Color.themeFaint))
                        .modifier(FieldText(focus: $focus, field: .query, label: "Search in files"))
                        .onSubmit { model.openSelected() }
                        .onKeyPress(.downArrow) {
                            model.moveSelection(by: 1)
                            return .handled
                        }
                        .onKeyPress(.upArrow) {
                            model.moveSelection(by: -1)
                            return .handled
                        }
                    HStack(spacing: Space.xxs) {
                        OptionToggle(label: "Aa", name: "Match case", isOn: $model.query.matchCase)
                        OptionToggle(label: "W", name: "Whole words", isOn: $model.query.wholeWord)
                        OptionToggle(label: ".*", name: "Regular expression", isOn: $model.query.regex)
                    }
                }
                if model.replacing {
                    box(.replacement) {
                        TextField("", text: $model.replacement, prompt: Text("Replace").foregroundStyle(Color.themeFaint))
                            .modifier(FieldText(focus: $focus, field: .replacement, label: "Replace with"))
                            .onSubmit { model.openSelected() }
                    }
                    HStack(spacing: Space.xs) {
                        if model.query.regex {
                            Text("$1 puts back a group").textStyle(TextStyle.caption).foregroundStyle(Color.themeFaint).lineLimit(1)
                        }
                        Spacer(minLength: 0)
                        Button("Replace all") { model.replace(.all) }
                            .buttonStyle(.flat(.secondary, .compact))
                            .disabled(model.results.isEmpty || model.searching || model.busy)
                            .tip("Replace every match in every file, after you confirm")
                            .accessibilityLabel("Replace all")
                    }
                }
                box(.mask) {
                    // Verbatim: the asterisks are globs, not markdown.
                    TextField("", text: $model.query.mask, prompt: Text(verbatim: "Files, such as *.ts, !tests/**").foregroundStyle(Color.themeFaint))
                        .modifier(FieldText(focus: $focus, field: .mask, label: "File mask"))
                        .onSubmit { model.openSelected() }
                }
            }
        }
        .padding(.leading, Metric.sidebarInset - Space.xs)
        .padding(.trailing, Metric.sidebarInset)
        .padding(.bottom, Space.s)
    }

    /// A flat field: the input's fill and outline, brighter while it has the keyboard.
    private func box<Content: View>(_ field: Field, @ViewBuilder content: () -> Content) -> some View {
        HStack(spacing: Space.xs) { content() }
            .padding(.leading, Space.s)
            .padding(.trailing, Space.xxs)
            .frame(height: Metric.field)
            .background(RoundedRectangle(cornerRadius: Radius.s).fill(Color.themeBackground))
            .overlay(RoundedRectangle(cornerRadius: Radius.s)
                .strokeBorder(focus == field ? Color.themeInputBorderFocused : Color.themeInputBorder, lineWidth: Stroke.hairline))
    }

    // MARK: What was found

    @ViewBuilder private var status: some View {
        let text: String? = if store.activeWorkingCopy == nil {
            "Choose a repo first."
        } else if let problem = model.problem {
            problem
        } else if model.query.isEmpty {
            "Type to search \(store.activeWorkingCopy?.name ?? "the repo")."
        } else if model.searching, model.results.isEmpty {
            "Searching…"
        } else {
            model.results.summary + (model.searching ? "…" : "")
        }
        if let text {
            Text(text)
                .textStyle(TextStyle.caption)
                .foregroundStyle(model.problem != nil ? Color.themeRemoved : Color.themeMuted)
                .lineLimit(1)
                .padding(.horizontal, Metric.sidebarInset)
                .frame(height: Metric.sectionHeader, alignment: .leading)
                .accessibilityLabel(text)
        }
    }

    private var results: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(model.results.files) { file in
                        FileRow(model: model, file: file)
                        if !model.folded.contains(file.path) {
                            ForEach(file.hits) { hit in
                                HitRow(model: model, hit: hit, selected: model.selection == hit.id).id(hit.id)
                            }
                        }
                    }
                }
                .padding(.bottom, Space.m)
            }
            .scrollIndicators(.automatic)
            .onChange(of: model.selection) { _, id in if let id { proxy.scrollTo(id) } }
        }
        .frame(maxHeight: .infinity)
    }

    /// The last Replace, and its Undo.
    @ViewBuilder private var foot: some View {
        if let note = model.note {
            VStack(alignment: .leading, spacing: 0) {
                Hairline()
                HStack(alignment: .firstTextBaseline, spacing: Space.s) {
                    Text(note)
                        .textStyle(TextStyle.callout)
                        .foregroundStyle(Color.themeMuted)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if model.lastReplace != nil {
                        Button("Undo") { model.undoReplace() }
                            .buttonStyle(.flat(.ghost, .compact))
                            .tip("Puts back every file the replace changed, unless it changed again since")
                            .accessibilityLabel("Undo replace")
                    }
                    Button { model.note = nil } label: {
                        Icon("xmark", size: IconSize.status).foregroundStyle(Color.themeMuted).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .tip("Dismiss")
                    .accessibilityLabel("Dismiss")
                }
                .padding(.horizontal, Metric.sidebarInset)
                .padding(.vertical, Space.s)
            }
        }
    }
}

/// The plain text field inside a `box`, its keyboard focus tied to the panel's.
private struct FieldText: ViewModifier {
    let focus: FocusState<FindInFilesView.Field?>.Binding
    let field: FindInFilesView.Field
    let label: String

    func body(content: Content) -> some View {
        content
            .textFieldStyle(.plain)
            .textStyle(TextStyle.callout)
            .foregroundStyle(Color.themeText)
            .focused(focus, equals: field)
            .accessibilityLabel(label)
    }
}

/// One of the query's toggles inside its field: a short glyph, filled while on.
private struct OptionToggle: View {
    let label: String
    let name: String
    @Binding var isOn: Bool
    @State private var hovering = false

    var body: some View {
        Button { isOn.toggle() } label: {
            Text(label)
                .font(.token(TextStyle.micro))
                .foregroundStyle(isOn ? Color.themeStrong : hovering ? Color.themeText : Color.themeMuted)
                .frame(width: Metric.headerAction, height: Metric.kbd + Space.xxs)
                .background(RoundedRectangle(cornerRadius: Radius.xs).fill(isOn ? Color.themeControl : hovering ? Color.themeHover : .clear))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .tip(name)
        .accessibilityLabel(name)
        .accessibilityValue(isOn ? "On" : "Off")
        .accessibilityAddTraits(isOn ? [.isButton, .isSelected] : .isButton)
    }
}

/// A file with matches: its icon, name and folder, and the count; a click folds its lines. On hover, Replace in
/// file (while Replace is open) and ✕ to leave it out.
private struct FileRow: View {
    @ObservedObject var model: FindInFilesModel
    let file: FindFile
    @State private var hovering = false

    var body: some View {
        let open = !model.folded.contains(file.path)
        HStack(spacing: Metric.iconGap) {
            Image(systemName: "chevron.right")
                .font(.system(size: IconSize.small, weight: .semibold))
                .foregroundStyle(Color.themeMuted)
                .rotationEffect(.degrees(open ? 90 : 0))
                .frame(width: IconSize.small)
            FileIconView(kind: FileKind.of(path: file.path, isDirectory: false))
            Text(file.name)
                .textStyle(TextStyle.body)
                .foregroundStyle(Color.themeText)
                .lineLimit(1)
                .layoutPriority(1)
            if !file.folder.isEmpty {
                Text(file.folder)
                    .textStyle(TextStyle.caption)
                    .foregroundStyle(Color.themeMuted)
                    .lineLimit(1)
                    .truncationMode(.head)
            }
            Spacer(minLength: Space.xs)
            if hovering {
                if model.replacing {
                    RowAction(symbol: "arrow.left.arrow.right", label: "Replace in \(file.name)") { model.replace(.file(file.path)) }
                }
                RowAction(symbol: "xmark", label: "Leave \(file.name) out") { model.dismiss(file: file.path) }
            } else {
                CountBadge(count: file.matchCount)
            }
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
        .flatRow()
        .onHover { hovering = $0 }
        .onTapGesture { model.toggleFold(file.path) }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(file.name)\(file.folder.isEmpty ? "" : " in \(file.folder)"), \(FindResults.count(file.matchCount, "match", "matches"))")
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { model.toggleFold(file.path) }
        .accessibilityAction(named: "Replace in file") { model.replace(.file(file.path)) }
        .accessibilityAction(named: "Leave out") { model.dismiss(file: file.path) }
        .contextMenu {
            Button("Open File") { if let hit = file.hits.first { model.open(hit) } }
            if model.replacing { Button("Replace in File") { model.replace(.file(file.path)) } }
            Button("Leave Out") { model.dismiss(file: file.path) }
        }
    }
}

/// A matched line: its number and the line, the matches marked (or, with Replace open, struck out with what they
/// become after them). A click opens the file at the line.
private struct HitRow: View {
    @ObservedObject var model: FindInFilesModel
    let hit: FindHit
    let selected: Bool
    @State private var hovering = false

    var body: some View {
        let excerpt = model.preview(hit)
        HStack(alignment: .firstTextBaseline, spacing: Space.s) {
            Text(String(hit.line))
                .textStyle(TextStyle.mono)
                .monospacedDigit()
                .foregroundStyle(selected ? Color.themeMuted : Color.themeFaint)
            Text(excerpt.attributed)
                .textStyle(TextStyle.mono)
                .foregroundStyle(Color.themeText)
                .lineLimit(1)
                .truncationMode(.tail)
            Spacer(minLength: 0)
            if hovering {
                if model.replacing {
                    RowAction(symbol: "arrow.left.arrow.right", label: "Replace on line \(hit.line)") { model.replace(.line(hit.path, hit.line)) }
                }
                RowAction(symbol: "xmark", label: "Leave line \(hit.line) out") { model.dismiss(hit) }
            }
        }
        .padding(.leading, Metric.sidebarInset + IconSize.small + Metric.iconGap)
        .padding(.trailing, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
        .flatRow(selected: selected)
        .onHover { hovering = $0 }
        .onTapGesture { model.open(hit) }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Line \(hit.line): \(excerpt.text)")
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { model.open(hit) }
        .accessibilityAction(named: "Replace on this line") { model.replace(.line(hit.path, hit.line)) }
        .accessibilityAction(named: "Leave out") { model.dismiss(hit) }
    }
}

extension FindExcerpt {
    /// The excerpt's runs: matches on the selection colour; a replaced match struck out in the removed colour and
    /// its replacement in the added one. Rename's preview draws its places the same way.
    var attributed: AttributedString {
        var out = AttributedString()
        for segment in segments {
            var run = AttributedString(segment.text)
            switch segment.kind {
            case .plain: break
            case .match:
                run.backgroundColor = Color.themeTextSelection
                run.foregroundColor = Color.themeStrong
            case .removed:
                run.foregroundColor = Color.themeRemoved
                run.strikethroughStyle = .single
            case .inserted:
                run.foregroundColor = Color.themeAdded
                run.backgroundColor = Color.themeTextSelection
            }
            out += run
        }
        return out
    }
}

/// An icon action at the end of a row, shown while the row is hovered.
private struct RowAction: View {
    let symbol: String
    let label: String
    let action: () -> Void

    var body: some View {
        HeaderAction(symbol: symbol, label: label, action: action)
    }
}
