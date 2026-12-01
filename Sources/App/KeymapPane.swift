import SwiftUI

/// Settings ▸ Keymap: every main-menu command with its shortcut, by menu, with a search over titles and keys. Click
/// a shortcut and press the new keys; Escape stops, Delete takes the shortcut away. Keys another command has ask
/// first (Replace moves them here); a changed shortcut has a way back to the menu's own. The state and the menu bar
/// are `KeymapStore`; the rules `Core/Keymap.swift`.
struct KeymapPane: View {
    @ObservedObject private var store = KeymapStore.shared
    @FocusState private var searchFocused: Bool

    var body: some View {
        let groups = store.groups
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: Space.s) {
                SectionHeader("Keymap", inset: 0)
                Text("Click a shortcut, then press the new keys. Esc stops; Delete removes the shortcut.")
                    .textStyle(TextStyle.caption)
                    .foregroundStyle(Color.themeMuted)
                    .fixedSize(horizontal: false, vertical: true)
                HStack(spacing: Space.m) {
                    searchField
                    Button("Reset all") { store.resetAll() }
                        .buttonStyle(.flat(.secondary, .compact))
                        .disabled(store.keymap.isEmpty)
                        .tip("Every shortcut back to initd's own")
                        .accessibilityLabel("Reset all shortcuts")
                }
            }
            .padding(.bottom, Space.l)
            if groups.isEmpty {
                Text("No command matches “\(store.search.trimmingCharacters(in: .whitespaces))”.")
                    .textStyle(TextStyle.body)
                    .foregroundStyle(Color.themeMuted)
            }
            ForEach(groups, id: \.menu) { group in
                VStack(alignment: .leading, spacing: Space.xs) {
                    Text(group.menu).textStyle(TextStyle.caption.weight(.semibold)).foregroundStyle(Color.themeMuted)
                    VStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(group.commands.enumerated()), id: \.element.id) { index, command in
                            if index > 0 { Hairline().padding(.leading, Space.l) }
                            KeymapRow(store: store, command: command)
                        }
                    }
                    .background(RoundedRectangle(cornerRadius: Radius.l).fill(Color.themeRaised))
                }
                .padding(.bottom, Space.l)
            }
        }
        .onDisappear { store.stopRecording() }
    }

    private var searchField: some View {
        HStack(spacing: Space.xs) {
            Icon("magnifyingglass").foregroundStyle(Color.themeMuted).accessibilityHidden(true)
            TextField("", text: $store.search, prompt: Text("Search commands or keys").foregroundStyle(Color.themeFaint))
                .textFieldStyle(.plain)
                .textStyle(TextStyle.callout)
                .foregroundStyle(Color.themeText)
                .focused($searchFocused)
                .onExitCommand { store.search = "" }
                .accessibilityLabel("Search commands or keys")
            if !store.search.isEmpty {
                Button { store.search = "" } label: {
                    Icon("xmark", size: IconSize.status).foregroundStyle(Color.themeMuted).contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .tip("Clear the search")
                .accessibilityLabel("Clear search")
            }
        }
        .padding(.horizontal, Space.s)
        .frame(height: Metric.field)
        .background(RoundedRectangle(cornerRadius: Radius.s).fill(Color.themeBackground))
        .overlay(RoundedRectangle(cornerRadius: Radius.s)
            .strokeBorder(searchFocused ? Color.themeInputBorderFocused : Color.themeInputBorder, lineWidth: Stroke.hairline))
    }
}

/// One command: its title, its shortcut as keycaps (a click records a new one), the way back to the menu's own when
/// changed, and, under it, a question when the keys pressed belong to another command.
private struct KeymapRow: View {
    @ObservedObject var store: KeymapStore
    let command: KeymapCommand

    var body: some View {
        let binding = store.keymap.binding(for: command)
        let recording = store.recording == command.id
        let changed = store.keymap.isChanged(command)
        VStack(alignment: .leading, spacing: Space.xs) {
            HStack(spacing: Space.m) {
                Text(command.title).textStyle(TextStyle.body).foregroundStyle(Color.themeText).lineLimit(1)
                if !command.alternates.isEmpty {
                    Text("also " + command.alternates.map(\.text).joined(separator: ", "))
                        .textStyle(TextStyle.caption)
                        .foregroundStyle(Color.themeFaint)
                        .lineLimit(1)
                }
                Spacer(minLength: Space.m)
                if changed {
                    Button { store.reset(command.id) } label: {
                        Icon("arrow.uturn.backward").foregroundStyle(Color.themeMuted).frame(width: Metric.headerAction, height: Metric.headerAction).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .tip("Back to " + (command.defaultBinding.isEmpty ? "no shortcut" : command.defaultBinding.text))
                    .accessibilityLabel("Reset \(command.title) to " + (command.defaultBinding.isEmpty ? "no shortcut" : command.defaultBinding.text))
                }
                Button { recording ? store.stopRecording() : store.startRecording(command.id) } label: {
                    shortcut(binding, recording: recording)
                }
                .buttonStyle(.plain)
                .tip(recording ? "Press the new keys; Esc stops, Delete removes" : "Change the shortcut")
                .accessibilityLabel("\(command.title) shortcut: " + (recording ? "recording" : binding.isEmpty ? "none" : binding.text))
                .accessibilityHint("Press to record a new shortcut")
            }
            .frame(minHeight: Metric.row)
            if let pending = store.pending, pending.id == command.id { conflict(pending) }
            if let refusal = store.refusal, refusal.id == command.id {
                Text(refusal.text).textStyle(TextStyle.caption).foregroundStyle(Color.themeRemoved).fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.horizontal, Space.l)
        .padding(.vertical, Space.xxs)
    }

    /// The keycaps, "None", or the waiting field while recording.
    private func shortcut(_ binding: KeyShortcut.Binding, recording: Bool) -> some View {
        HStack(spacing: Space.xxs) {
            if recording {
                Text("Press keys…").textStyle(TextStyle.callout).foregroundStyle(Color.themeText)
            } else if binding.isEmpty {
                Text("None").textStyle(TextStyle.callout).foregroundStyle(Color.themeFaint)
            } else {
                ForEach(Array(binding.keys.enumerated()), id: \.offset) { Kbd($0.element) }
            }
        }
        .padding(.horizontal, Space.s)
        .frame(minWidth: Metric.nameColumn / 2, minHeight: Metric.buttonCompact, alignment: .trailing)
        .background(RoundedRectangle(cornerRadius: Radius.m).fill(recording ? Color.themeBackground : Color.clear))
        .overlay(RoundedRectangle(cornerRadius: Radius.m)
            .strokeBorder(recording ? Color.themeInputBorderFocused : Color.clear, lineWidth: Stroke.hairline))
        .contentShape(Rectangle())
    }

    /// The keys belong to other commands: Replace moves them here, Cancel keeps things as they were.
    private func conflict(_ pending: KeymapStore.Pending) -> some View {
        let names = pending.others.map { "\($0.title) (\($0.menu))" }.joined(separator: ", ")
        return HStack(alignment: .firstTextBaseline, spacing: Space.s) {
            Icon("exclamationmark.triangle", size: IconSize.status).foregroundStyle(Color.themeModified).accessibilityHidden(true)
            Text("\(pending.binding.text) is already \(names).")
                .textStyle(TextStyle.caption)
                .foregroundStyle(Color.themeText)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: Space.s)
            Button("Replace") { store.confirmPending() }
                .buttonStyle(.flat(.secondary, .compact))
                .tip("Give \(pending.binding.text) to \(command.title) and take it from \(pending.others.map(\.title).joined(separator: ", "))")
            Button("Cancel") { store.cancelPending() }
                .buttonStyle(.flat(.ghost, .compact))
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("\(pending.binding.text) is already \(names)")
    }
}
