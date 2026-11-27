import Foundation

/// What the editor does when an open file changes on disk (Claude edits it, git checks out a branch): the rule
/// that unsaved edits and changes made elsewhere never overwrite each other without the user choosing.
enum DiskChange: Equatable {
    /// Nothing that matters changed: our own save, a touch, git writing the same bytes.
    case none
    /// No unsaved edits: show what is on disk now.
    case reload
    /// Unsaved edits, and the file on disk is different from both what was read and what is in the editor: the
    /// user chooses (Reload, or Keep mine).
    case ask
    /// The disk now holds exactly what the editor has: nothing is unsaved any more.
    case adopt

    /// - Parameters:
    ///   - base: the file as the editor last read or wrote it; nil after the user kept their text over a deletion.
    ///   - disk: the file now; nil when it is gone.
    ///   - edited: the editor's text as it would be saved, or nil when there are no unsaved edits.
    static func decide(base: Data?, disk: Data?, edited: Data?) -> DiskChange {
        if disk == base { return .none }
        guard let edited else { return .reload }
        if disk == edited { return .adopt }
        return .ask
    }
}

/// Whether a save may write: only while the file on disk is still what the editor last read or wrote. Anything
/// else changed it since, and saving would throw that change away unseen, so the user is asked first.
enum SaveCheck: Equatable {
    case write
    case conflict

    static func decide(base: Data?, disk: Data?) -> SaveCheck {
        disk == base ? .write : .conflict
    }
}
