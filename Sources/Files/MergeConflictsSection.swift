import SwiftUI

/// The top of the Commit tool window while git waits on the user (JetBrains' Merge Conflicts node): the files it could
/// not merge, each with Resolve (the merge view) and, on its menu, Accept Yours or Accept Theirs for the whole file;
/// once none are left, what is left to do ("Commit to finish the merge"). Nothing here commits or continues.
struct MergeConflictsSection: View {
    @ObservedObject var files: FilesModel
    /// A whole-file accept waiting for the user's yes: it drops the other side's changes to the file.
    @State private var confirm: (file: ConflictedFile, side: MergeChoice)?
    /// A file one side deleted: Resolve asks which way, since there are no lines to merge.
    @State private var choose: ConflictedFile?

    var body: some View {
        if !files.conflicts.isEmpty || files.operation != nil {
            VStack(alignment: .leading, spacing: 0) {
                header
                ForEach(files.conflicts) { file in
                    ConflictRow(file: file, repo: files.repo) {
                        if file.canMerge { NotificationCenter.default.post(name: .resolveConflicts, object: file.path) } else { choose = file }
                    } accept: { side in
                        confirm = (file, side)
                    }
                }
                if let note = note {
                    Text(note.text)
                        .textStyle(TextStyle.callout)
                        .foregroundStyle(note.failed ? Color.themeRemoved : Color.themeMuted)
                        .lineLimit(3)
                        .fixedSize(horizontal: false, vertical: true)
                        .textSelection(.enabled)
                        .padding(.horizontal, Metric.sidebarInset)
                        .padding(.vertical, Space.xs)
                }
                Hairline().padding(.top, Space.xs)
            }
            .confirmationDialog(confirmTitle, isPresented: Binding(get: { confirm != nil }, set: { if !$0 { confirm = nil } })) {
                Button(confirm?.side == .yours ? "Accept Yours" : "Accept Theirs", role: .destructive) {
                    if let confirm { Task { await files.accept(confirm.side, for: confirm.file) } }
                }
            } message: {
                Text(confirmMessage)
            }
            .confirmationDialog(choose.map { "Resolve \($0.name)" } ?? "", isPresented: Binding(get: { choose != nil }, set: { if !$0 { choose = nil } })) {
                if let file = choose {
                    ForEach([MergeChoice.yours, .theirs], id: \.self) { side in
                        Button(Self.choice(side, for: file)) { Task { await files.accept(side, for: file) } }
                    }
                }
            } message: {
                Text(choose.map { "\($0.summary). There are no lines to merge: keep one side's file." } ?? "")
            }
        }
    }

    /// "Merge conflicts · 1 file · Merging fix/cart-tax", in the Changes groups' look.
    private var header: some View {
        HStack(spacing: Space.s) {
            Image(systemName: "exclamationmark.triangle")
                .font(.system(size: IconSize.small, weight: .semibold))
                .foregroundStyle(files.conflicts.isEmpty ? Color.themeMuted : Color.themeRemoved)
                .frame(width: IconSize.small)
                .accessibilityHidden(true)
            Text("Merge conflicts").textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1)
            if !files.conflicts.isEmpty {
                Text(files.conflicts.count == 1 ? "1 file" : "\(files.conflicts.count) files").textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted)
            }
            Spacer(minLength: Space.xs)
            if let operation = files.operation {
                Text(operation.doing).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1)
            }
        }
        .padding(.horizontal, Metric.sidebarInset)
        .frame(height: Metric.rowDense)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }

    /// The last resolve's note, or, once nothing conflicts, what is left to do.
    private var note: (text: String, failed: Bool)? {
        if let note = files.conflictNote { return note }
        return files.conflicts.isEmpty ? (MergeConflicts.progress(files.operation, conflictsLeft: 0), false) : nil
    }

    private var confirmTitle: String {
        guard let confirm else { return "" }
        return confirm.side == .yours ? "Accept yours for \(confirm.file.name)?" : "Accept theirs for \(confirm.file.name)?"
    }

    private var confirmMessage: String {
        guard let confirm else { return "" }
        let other = confirm.side == .yours ? "Their" : "Your"
        let what = confirm.file.has(confirm.side) ? "The file is staged as \(confirm.side == .yours ? "yours" : "theirs") has it." : "The file is deleted, as \(confirm.side == .yours ? "you" : "they") did."
        return "\(other) changes to this file are dropped. \(what)"
    }

    /// "Keep your version", "Delete the file, as they did".
    private static func choice(_ side: MergeChoice, for file: ConflictedFile) -> String {
        let who = side == .yours ? "your" : "their"
        return file.has(side) ? "Keep \(who) version" : "Delete the file, as \(side == .yours ? "you" : "they") did"
    }
}

/// One conflicted file, with the anatomy of a changed file's row: icon, name in the conflict colour, folder, what
/// happened, Resolve, and the `!` letter in the trailing column. A click resolves it too.
private struct ConflictRow: View {
    let file: ConflictedFile
    let repo: Repo?
    let resolve: () -> Void
    let accept: (MergeChoice) -> Void

    var body: some View {
        Button(action: resolve) {
            HStack(spacing: Metric.iconGap) {
                FileIconView(kind: FileKind.of(path: file.path, isDirectory: false))
                    .padding(.leading, IconSize.small + Space.s)
                Text(file.name)
                    .textStyle(TextStyle.body)
                    .foregroundStyle(Color.themeRemoved)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .layoutPriority(1)
                if !file.folder.isEmpty {
                    Text(file.folder).textStyle(TextStyle.caption).foregroundStyle(Color.themeMuted).lineLimit(1).truncationMode(.head)
                }
                Spacer(minLength: Space.xs)
                Button("Resolve", action: resolve)
                    .buttonStyle(.flat(.secondary, .compact))
                    .fixedSize()
                    .tip(file.canMerge ? "Opens the merge view: yours, the result and theirs" : "\(file.summary): keep one side's file")
                    .accessibilityLabel("Resolve \(file.name)")
                Text("!")
                    .textStyle(TextStyle.monoStrong)
                    .foregroundStyle(Color.themeRemoved)
                    .tip(TipText.fileStatus("!"))
            }
            .padding(.horizontal, Metric.sidebarInset)
            .frame(height: Metric.row)
            .flatRow(selected: false)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(file.folder.isEmpty ? "\(file.name), \(file.summary.lowercased())" : "\(file.name), \(file.summary.lowercased()), in \(file.folder)")
        .accessibilityHint(file.canMerge ? "Opens the merge view" : "Asks which side's file to keep")
        .contextMenu {
            Section {
                if file.canMerge { Button("Resolve…", action: resolve) }
                Button("Accept Yours…") { accept(.yours) }
                Button("Accept Theirs…") { accept(.theirs) }
            }
            Section {
                if let url, FileManager.default.fileExists(atPath: url.path) {
                    Button("Open File") { NotificationCenter.default.post(name: .openFile, object: url, userInfo: ["keep": true]) }
                }
                Button("Copy Relative Path") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(file.path, forType: .string)
                }
            }
        }
    }

    private var url: URL? { repo?.url.appendingPathComponent(file.path) }
}
