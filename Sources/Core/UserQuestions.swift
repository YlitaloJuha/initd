import Foundation

/// One question from Claude's `AskUserQuestion` tool. The input is
/// `{"questions":[{"question","header","options":[{"label","description"}],"multiSelect"}]}` (recorded, CLI 2.1.330).
struct UserQuestion: Codable, Equatable {
    struct Option: Codable, Equatable {
        var label: String
        var description: String
    }

    var question: String
    var header: String
    var options: [Option]
    var multiSelect: Bool

    /// The questions in a request's input, or nil when the input is not a list of questions this app can show.
    static func parse(_ input: [String: JSONValue]) -> [UserQuestion]? {
        guard let list = input["questions"]?.array, !list.isEmpty else { return nil }
        var questions: [UserQuestion] = []
        for item in list {
            guard let text = item["question"]?.string, !text.isEmpty else { return nil }
            let options = (item["options"]?.array ?? []).compactMap { option -> Option? in
                guard let label = option["label"]?.string, !label.isEmpty else { return nil }
                return Option(label: label, description: option["description"]?.string ?? "")
            }
            questions.append(UserQuestion(question: text, header: item["header"]?.string ?? "", options: options, multiSelect: item["multiSelect"]?.bool == true))
        }
        return questions
    }
}

/// What the user picked for one question: option labels, and free text typed into "Other".
struct QuestionAnswer: Equatable {
    var labels: [String] = []
    var other: String = ""

    var otherText: String { other.trimmingCharacters(in: .whitespacesAndNewlines) }
    var isAnswered: Bool { !labels.isEmpty || !otherText.isEmpty }

    /// The answer as one string, the form the CLI reads. Multi-select answers are comma-separated: the CLI's own
    /// schema says "multi-select answers are comma-separated", and its UI joins labels with ", ", writing a label
    /// that itself holds ", " or a double quote as a JSON string, so the list still splits back exactly
    /// (read from the CLI 2.1.330 binary; not yet exercised in a recording). "Other" text goes last, as typed.
    var value: String {
        var parts = labels.map { label in
            label.contains(", ") || label.contains("\"") ? JSONValue.string(label).json : label
        }
        if !otherText.isEmpty { parts.append(otherText) }
        return parts.joined(separator: ", ")
    }
}

enum QuestionReply {
    /// The allow that answers: `updatedInput` is the input as received plus `answers` (question text -> answer).
    /// Unanswered questions are left out of `answers`.
    static func allow(input: [String: JSONValue], questions: [UserQuestion], answers: [QuestionAnswer]) -> PermissionReply {
        var map: [String: JSONValue] = [:]
        for (question, answer) in zip(questions, answers) where answer.isAnswered {
            map[question.question] = .string(answer.value)
        }
        var updated = input
        updated["answers"] = .object(map)
        return .allow(updatedInput: updated)
    }

    /// The note left in the transcript after answering: "Colour → Blue · Size → Large".
    static func summary(questions: [UserQuestion], answers: [QuestionAnswer]) -> String {
        zip(questions, answers).filter { $0.1.isAnswered }.map { question, answer in
            let name = question.header.isEmpty ? question.question : question.header
            return "\(name) → \(answer.value)"
        }.joined(separator: " · ")
    }
}
