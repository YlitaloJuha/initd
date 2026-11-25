import SwiftUI

/// "Lessons to review": what you asked Claude to remember, waiting for you to keep it as a rule or let it go.
/// Lessons are never loaded into sessions while they wait; keeping one is what changes what sessions are told.
struct HomeLessons: View {
    let home: URL?
    var onChange: () -> Void = {}
    @State private var toDelete: Lesson?
    @State private var failure: String?

    var body: some View {
        let target = LessonStore.target(home: home)
        let waiting = LessonStore.lessons(home: home).filter { $0.section == .toReview }

        VStack(alignment: .leading, spacing: 0) {
            HomeSection("Lessons to review", count: waiting.count, detail: "never loaded until you keep them")
            ForEach(waiting, id: \.self) { lesson in
                LessonRow(lesson: lesson, canPromote: home != nil,
                          edit: { NotificationCenter.default.post(name: .openFile, object: target.file) },
                          promote: { if let home { report(LessonStore.promote(lesson, home: home)) } },
                          delete: { toDelete = lesson })
            }
            if waiting.isEmpty {
                Text("Nothing waiting. Use Remember in a conversation to save a lesson here.")
                    .textStyle(TextStyle.body).foregroundStyle(Color.themeMuted).padding(.vertical, Space.xs)
            }
            HStack(spacing: Space.xs) {
                Text("Saved to").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                if FileManager.default.fileExists(atPath: target.file.path) {
                    Button { NotificationCenter.default.post(name: .openFile, object: target.file) } label: {
                        Text(target.label).textStyle(TextStyle.mono).foregroundStyle(Color.themeText)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Open \(target.label)")
                } else {
                    Text(target.label).textStyle(TextStyle.mono).foregroundStyle(Color.themeMuted)
                }
            }
            .padding(.top, Space.s)
            if let failure {
                Text(failure).textStyle(TextStyle.callout).foregroundStyle(Color.themeModified).padding(.top, Space.xs)
            }
        }
        .confirmationDialog("Delete this lesson?", isPresented: Binding(get: { toDelete != nil }, set: { if !$0 { toDelete = nil } })) {
            Button("Delete", role: .destructive) {
                if let lesson = toDelete { report(LessonStore.delete(lesson, home: home)) }
            }
        } message: {
            Text("“\(toDelete?.text ?? "")” is removed from \(target.label).")
        }
    }

    private func report(_ outcome: LessonStore.Outcome) {
        switch outcome {
        case .done: failure = nil
        case .changedOnDisk: failure = "The lessons file changed since it was shown, so nothing was written. It has been read again."
        case .duplicate(let place): failure = "Already in \(place)."
        case .failed(let message): failure = message
        }
        onChange()
    }
}

/// One lesson: its text, then date and scope, and quiet ghost actions that are always there (also for VoiceOver).
private struct LessonRow: View {
    let lesson: Lesson
    let canPromote: Bool
    let edit: () -> Void
    let promote: () -> Void
    let delete: () -> Void

    var body: some View {
        HStack(spacing: Space.m) {
            VStack(alignment: .leading, spacing: Space.xxs) {
                Text(lesson.text).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(2)
                Text([lesson.date, lesson.scope.title].filter { !$0.isEmpty }.joined(separator: " · "))
                    .textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
            }
            Spacer(minLength: Space.m)
            HStack(spacing: Space.xxs) {
                if canPromote {
                    Button(LessonStore.promoteTitle(for: lesson), action: promote)
                        .buttonStyle(.flat(.ghost, .compact))
                        .help("Add it to the rules sessions are given, and mark it kept")
                }
                Button("Edit", action: edit)
                    .buttonStyle(.flat(.ghost, .compact))
                    .help("Open the lessons file in the reader")
                    .accessibilityLabel("Edit lesson")
                Button("Delete", action: delete)
                    .buttonStyle(.flat(.ghost, .compact))
                    .accessibilityLabel("Delete lesson")
            }
        }
        .frame(minHeight: Metric.rowTwoLine)
        .flatRow(outdent: Metric.rowOutdent, radius: Radius.m)
        .accessibilityElement(children: .contain)
    }
}

/// Shows the Remember card over the window, centred, and keeps clicks from reaching what is behind it. Drawn in the
/// window itself rather than as a system sheet: flat like the rest of the app, and the window can still be pictured.
struct RememberOverlay: View {
    let sheet: RememberSheet

    var body: some View {
        ZStack {
            Color.clear.contentShape(Rectangle()).onTapGesture {}.accessibilityHidden(true)
            sheet
        }
    }
}

/// The Remember sheet: the exact line that will be written and the file it goes to, with a scope to choose.
/// Nothing is saved until "Add to lessons" is pressed.
struct RememberSheet: View {
    let home: URL?
    /// The repo the conversation is in; nil offers only "All my repos".
    let repo: String?
    let close: () -> Void
    @State var text: String
    @State private var scope: Choice = .all
    @State private var duplicate: String?
    @State private var failure: String?

    enum Choice: Hashable { case all, repo }

    private var lessonScope: LessonScope {
        if scope == .repo, let repo { return HomeSettings.isShared ? .personal(repo) : .repo(repo) }
        return .all
    }

    private var trimmed: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        let target = LessonStore.target(home: home)
        VStack(alignment: .leading, spacing: Space.m) {
            Text("Remember").textStyle(TextStyle.title3).foregroundStyle(Color.themeStrong)
            TextEditor(text: $text)
                .textStyle(TextStyle.body)
                .foregroundStyle(Color.themeText)
                .scrollContentBackground(.hidden)
                .padding(Space.s)
                .frame(height: Metric.rowTwoLine + Metric.row)
                .background(RoundedRectangle(cornerRadius: Radius.s).fill(Color.themeBackground))
                .overlay(RoundedRectangle(cornerRadius: Radius.s).strokeBorder(Color.themeInputBorder, lineWidth: Stroke.hairline))
                .accessibilityLabel("Lesson text")
                .onChange(of: text) { _, value in
                    if value.count > Lessons.maxLength { text = String(value.prefix(Lessons.maxLength)) }
                    duplicate = nil
                }
            HStack(spacing: Space.m) {
                Text("For").textStyle(TextStyle.callout).foregroundStyle(Color.themeMuted)
                TextTabs(selection: $scope, items: repo == nil ? [(Choice.all, "All my repos")] : [(Choice.all, "All my repos"), (Choice.repo, "This repo")])
                Spacer()
                Text("\(trimmed.count)/\(Lessons.maxLength)").textStyle(TextStyle.caption).foregroundStyle(Color.themeFaint).monospacedDigit()
            }
            VStack(alignment: .leading, spacing: Space.xxs) {
                Text("Adds this line to \(target.label), under To review:").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
                Text(LessonStore.line(for: trimmed, scope: lessonScope))
                    .textStyle(TextStyle.mono).foregroundStyle(Color.themeText).textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityLabel("Line to add")
                Text(footnote(target)).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).fixedSize(horizontal: false, vertical: true)
            }
            if let duplicate {
                Text("Already in \(duplicate).").textStyle(TextStyle.callout).foregroundStyle(Color.themeModified)
            }
            if let failure {
                Text(failure).textStyle(TextStyle.callout).foregroundStyle(Color.themeModified)
            }
            HStack(spacing: Space.s) {
                Spacer()
                Button("Cancel", action: close).buttonStyle(.flat(.secondary)).keyboardShortcut(.cancelAction)
                Button("Add to lessons", action: add)
                    .buttonStyle(.flat(.primary))
                    .keyboardShortcut(.return, modifiers: .command)
                    .disabled(trimmed.isEmpty)
            }
        }
        .padding(Space.xl)
        .frame(width: Metric.paletteWidth)
        .background(RoundedRectangle(cornerRadius: Radius.l).fill(Color.themeRaised))
        .overlay(RoundedRectangle(cornerRadius: Radius.l).strokeBorder(Color.themeBorder, lineWidth: Stroke.hairline))
        .tint(Color.themeText)
        .onAppear { duplicate = LessonStore.duplicate(of: trimmed, scope: lessonScope, home: home) }
    }

    private func footnote(_ target: LessonStore.Target) -> String {
        let keep = lessonScope.repo.map { "When you keep it, it joins your notes for \($0) in the home repo." }
            ?? "When you keep it, it joins your house rules."
        return target.inHome ? keep : keep + " Until then it stays on this Mac, not in a shared repo."
    }

    private func add() {
        switch LessonStore.remember(trimmed, scope: lessonScope, home: home) {
        case .done: close()
        case .duplicate(let place): duplicate = place
        case .changedOnDisk: failure = "The lessons file changed; try again."
        case .failed(let message): failure = message
        }
    }
}
