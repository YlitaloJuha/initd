import Foundation

/// Something in a conversation that waits for the user: a tool to allow, a question to answer or a plan to approve.
/// `Conversation.pendingAnswer` holds at most one; the sidebar, dock and notifications read it from there.
struct PendingAnswer: Equatable {
    enum Kind: Equatable {
        case permission
        case question([UserQuestion])
        case plan(PlanProposal)
    }

    let request: PermissionRequest
    let kind: Kind

    /// Sorts a request by the tool's real name. A question whose input cannot be read stays a plain permission.
    init(_ request: PermissionRequest, planFileReader: (String) -> String? = PlanProposal.readFile) {
        self.request = request
        switch request.toolName {
        case "AskUserQuestion":
            if let questions = UserQuestion.parse(request.input) { kind = .question(questions) } else { kind = .permission }
        case "ExitPlanMode":
            kind = .plan(PlanProposal(input: request.input, readFile: planFileReader))
        default:
            kind = .permission
        }
    }

    var isPermission: Bool { if case .permission = kind { return true } else { return false } }

    /// A short line for the window subtitle and the sidebar.
    var waitingText: String {
        switch kind {
        case .permission: return "Waiting for you"
        case .question: return "Claude asked you a question"
        case .plan: return "Plan waiting for approval"
        }
    }
}

/// The plan in an `ExitPlanMode` request. Recorded with CLI 2.1.330: the input carries `plan` (markdown). Older
/// versions pointed at a file instead (`planFilePath`), so that is read when there is no inline plan.
struct PlanProposal: Equatable {
    /// The plan's markdown, or nil when the CLI sent none.
    var markdown: String?
    var filePath: String?

    init(input: [String: JSONValue], readFile: (String) -> String? = PlanProposal.readFile) {
        filePath = input["planFilePath"]?.string
        let inline = input["plan"]?.string?.trimmingCharacters(in: .whitespacesAndNewlines)
        if let inline, !inline.isEmpty {
            markdown = inline
        } else if let path = filePath, let text = readFile(path)?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty {
            markdown = text
        }
    }

    static func readFile(_ path: String) -> String? {
        try? String(contentsOfFile: (path as NSString).expandingTildeInPath, encoding: .utf8)
    }
}
