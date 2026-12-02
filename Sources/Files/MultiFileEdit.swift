import AppKit

/// One change written across several files the way the editor would, for Replace in Files and Rename. An open file's
/// buffer takes it on its own undo history (and is saved when it had nothing unsaved before); any other file is written
/// only while the disk still holds what was read (`SaveCheck`), the safe way (`FileSave`), in its own encoding and line
/// endings (`TextFileFormat`), and kept in local history. The whole change can be undone, file by file, while nothing
/// has changed a file since.
@MainActor
enum MultiFileEdit {
    /// One file's planned change: where its text comes from, the edits and the text they make.
    struct Planned {
        enum Source {
            /// Open in the editor: the buffer's text, as it was when planned.
            case buffer(EditBuffer, text: String)
            /// On disk: the bytes read and their format.
            case disk(Data, TextFileFormat)
        }

        /// Inside the repo.
        let path: String
        let source: Source
        let edits: [FindMatcher.Edit]
        let newText: String
    }

    /// What a change did, to undo it: files written (undone only while the disk still holds what was written) and
    /// unsaved buffers changed (undone only while the buffer still holds that text).
    struct Record {
        enum Change {
            case file(path: String, before: Data, after: Data)
            case buffer(path: String, before: String, after: String)
        }

        let changes: [Change]
        /// Edits made, over every file.
        let edits: Int
    }

    struct Outcome {
        var record: Record?
        var edits = 0
        var files = 0
        /// Open files changed but left unsaved, as they had unsaved edits already.
        var leftUnsaved = 0
        /// Files that changed after they were planned, and were left alone.
        var skipped = 0
    }

    /// Makes the planned changes: buffers first, on the main thread; then the files on disk, off it. `save` saves a
    /// buffer through the editor's rules and says whether it wrote; `action` names the change in local history and
    /// `actionName` on the buffers' undo.
    static func apply(_ planned: [Planned], root: URL, action: LocalAction, actionName: String, save: (EditBuffer, LocalAction) -> Bool) async -> Outcome {
        var outcome = Outcome()
        var changes: [Record.Change] = []
        var diskWork: [(path: String, url: URL, base: Data, data: Data, edits: Int)] = []
        for item in planned {
            switch item.source {
            case .buffer(let buffer, let text):
                // The text moved on since it was planned (typing, Claude): leave it.
                guard buffer.storage.string == text else {
                    outcome.skipped += 1
                    continue
                }
                let wasDirty = buffer.isDirty
                let base = buffer.base
                edit(buffer, item.edits.map { ($0.range, $0.replacement) }, actionName: actionName)
                buffer.finishEdit()
                outcome.edits += item.edits.count
                if !wasDirty, let base, save(buffer, action), let written = buffer.base {
                    changes.append(.file(path: buffer.path, before: base, after: written))
                } else {
                    outcome.leftUnsaved += 1
                    changes.append(.buffer(path: buffer.path, before: text, after: item.newText))
                }
            case .disk(let data, let format):
                diskWork.append((item.path, root.appendingPathComponent(item.path), data, format.write(item.newText), item.edits.count))
            }
        }
        let work = diskWork
        let written = await Task.detached(priority: .userInitiated) { () -> [(path: String, before: Data, after: Data, edits: Int)?] in
            work.map { item in
                // Only over what was read: anything else changed it since, and would be lost unseen.
                let disk = try? Data(contentsOf: item.url)
                guard SaveCheck.decide(base: item.base, disk: disk) == .write, (try? FileSave.write(item.data, to: item.url)) != nil else { return nil }
                LocalHistoryRecorder.shared.record(item.url.path, action, before: item.base, after: item.data)
                return (ReaderPaths.normal(item.url.path), item.base, item.data, item.edits)
            }
        }.value
        for item in written {
            guard let item else {
                outcome.skipped += 1
                continue
            }
            changes.append(.file(path: item.path, before: item.before, after: item.after))
            outcome.edits += item.edits
        }
        outcome.files = changes.count
        outcome.record = changes.isEmpty ? nil : Record(changes: changes, edits: outcome.edits)
        return outcome
    }

    /// Puts back every file a change made, unless it changed again since. `buffers` are the editor's, by absolute
    /// path; `actionName` names the step on a buffer's undo, `revertDetail` the version in local history.
    static func undo(_ record: Record, buffers: [String: EditBuffer], actionName: String, revertDetail: String) async -> (undone: Int, kept: Int) {
        var undone = 0, kept = 0
        var files: [(path: String, before: Data, after: Data)] = []
        for change in record.changes {
            switch change {
            case .buffer(let path, let before, let after):
                guard let buffer = buffers[path], buffer.storage.string == after else {
                    kept += 1
                    continue
                }
                edit(buffer, [(NSRange(location: 0, length: buffer.storage.length), before)], actionName: actionName)
                buffer.finishEdit()
                undone += 1
            case .file(let path, let before, let after):
                files.append((path, before, after))
            }
        }
        let restored = await Task.detached(priority: .userInitiated) { () -> Int in
            files.reduce(0) { count, file in
                let url = URL(fileURLWithPath: file.path)
                guard SaveCheck.decide(base: file.after, disk: try? Data(contentsOf: url)) == .write,
                      (try? FileSave.write(file.before, to: url)) != nil else { return count }
                LocalHistoryRecorder.shared.record(file.path, LocalAction(kind: .revert, detail: revertDetail), before: file.after, after: file.before)
                return count + 1
            }
        }.value
        return (undone + restored, kept + files.count - restored)
    }

    /// Edits a buffer's text as one step on its own undo history, so ⌘Z in its tab takes it back (and ⇧⌘Z does it
    /// again). `edits` are ranges of the text as it is now, first to last, not overlapping.
    static func edit(_ buffer: EditBuffer, _ edits: [(range: NSRange, text: String)], actionName: String) {
        let storage = buffer.storage
        let current = storage.string as NSString
        // What puts it back: each new range with the text it replaced, measured in the text after the edit.
        var inverse: [(range: NSRange, text: String)] = []
        var shift = 0
        for edit in edits {
            let length = (edit.text as NSString).length
            inverse.append((NSRange(location: edit.range.location + shift, length: length), current.substring(with: edit.range)))
            shift += length - edit.range.length
        }
        storage.beginEditing()
        for edit in edits.reversed() { storage.replaceCharacters(in: edit.range, with: edit.text) }
        storage.endEditing()
        buffer.undo.registerUndo(withTarget: buffer) { buffer in
            edit(buffer, inverse, actionName: actionName)
        }
        buffer.undo.setActionName(actionName)
    }
}
