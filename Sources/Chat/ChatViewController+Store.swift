import AppKit

/// Keeping conversations between launches.
///
/// Each conversation is stored as rich text plus the id of its Claude session, so reopening the app
/// shows the history and the next message continues the same session.
extension ChatViewController {
    private static let storeFolder: URL = {
        let folder = AppSupport.folder.appendingPathComponent("conversations")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }()

    private func storeURL(_ target: ChatTarget, _ suffix: String) -> URL {
        // A short stable name derived from the repo path and branch.
        var hash: UInt64 = 5381
        for byte in target.id.utf8 { hash = hash &* 33 &+ UInt64(byte) }
        return Self.storeFolder.appendingPathComponent("\(target.repo.name)-\(String(hash, radix: 16)).\(suffix)")
    }

    func save(_ conversation: Conversation) {
        let storage = conversation.storage
        let range = NSRange(location: 0, length: storage.length)
        guard storage.length > 0, let data = storage.rtf(from: range, documentAttributes: [:]) else { return }
        try? data.write(to: storeURL(conversation.target, "rtf"), options: .atomic)
        if let id = conversation.session.sessionID {
            try? id.write(to: storeURL(conversation.target, "session"), atomically: true, encoding: .utf8)
        }
        // What the session started with, so a later restore can say if the house rules changed.
        PromptLedger.save(conversation.launch.prompt, to: storeURL(conversation.target, "prompt"))
    }

    func restore(_ conversation: Conversation) -> Bool {
        guard let data = try? Data(contentsOf: storeURL(conversation.target, "rtf")),
              let text = NSAttributedString(rtf: data, documentAttributes: nil), text.length > 0
        else { return false }
        // RTF stores plain colours; put the theme's own back so the transcript follows light and dark.
        let restored = NSMutableAttributedString(attributedString: text)
        let whole = NSRange(location: 0, length: restored.length)
        for attribute in [NSAttributedString.Key.foregroundColor, .backgroundColor] {
            restored.enumerateAttribute(attribute, in: whole) { value, range, _ in
                if let color = value as? NSColor { restored.addAttribute(attribute, value: Theme.rethemed(color, fill: attribute == .backgroundColor), range: range) }
            }
        }
        conversation.storage.setAttributedString(restored)
        if let note = PromptLedger.noteOnRestore(conversation.launch.prompt, storedAt: storeURL(conversation.target, "prompt")) {
            append(note + "\n", ChatStyle.note, to: conversation)
        }
        if let id = try? String(contentsOf: storeURL(conversation.target, "session"), encoding: .utf8), !id.isEmpty {
            conversation.session.resume(id.trimmingCharacters(in: .whitespacesAndNewlines))
        }
        return true
    }

    func forget(_ conversation: Conversation) {
        for suffix in ["rtf", "session", "prompt"] { try? FileManager.default.removeItem(at: storeURL(conversation.target, suffix)) }
    }

    /// Keeps the transcript but not the Claude session it was resuming.
    func forgetSession(of conversation: Conversation) {
        try? FileManager.default.removeItem(at: storeURL(conversation.target, "session"))
    }
}
