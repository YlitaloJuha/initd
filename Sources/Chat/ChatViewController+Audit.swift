import Foundation

/// The audit log: every allow and deny the app sees, per conversation, as `AuditRecord` lines in
/// `logs/<conversation>.jsonl`. It survives the CLI's own clean-up, and it is read through Session ▸ Show Decisions.
extension ChatViewController {
    static let auditLog: AuditLogWriter = {
        let writer = AuditLogWriter(folder: AppSupport.folder.appendingPathComponent("logs"))
        writer.prune()
        return writer
    }()

    func auditStem(_ conversation: Conversation) -> String {
        ConversationStem.name(repoName: conversation.target.repo.name, id: conversation.target.id)
    }

    /// Records one decision on a tool request.
    func audit(_ request: PermissionRequest, allowed: Bool, by decider: AuditDecider, note: String? = nil, in conversation: Conversation) {
        let record = AuditRecord.permission(tool: request.toolName, input: request.input, requestID: request.requestID, toolUseID: request.toolUseID,
                                            allowed: allowed, decider: decider, note: note, sessionID: conversation.session.sessionID)
        Self.auditLog.append(record, stem: auditStem(conversation))
    }

    /// Records a refusal the CLI made by its own rules; the app only hears of it afterwards.
    func audit(_ denial: Denial, in conversation: Conversation) {
        let record = AuditRecord.permission(tool: denial.toolName, input: [:], requestID: nil, toolUseID: denial.toolUseID, allowed: false,
                                            decider: .cliRule(reason: denial.reason ?? "no reason given"), note: denial.message,
                                            sessionID: conversation.session.sessionID)
        Self.auditLog.append(record, stem: auditStem(conversation))
    }

    /// Writes the readable page for the conversation in front, next to its log, and returns it for the reader.
    func auditPage() -> URL? {
        guard let conversation = current else { return nil }
        let stem = auditStem(conversation)
        let page = AuditPage.markdown(title: conversation.target.title, records: Self.auditLog.records(stem: stem),
                                     root: conversation.target.workingCopy.path)
        let url = Self.auditLog.folder.appendingPathComponent(stem + ".md")
        try? FileManager.default.createDirectory(at: Self.auditLog.folder, withIntermediateDirectories: true)
        guard (try? page.write(to: url, atomically: true, encoding: .utf8)) != nil else { return nil }
        return url
    }

    /// `-open auditdemo`: a few decisions of each kind in the conversation in front, for a screenshot of the page.
    func previewAudit() {
        guard let conversation = current else { return }
        func request(_ id: String, _ tool: String, _ input: [String: JSONValue]) -> PermissionRequest {
            PermissionRequest(requestID: id, toolName: tool, input: input, suggestions: [], toolUseID: "toolu_\(id)")
        }
        audit(request("a1", "Bash", ["command": .string("git status && git log --oneline | head -5")]), allowed: true,
              by: .gitPolicy(rule: AuditRecord.gitRule("git status && git log --oneline | head -5")), in: conversation)
        audit(request("a2", "Edit", ["file_path": .string(conversation.target.workingCopy.appendingPathComponent("src/cart.ts").path)]),
              allowed: true, by: .user, in: conversation)
        audit(request("a3", "Bash", ["command": .string("npm test")]), allowed: true, by: .allowSimilar(rules: ["Bash(npm test:*)"]), in: conversation)
        audit(request("a4", "Bash", ["command": .string("rm -rf build && npm run build")]), allowed: false, by: .user,
              note: "Keep the old build for now", in: conversation)
        audit(request("a5", "WebFetch", ["url": .string("https://example.com/docs")]), allowed: true, by: .notification, in: conversation)
        audit(Denial(toolName: "Read", toolUseID: "toolu_a6", reason: "deny rule", message: "Permission to read .env was denied"), in: conversation)
        audit(request("a7", "Bash", ["command": .string("git push --force")]), allowed: false, by: .stopped, in: conversation)
        Self.auditLog.flush()
    }
}
