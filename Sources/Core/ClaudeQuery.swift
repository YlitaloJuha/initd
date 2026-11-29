import Foundation

/// Claude's question (`AskUserQuestion`) or plan (`ExitPlanMode`) as the conversation shows it, where it was asked: live
/// with its options or its plan while it waits, then folded to one line saying the answer. A transcript entry, saved
/// with the conversation, so an answered question stays readable.
///
/// How the answer is built while it waits is `QuestionDraft`; what goes back to the CLI is `QuestionReply` and
/// `DenyMessage`; which row takes the keys is `QueryRows`.
struct ClaudeQuery: Codable, Equatable {
    enum Kind: Codable, Equatable {
        case questions([UserQuestion])
        /// The plan's markdown, or nil when the CLI sent none.
        case plan(markdown: String?)
    }

    enum Outcome: String, Codable {
        /// Options picked or "Other" typed, in the row.
        case answered
        /// A message typed in the composer while the question waited, sent as the answer.
        case ownWords
        case skipped
        case approved
        case keptPlanning
        /// The turn ended (stopped, or the CLI withdrew the request) before anyone answered.
        case unanswered
    }

    /// The CLI's request id: the live request this row stands for, while it waits.
    var requestID: String
    var kind: Kind
    var outcome: Outcome?
    /// Each question's answer as sent ("Blue", "Tests, Lint"); empty for one left unanswered.
    var answers: [String]?
    /// What the user wrote: their own-words answer, or their notes with "Keep planning".
    var note: String?

    init(requestID: String, kind: Kind) {
        self.requestID = requestID
        self.kind = kind
    }

    /// The row for a waiting question or plan; nil for a permission, which has its own row (`PermissionAsk`).
    init?(_ pending: PendingAnswer) {
        switch pending.kind {
        case .permission: return nil
        case .question(let questions): self.init(requestID: pending.request.requestID, kind: .questions(questions))
        case .plan(let plan): self.init(requestID: pending.request.requestID, kind: .plan(markdown: plan.markdown))
        }
    }

    var isAnswered: Bool { outcome != nil }
    var isPlan: Bool { if case .plan = kind { return true } else { return false } }

    var questions: [UserQuestion] {
        if case .questions(let list) = kind { return list }
        return []
    }

    /// "Claude asks", "Claude has 2 questions", "Claude's plan".
    var title: String {
        switch kind {
        case .plan: return "Claude's plan"
        case .questions(let list): return list.count == 1 ? "Claude asks" : "Claude has \(list.count) questions"
        }
    }

    /// What the plan is about: its first heading, else its first line, short. Empty without a plan.
    var planName: String {
        guard case .plan(let markdown?) = kind else { return "" }
        let lines = markdown.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        let heading = lines.first { $0.hasPrefix("#") } ?? lines.first ?? ""
        var name = heading.drop { $0 == "#" }.trimmingCharacters(in: .whitespaces)
        if name.lowercased().hasPrefix("plan:") { name = name.dropFirst(5).trimmingCharacters(in: .whitespaces) }
        return PermissionAsk.cut(name, to: 60)
    }

    /// The one line an answered row folds to: "Answered · Colour → Blue", "Plan approved · Add a health check".
    var foldedLine: String {
        let note = note?.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "\n", with: " ") ?? ""
        let quoted = note.isEmpty ? "" : " · “\(PermissionAsk.cut(note, to: 80))”"
        let named = planName.isEmpty ? "" : " · \(planName)"
        switch (kind, outcome) {
        case (.plan, .approved): return "Plan approved" + named
        case (.plan, .keptPlanning): return "Kept planning" + (note.isEmpty ? named : quoted)
        case (.plan, .ownWords): return "Kept planning" + (note.isEmpty ? named : quoted)
        case (.plan, _): return "Plan not answered" + named
        case (.questions(let list), .answered): return "Answered · " + Self.summary(list, answers ?? [])
        case (.questions, .ownWords): return "Answered in your words" + quoted
        case (.questions(let list), .skipped): return "Skipped · " + Self.name(list.first)
        case (.questions(let list), _): return "Not answered · " + Self.name(list.first)
        }
    }

    /// "Colour → Blue · Checks → Tests, Lint": each answered question by its header (or its text) and the answer.
    static func summary(_ questions: [UserQuestion], _ answers: [String]) -> String {
        zip(questions, answers).filter { !$0.1.isEmpty }.map { "\(name($0.0)) → \($0.1)" }.joined(separator: " · ")
    }

    private static func name(_ question: UserQuestion?) -> String {
        guard let question else { return "" }
        return question.header.isEmpty ? PermissionAsk.cut(question.question, to: 60) : question.header
    }
}

/// The answers being picked in a waiting question's row: options chosen, "Other" typed, and which question the
/// number keys speak to. Kept by the conversation while the question waits, so a row drawn again keeps them.
struct QuestionDraft: Equatable {
    let questions: [UserQuestion]
    private(set) var answers: [QuestionAnswer]

    init(_ questions: [UserQuestion]) {
        self.questions = questions
        answers = Array(repeating: QuestionAnswer(), count: questions.count)
    }

    /// Every question has an answer, so it can be sent.
    var isComplete: Bool { answers.allSatisfy(\.isAnswered) }

    /// Each answer as the CLI reads it; empty for one not answered.
    var values: [String] { answers.map { $0.isAnswered ? $0.value : "" } }

    /// The question the number keys pick in: the first one not answered yet, else the last.
    var focused: Int {
        answers.firstIndex { !$0.isAnswered } ?? max(0, questions.count - 1)
    }

    func isPicked(_ option: Int, in question: Int) -> Bool {
        guard questions.indices.contains(question), questions[question].options.indices.contains(option) else { return false }
        return answers[question].labels.contains(questions[question].options[option].label)
    }

    /// Chooses an option. One-answer questions take it in place of the last (and drop any "Other" text);
    /// several-answer questions toggle it, keeping the order Claude offered them in.
    mutating func pick(_ option: Int, in question: Int) {
        guard questions.indices.contains(question), questions[question].options.indices.contains(option) else { return }
        let label = questions[question].options[option].label
        if questions[question].multiSelect {
            if let at = answers[question].labels.firstIndex(of: label) { answers[question].labels.remove(at: at) } else { answers[question].labels.append(label) }
            let order = questions[question].options.map(\.label)
            answers[question].labels.sort { (order.firstIndex(of: $0) ?? 0) < (order.firstIndex(of: $1) ?? 0) }
        } else {
            answers[question].labels = [label]
            answers[question].other = ""
        }
    }

    /// Text typed into a question's "Other". For a one-answer question it replaces a picked option.
    mutating func type(_ text: String, in question: Int) {
        guard questions.indices.contains(question) else { return }
        answers[question].other = text
        if !questions[question].multiSelect, !answers[question].otherText.isEmpty { answers[question].labels = [] }
    }

    /// A number key: picks option `number` (1 is the first) in the focused question. False when there is no such
    /// option. A one-answer question that is answered moves the focus on, so 1 then 2 answers two questions.
    @discardableResult
    mutating func pick(number: Int) -> Bool {
        let question = focused
        guard questions.indices.contains(question), number >= 1, number <= questions[question].options.count else { return false }
        pick(number - 1, in: question)
        return true
    }
}

/// What a message typed in the composer does while a question or plan waits: it is the answer, as far as the CLI
/// can take it. One question takes it as its "Other" answer; several can't be split, so Claude hears the words and
/// reads them itself; a plan takes it as notes to keep planning.
enum TypedAnswer: Equatable {
    case answers([QuestionAnswer])
    case decline(message: String)
    case keepPlanning(notes: String)

    static func make(_ text: String, for kind: ClaudeQuery.Kind) -> TypedAnswer {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        switch kind {
        case .plan: return .keepPlanning(notes: text)
        case .questions(let list) where list.count == 1: return .answers([QuestionAnswer(labels: [], other: text)])
        case .questions: return .decline(message: DenyMessage.ownWords(text))
        }
    }
}

/// Which question or plan row is live: the one waiting for the request that is pending. It takes the number keys
/// and Return only while it is the latest thing in the conversation, so a key never answers something out of view
/// behind newer messages.
enum QueryRows {
    /// The waiting row for `pendingID`: unanswered, with that request id.
    static func live(in entries: [TranscriptEntry], pendingID: String?) -> Int? {
        guard let pendingID else { return nil }
        return entries.indices.last { index in
            if case .query(let query) = entries[index] { return query.requestID == pendingID && !query.isAnswered }
            return false
        }
    }

    /// True when nothing that speaks came after `index`: no message, reply, request or other question. Quiet entries
    /// (steps, notes, pictures) don't count.
    static func isLatest(_ index: Int, in entries: [TranscriptEntry]) -> Bool {
        guard entries.indices.contains(index) else { return false }
        return !entries[(index + 1)...].contains { [.prompt, .reply, .ask, .query, .output, .error].contains($0.kind) }
    }

    /// The row the keys go to: live and latest.
    static func keyed(in entries: [TranscriptEntry], pendingID: String?) -> Int? {
        guard let index = live(in: entries, pendingID: pendingID), isLatest(index, in: entries) else { return nil }
        return index
    }
}
