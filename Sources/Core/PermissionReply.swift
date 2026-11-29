import Foundation

/// The app's answer to a `can_use_tool` request, exactly as it goes over the wire (CLI 2.1.330, see the probes'
/// PROTOCOL.md). The CLI checks this shape itself: an allow may carry `updatedInput` (an object) and
/// `updatedPermissions` (a list of the CLI's own permission updates, such as the request's `permission_suggestions`);
/// a deny carries a `message`, which reaches the model as the tool's error result.
enum PermissionReply: Equatable {
    case allow(updatedInput: [String: JSONValue], updatedPermissions: [JSONValue] = [])
    case deny(message: String)

    /// The decision object: `{"behavior":"allow",…}` or `{"behavior":"deny","message":…}`.
    var decision: JSONValue {
        switch self {
        case .allow(let input, let permissions):
            var object: [String: JSONValue] = ["behavior": .string("allow"), "updatedInput": .object(input)]
            if !permissions.isEmpty { object["updatedPermissions"] = .array(permissions) }
            return .object(object)
        case .deny(let message):
            return .object(["behavior": .string("deny"), "message": .string(message)])
        }
    }

    /// The whole line the app writes: a `control_response` that answers request `requestID`.
    func line(requestID: String) -> JSONValue {
        .object([
            "type": .string("control_response"),
            "response": .object(["subtype": .string("success"), "request_id": .string(requestID), "response": decision]),
        ])
    }

    var isAllow: Bool { if case .allow = self { return true } else { return false } }
}

/// The messages initd sends back to Claude when the user says no, in one place so tests can pin them.
enum DenyMessage {
    static let declined = "The user declined this."
    static let stopped = "The user stopped this turn."
    static let skippedQuestion = "The user chose not to answer. Continue with your best judgement and say which assumption you made."

    /// A deny with the user's reason, when they gave one.
    static func declined(reason: String) -> String {
        let reason = reason.trimmingCharacters(in: .whitespacesAndNewlines)
        return reason.isEmpty ? declined : "The user declined this and said: \(reason)"
    }

    /// Several questions answered with one message typed in the composer: Claude reads the words itself.
    static func ownWords(_ text: String) -> String {
        "The user answered in their own words instead of picking options: \(text.trimmingCharacters(in: .whitespacesAndNewlines))"
    }

    /// "Keep planning" with the user's feedback. The CLI keeps the session in plan mode and asks for a revised plan.
    static func keepPlanning(feedback: String) -> String {
        let feedback = feedback.trimmingCharacters(in: .whitespacesAndNewlines)
        return feedback.isEmpty
            ? "The user wants to keep planning before anything changes. Refine the plan, then present it again."
            : "Keep planning. The user's feedback on the plan: \(feedback)"
    }
}
