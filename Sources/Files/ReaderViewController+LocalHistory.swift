import AppKit

/// Putting a local version back into a file that is open in the editor, through the editor's own rules: the text
/// changes as one undo step, from the first line that differs to the last. A tab with unsaved edits keeps them and
/// stays unsaved, the version is never written over them unseen; ⌘Z takes it back. A tab with nothing unsaved is
/// saved at once, as Replace in Files does, so the revert is on disk and kept as a version of its own.
extension ReaderViewController {
    enum LocalRevert: Equatable {
        /// Written to disk (and kept in local history).
        case saved
        /// In the tab's text, unsaved, beside the edits that were already there.
        case unsaved
        /// The tab already has that text.
        case same
        /// The version is not text the editor can hold byte for byte.
        case notText
        /// The save did not write (the file changed on disk meanwhile: the bar asks).
        case notSaved
    }

    func revertInBuffer(_ buffer: EditBuffer, to data: Data, as action: LocalAction) -> LocalRevert {
        guard let (text, _) = TextFileFormat.read(data) else { return .notText }
        guard let edit = LocalHistory.edit(from: buffer.storage.string, to: text) else { return .same }
        let clean = !buffer.isDirty && buffer.conflict == nil
        let name = "Revert to Local Version"
        if document.buffer !== buffer || !document.apply(edit, actionName: name) {
            buffer.apply(edit, actionName: name)
            buffer.finishEdit()
        }
        guard clean else { return .unsaved }
        return save(buffer, as: action) ? .saved : .notSaved
    }
}
