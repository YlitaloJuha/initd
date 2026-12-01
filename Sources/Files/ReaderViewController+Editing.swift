import AppKit

/// Light editing in the reader: each file tab's `EditBuffer`, saving, asking before unsaved edits are closed or
/// quit, and the "Changed on disk" bar. The rules are in `Sources/Core` (`DiskChange`, `SaveCheck`,
/// `TextFileFormat`, `FileSave`); this file only applies them.
extension ReaderViewController {
    func wireEditing() {
        diskBar.onReload = { [weak self] in self?.reloadFromDisk() }
        diskBar.onKeep = { [weak self] in self?.keepMine() }
        updateDiskBar()
    }

    // MARK: Buffers

    /// The edit buffer for a file tab's code or markdown, made when the tab first shows. Nil for what cannot be
    /// edited: diffs, reviews, images, and files that would not save byte for byte (`TextFileFormat.read`).
    func editBuffer(for tab: ReaderTab, _ result: ReaderDocument) -> EditBuffer? {
        guard tab.isEditable, case .text(let text, let prose, _, _, _, let source) = result, !prose || source != nil else { return nil }
        if let existing = buffers[tab.path] {
            if checkDisk(existing) != .reload { return existing }
            buffers[tab.path] = nil // nothing unsaved and the file changed: start again from the disk
        }
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: tab.path)),
              let buffer = EditBuffer(path: tab.path, data: data, shown: prose ? source : text, attributes: ReaderDocument.codeAttributes)
        else { return nil }
        install(buffer)
        return buffer
    }

    private func install(_ buffer: EditBuffer) {
        buffer.onDirtyChange = { [weak self] buffer in self?.dirtyChanged(buffer) }
        buffer.onEdit = { [weak self] buffer in
            self?.headingsEdited()
            self?.scheduleBackup(buffer)
            self?.gutterEdited(buffer)
        }
        buffers[buffer.path] = buffer
    }

    // MARK: Crash backups

    /// Where unsaved edits are kept between keystrokes and launches (`UnsavedBackup`).
    static let backupStore = UnsavedBackupStore(folder: AppSupport.folder.appendingPathComponent("Unsaved"))
    /// Writes and removals in order, off the main thread; a removal waits for any write before it.
    private static let backupQueue = DispatchQueue(label: "initd.unsaved-backups")
    /// How long after the last keystroke the edits are backed up.
    private static let backupDelay: TimeInterval = 1
    private static let removeOldBackupsOnce: Void = { backupQueue.async { backupStore.removeOld() } }()

    /// Backs up a buffer's unsaved edits a moment after typing stops, or lets its backup go once nothing is unsaved.
    func scheduleBackup(_ buffer: EditBuffer) {
        backupWork.removeValue(forKey: buffer.path)?.cancel()
        guard buffer.isDirty else {
            removeBackup(buffer.path)
            return
        }
        let work = DispatchWorkItem { [weak self, weak buffer] in
            guard let self, let buffer, self.buffers[buffer.path] === buffer, buffer.isDirty else { return }
            self.backupWork[buffer.path] = nil
            let backup = buffer.backup()
            Self.backupQueue.async { try? Self.backupStore.write(backup) }
        }
        backupWork[buffer.path] = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.backupDelay, execute: work)
    }

    /// A buffer was let go (`buffers` changed): its edits were saved, reloaded over or not kept, so its backup goes.
    func buffersLetGo(_ path: String) {
        backupWork.removeValue(forKey: path)?.cancel()
        removeBackup(path)
    }

    /// At once, so a quit right after Don't Save never leaves the edits to come back.
    private func removeBackup(_ path: String) {
        Self.backupQueue.sync { Self.backupStore.remove(path: path) }
    }

    /// The first time a repo shows in a launch: edits left unsaved when the app last quit come back as buffers
    /// with tabs, measured against each file as it is now. Unchanged since, they are simply unsaved; saved
    /// elsewhere since, nothing is (and the backup goes); changed since, the bar asks. Being buffers from the
    /// start, they have the unsaved dot and the close and quit prompts like any edit. A backup whose file is gone
    /// stays until it is old (`removeOld`).
    func restoreBackups(in repo: Repo) {
        _ = Self.removeOldBackupsOnce
        let root = ReaderPaths.normal(repo.url.path)
        guard backupsChecked.insert(root).inserted else { return }
        let found = Self.backupQueue.sync { Self.backupStore.backups(under: root) }.filter { buffers[$0.path] == nil }
        var opened: [String] = []
        for backup in found {
            guard let data = try? Data(contentsOf: URL(fileURLWithPath: backup.path)),
                  let buffer = EditBuffer(path: backup.path, data: data, shown: nil, attributes: ReaderDocument.codeAttributes)
            else { continue }
            buffer.restore(edited: backup.edited, base: backup.base)
            checkDisk(buffer)
            install(buffer)
            if buffer.isDirty { opened.append(backup.path) } else { removeBackup(backup.path) }
        }
        guard !opened.isEmpty else { return }
        mutate { state in for path in opened { state.open(.file, path: path, keep: true) } }
        view.window?.isDocumentEdited = hasUnsavedChanges
        updateDiskBar()
        onRestoredEdits?()
    }

    /// Buffers stay while their file has a tab (in either editor group) and they hold something: unsaved edits or
    /// undo history. A clean one is made again from the file when its tab comes back.
    func pruneBuffers() {
        let open = openFilePaths.union(editing.openPaths(besides: self))
        let fronts = editing.frontPaths(with: self)
        buffers = buffers.filter { path, buffer in open.contains(path) && (buffer.isWorthKeeping || fronts.contains(path)) }
    }

    /// `echo`: the other editor group showing the same buffer hears of it too.
    private func dirtyChanged(_ buffer: EditBuffer, echo: Bool = true) {
        // An edited preview tab is kept, so the next file opened never replaces it.
        if buffer.isDirty, let index = state.index(of: .file, path: buffer.path), state.tabs[index].isPreview {
            mutate { $0.keep(index) }
        }
        scheduleBackup(buffer)
        refreshTabs()
        updateDiskBar()
        view.window?.isDocumentEdited = hasUnsavedChanges
        onChange?()
        if echo { editing.others(than: self).forEach { $0.dirtyChanged(buffer, echo: false) } }
    }

    var unsavedBuffers: [EditBuffer] { buffers.values.filter(\.isDirty).sorted { $0.path < $1.path } }
    var hasUnsavedChanges: Bool { buffers.values.contains(where: \.isDirty) }

    /// The file in front can be saved: it is being edited and has unsaved edits.
    var canSaveActive: Bool {
        guard let tab = state.active, tab.kind == .file, let buffer = buffers[tab.path] else { return false }
        return buffer.isDirty || buffer.conflict != nil
    }

    // MARK: Saving

    /// File ▸ Save (⌘S): the file in front.
    @discardableResult
    func saveActive() -> Bool {
        guard let tab = state.active, tab.kind == .file, let buffer = buffers[tab.path] else { return false }
        return save(buffer)
    }

    /// Writes a buffer to its file. Nothing is written while the file on disk is not what was last read or written
    /// (`SaveCheck`): the bar then asks first. Returns true when the file was written. Local history keeps the file
    /// as it was and as saved, under `action` (a replace or a revert saves too).
    @discardableResult
    func save(_ buffer: EditBuffer, as action: LocalAction = .saved) -> Bool {
        let url = URL(fileURLWithPath: buffer.path)
        let disk = try? Data(contentsOf: url)
        if SaveCheck.decide(base: buffer.base, disk: disk) == .conflict {
            buffer.conflict = disk == nil ? .deleted : .changed
            updateDiskBar()
            NSSound.beep()
            return false
        }
        let data = buffer.encoded()
        do {
            try FileSave.write(data, to: url)
        } catch {
            let alert = NSAlert()
            alert.messageText = "Couldn't save “\(url.lastPathComponent)”"
            alert.informativeText = error.localizedDescription
            if let window = view.window, window.isVisible { alert.beginSheetModal(for: window) } else { alert.runModal() }
            return false
        }
        buffer.markSaved(data)
        LocalHistoryRecorder.shared.record(buffer.path, action, before: disk, after: data)
        forgetLoaded(buffer.path)
        updateDiskBar()
        if let tab = state.active, tab.path == buffer.path, tab.kind == .file { refreshGutter(for: tab) }
        return true
    }

    // MARK: Closing

    /// Closes tabs (the change to the tabs), first asking about unsaved edits in files that would no longer be open.
    func close(_ change: @escaping (inout ReaderState) -> Void) {
        var next = state
        change(&next)
        let staying = Set(next.tabs.filter { $0.kind == .file }.map(\.path))
            .union(openFilePaths.subtracting(state.tabs.map(\.path))) // open in another repo's tabs
            .union(editing.openPaths(besides: self)) // open in the other editor group
        let leaving = state.tabs.filter { $0.kind == .file && !staying.contains($0.path) }.compactMap { buffers[$0.path] }.filter(\.isDirty)
        guard !leaving.isEmpty else {
            mutate(change)
            return
        }
        askToSave(leaving) { [weak self] proceed in if proceed { self?.mutate(change) } }
    }

    /// Save / Don't Save / Cancel for unsaved files. `done(true)` once they were saved or their edits let go;
    /// false for Cancel, or when a save did not happen.
    func askToSave(_ unsaved: [EditBuffer], done: @escaping (Bool) -> Void) {
        let names = unsaved.map { ($0.path as NSString).lastPathComponent }
        let alert = NSAlert()
        if names.count == 1 {
            alert.messageText = "Do you want to save the changes you made to “\(names[0])”?"
        } else {
            alert.messageText = "You have unsaved changes in \(names.count) files."
            alert.informativeText = names.joined(separator: ", ") + "\n\n"
        }
        alert.informativeText += "Your changes will be lost if you don't save them."
        alert.addButton(withTitle: names.count == 1 ? "Save" : "Save All")
        let discard = alert.addButton(withTitle: "Don't Save")
        discard.keyEquivalent = "d"
        discard.keyEquivalentModifierMask = [.command]
        alert.addButton(withTitle: "Cancel")
        let answer: (NSApplication.ModalResponse) -> Void = { [weak self] response in
            guard let self else { return done(false) }
            switch response {
            case .alertFirstButtonReturn:
                var saved = true
                for buffer in unsaved where !self.save(buffer) { saved = false; break }
                done(saved)
            case .alertSecondButtonReturn:
                for buffer in unsaved { self.buffers[buffer.path] = nil }
                self.view.window?.isDocumentEdited = self.hasUnsavedChanges
                done(true)
            default:
                done(false)
            }
        }
        if let window = view.window, window.isVisible { alert.beginSheetModal(for: window, completionHandler: answer) } else { answer(alert.runModal()) }
    }

    // MARK: Changes on disk

    /// Measures a buffer against the file on disk now, and records a conflict or an adoption (`DiskChange`).
    @discardableResult
    func checkDisk(_ buffer: EditBuffer) -> DiskChange {
        let disk = try? Data(contentsOf: URL(fileURLWithPath: buffer.path))
        let decision = DiskChange.decide(base: buffer.base, disk: disk, edited: buffer.isDirty ? buffer.encoded() : nil)
        switch decision {
        case .adopt: if let disk { buffer.adopt(disk) }
        case .ask: buffer.conflict = disk == nil ? .deleted : .changed
        case .none, .reload: break
        }
        return decision
    }

    /// A file changed on disk. Returns true when the reader should reload it as before (no buffer, or a buffer
    /// with nothing unsaved, which is let go); false when the change was ours, or unsaved edits wait for the user.
    func diskChanged(_ path: String) -> Bool {
        guard let buffer = buffers[path] else { return true }
        let before = buffer.base
        let decision = checkDisk(buffer)
        // Changed elsewhere: local history keeps it, with the file as the editor last had it.
        if decision != .none { LocalHistoryRecorder.shared.recordDisk(path, LocalAction(kind: .outside), before: before) }
        switch decision {
        case .reload:
            buffers[path] = nil
            return true
        case .none, .adopt, .ask:
            forgetLoaded(path)
            refreshTabs()
            updateDiskBar()
            return false
        }
    }

    /// The bar shows while the file in front has a conflict.
    func updateDiskBar() {
        let conflict = state.active.flatMap { $0.kind == .file ? buffers[$0.path]?.conflict : nil }
        if let conflict { diskBar.conflict = conflict }
        diskBar.isHidden = conflict == nil
        diskBarHeight?.constant = conflict == nil ? 0 : Metric.viewerBar + Space.xs
        updateConflictBar() // the merge conflicts bar above it (ReaderViewController+Conflicts.swift)
    }

    /// Reload (or Discard, for a deleted file): the edits go and the file shows as it is on disk.
    private func reloadFromDisk() {
        guard let tab = state.active, tab.kind == .file else { return }
        buffers[tab.path] = nil
        forgetLoaded(tab.path)
        updateDiskBar()
        refreshTabs()
        view.window?.isDocumentEdited = hasUnsavedChanges
        reload(tab)
    }

    /// Keep mine: the edits stay unsaved, and the next save replaces what is on disk.
    private func keepMine() {
        guard let tab = state.active, let buffer = buffers[tab.path] else { return }
        buffer.keepMine(over: try? Data(contentsOf: URL(fileURLWithPath: tab.path)))
        scheduleBackup(buffer) // the backup now measures against the file as kept over
        updateDiskBar()
        refreshTabs()
    }
}

/// Above a file with unsaved edits that changed on disk meanwhile: what happened, and the two ways on. Neither
/// is chosen for the user; saving waits until one is.
final class DiskChangeBar: NSView {
    var onReload: (() -> Void)?
    var onKeep: (() -> Void)?
    var conflict: EditBuffer.Conflict = .changed { didSet { refresh() } }

    private let icon = NSImageView()
    private let title = NSTextField(labelWithString: "")
    private let detail = NSTextField(labelWithString: "")
    private lazy var reloadButton = FlatButton(title: "Reload", kind: .ghost, size: .compact, target: self, action: #selector(reloadPressed))
    private lazy var keepButton = FlatButton(title: "Keep mine", kind: .secondary, size: .compact, target: self, action: #selector(keepPressed))

    override func draw(_ dirtyRect: NSRect) {
        Theme.accentWash.setFill()
        bounds.fill()
        Theme.border.setFill()
        NSRect(x: 0, y: isFlipped ? bounds.maxY - Stroke.hairline : 0, width: bounds.width, height: Stroke.hairline).fill()
    }

    init() {
        super.init(frame: .zero)
        icon.image = NSImage(systemSymbolName: "exclamationmark.triangle", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: IconSize.glyph, weight: .regular))
        icon.contentTintColor = Theme.accent // it needs the user
        title.font = Theme.font(TextStyle.callout)
        title.textColor = Theme.strong
        detail.font = Theme.font(TextStyle.callout)
        detail.textColor = Theme.muted
        detail.lineBreakMode = .byTruncatingTail
        detail.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        keepButton.toolTip = "Keeps your edits; saving then replaces the file on disk"
        keepButton.setAccessibilityLabel("Keep mine")
        let stack = NSStackView(views: [icon, title, detail, NSView(), reloadButton, keepButton])
        stack.orientation = .horizontal
        stack.spacing = Space.s
        stack.setCustomSpacing(Metric.iconGap, after: icon)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Metric.sidebarInset),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Metric.sidebarInset),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        clipsToBounds = true
        isHidden = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    private func refresh() {
        switch conflict {
        case .changed:
            title.stringValue = "Changed on disk"
            detail.stringValue = "Your edits are not saved."
            reloadButton.title = "Reload"
            reloadButton.toolTip = "Shows the file as it is on disk; your unsaved edits are lost"
            reloadButton.setAccessibilityLabel("Reload from disk")
        case .deleted:
            title.stringValue = "Deleted on disk"
            detail.stringValue = "Your edits are not saved."
            reloadButton.title = "Discard"
            reloadButton.toolTip = "Lets your edits go; the file stays deleted"
            reloadButton.setAccessibilityLabel("Discard edits")
        }
        setAccessibilityLabel(title.stringValue)
    }

    @objc private func reloadPressed() { onReload?() }
    @objc private func keepPressed() { onKeep?() }
}
