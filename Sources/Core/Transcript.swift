import Foundation

/// One tool call in a turn, as the conversation shows it: a one-line title, what went in and what came out.
struct TranscriptStep: Codable, Equatable {
    /// The CLI's tool-use id, to match the result to the call.
    var id: String
    var tool: String
    /// The short detail after the tool's name: a file name, a command, a pattern. Empty when there is none.
    var detail: String
    /// What the tool was given, as readable text (the command, the file and the edit, or the input as JSON).
    var input: String
    /// The start of what it returned; nil until it finished.
    var output: String?
    var failed = false
    var finished = false
    /// Called by a subagent rather than by Claude itself.
    var subagent = false

    /// "Read · README.md", "Bash · npm test"; a subagent's step says so.
    var title: String {
        let base = detail.isEmpty ? tool : "\(tool) · \(detail)"
        return subagent ? "Subagent · " + base : base
    }
}

/// The steps of one turn, shown as one line that opens into the list.
struct StepGroup: Codable, Equatable {
    enum State: String, Codable { case running, succeeded, failed }

    var steps: [TranscriptStep] = []
    var state: State = .running
    var started: Date
    /// When the last step finished, or the turn ended.
    var ended: Date?
}

/// The quiet line at the end of a turn.
struct TurnFooter: Codable, Equatable {
    var ended: Date
    var durationMs: Int?
    /// What this turn cost, when the CLI reported it.
    var costUSD: Double?
    var failed = false
    /// For the footer's detail popover (`TipText.turnCost`), when the CLI said: tokens in (and from cache) and
    /// out over the turn, its model calls and the model. Optional, so footers saved before them still load and
    /// save without the keys.
    var inputTokens: Int? = nil
    var outputTokens: Int? = nil
    var cacheReadTokens: Int? = nil
    var steps: Int? = nil
    var model: String? = nil

    /// What the footer's popover says.
    var tip: TipDetail {
        TipText.turnCost(costUSD, durationMs: durationMs, inputTokens: inputTokens, outputTokens: outputTokens, cacheRead: cacheReadTokens,
                         model: model, steps: steps)
    }
}

/// What a note is about; each kind has its own small glyph. `houseRules` is no longer written; it stays so that
/// conversations saved with a house-rules note still load.
enum NoteKind: String, Codable {
    case info, houseRules, readOnly, declined, answered, stopped, context, retry

    /// The kind of a note from its words. Notes are written in a few fixed forms (in this app's own code), so the
    /// start of the text is enough to tell them apart.
    static func classify(_ text: String) -> NoteKind {
        let prefixes: [(String, NoteKind)] = [
            ("House rules", .houseRules), ("Read-only", .readOnly), ("Declined", .declined), ("Stopped", .stopped),
            ("You answered", .answered), ("You approved", .answered), ("You skipped", .answered), ("You asked Claude", .answered),
            ("Allowed similar", .answered), ("Context cleared", .context), ("Compacted", .context),
        ]
        return prefixes.first { text.hasPrefix($0.0) }?.1 ?? .info
    }
}

/// One block of the conversation document. The transcript is a list of these; the text view shows them rendered,
/// and they are what is saved, so a restored conversation renders exactly as a live one.
enum TranscriptEntry: Codable, Equatable {
    case prompt(text: String, date: Date)
    /// Claude's reply as markdown.
    case reply(markdown: String)
    case steps(StepGroup)
    case note(kind: NoteKind, text: String)
    /// Command or run output, shown in the code font.
    case output(text: String)
    /// What a slash command printed: Claude Code writes it as markdown.
    case command(text: String)
    case error(text: String)
    case turnEnd(TurnFooter)
    /// What the turn changed, with evidence and flags: the "Review this turn" block under the footer.
    case review(TurnRecord)
    /// A conversation saved by an earlier build as rich text, kept as it was.
    case legacy(rtf: Data)
    /// Pictures the turn produced or looked at: tool results, image files it wrote, images in its reply.
    case images([TranscriptImage])
    /// A tool request where it happened: waiting with its preview and answers, then folded to its answer.
    case ask(PermissionAsk)
    /// Claude's question or plan where it was asked: live with its options or plan, then folded to its answer.
    case query(ClaudeQuery)

    enum Kind { case prompt, reply, steps, note, output, error, turnEnd, review, legacy, images, ask, query }

    var kind: Kind {
        switch self {
        case .prompt: .prompt
        case .reply: .reply
        case .steps: .steps
        case .note: .note
        case .output, .command: .output
        case .error: .error
        case .turnEnd: .turnEnd
        case .review: .review
        case .legacy: .legacy
        case .images: .images
        case .ask: .ask
        case .query: .query
        }
    }

    /// Plain text of the entry, for "the last line" in a notification and for search.
    var plainText: String {
        switch self {
        case .prompt(let text, _), .reply(let text), .note(_, let text), .output(let text), .command(let text), .error(let text): text
        case .steps(let group): group.steps.map(\.title).joined(separator: "\n")
        case .images(let images): images.map(\.caption).joined(separator: "\n")
        case .ask(let ask): ask.isAnswered ? ask.foldedLine : ask.title
        case .query(let query): query.isAnswered ? query.foldedLine : query.title
        case .turnEnd, .review, .legacy: ""
        }
    }
}

extension Transcript {
    /// The review block of the latest turn that has one, if no prompt came after it (an undo applies only there).
    var latestReview: (index: Int, record: TurnRecord)? {
        for index in entries.indices.reversed() {
            switch entries[index] {
            case .review(let record): return (index, record)
            case .prompt: return nil
            default: continue
            }
        }
        return nil
    }

    /// The review block of a turn, by its message uuid.
    func review(id: String) -> (index: Int, record: TurnRecord)? {
        for index in entries.indices.reversed() {
            if case .review(let record) = entries[index], record.id == id { return (index, record) }
        }
        return nil
    }
}

/// The conversation as a document: its entries and the little state needed while a turn streams in.
/// Foundation only, so the bookkeeping (which group a step joins, when a turn's line ends) is tested.
final class Transcript {
    private(set) var entries: [TranscriptEntry] = []

    /// The steps group of the turn that is running.
    private(set) var turnSteps: Int?
    /// The reply that is streaming in, and how much of its markdown is already rendered (UTF-16 units).
    private(set) var openReply: Int?
    var replySettled = 0
    /// A retry note, replaced in place while it is still the last entry.
    private(set) var retryNote: Int?
    /// The running turn's pictures: one entry that grows as tool results, written files and reply images arrive.
    private(set) var turnImages: Int?
    /// Groups opened into their list, and steps opened to their input and output ("group/step"). Not saved.
    var expanded = Set<Int>()
    var openSteps = Set<String>()
    /// When the running turn's prompt was sent.
    var turnStarted: Date?

    init(entries: [TranscriptEntry] = []) {
        self.entries = entries
    }

    /// Notes never count: a conversation with only the read-only note is still empty.
    var hasTurns: Bool {
        entries.contains { [.prompt, .reply, .steps, .legacy].contains($0.kind) }
    }

    func entry(_ index: Int) -> TranscriptEntry? {
        entries.indices.contains(index) ? entries[index] : nil
    }

    @discardableResult
    func append(_ entry: TranscriptEntry) -> Int {
        if case .prompt = entry {
            turnSteps = nil
            openReply = nil
            turnImages = nil
        }
        entries.append(entry)
        return entries.count - 1
    }

    func replace(_ index: Int, with entry: TranscriptEntry) {
        guard entries.indices.contains(index) else { return }
        entries[index] = entry
    }

    func removeAll() {
        entries = []
        turnSteps = nil
        openReply = nil
        retryNote = nil
        turnImages = nil
        expanded = []
        openSteps = []
    }

    // MARK: Pictures

    /// Adds pictures to the running turn's images entry, creating it where the first one arrives. A picture already
    /// shown in this turn (same file, or same bytes) is not added twice. Nil when nothing new was added.
    func addImages(_ images: [TranscriptImage]) -> (index: Int, isNew: Bool)? {
        var existing: [TranscriptImage] = []
        if let index = turnImages, case .images(let shown) = entries[index] { existing = shown }
        var added = existing
        for image in images where !added.contains(where: { $0.isSamePicture(as: image) }) { added.append(image) }
        guard added.count > existing.count else { return nil }
        if let index = turnImages {
            entries[index] = .images(added)
            return (index, false)
        }
        let index = append(.images(added))
        turnImages = index
        return (index, true)
    }

    // MARK: Steps

    /// Adds a step to the turn's group, creating the group where the first step happens.
    /// Returns the group's index and whether it is new.
    func addStep(_ step: TranscriptStep, at date: Date) -> (index: Int, isNew: Bool) {
        if let index = turnSteps, case .steps(var group) = entries[index] {
            group.steps.append(step)
            group.state = .running
            entries[index] = .steps(group)
            return (index, false)
        }
        let index = append(.steps(StepGroup(steps: [step], started: date)))
        turnSteps = index
        return (index, true)
    }

    /// Closes the turn's steps line where it is, so later steps start a new one below. Used when the user answers
    /// a card (a plan, a question): what Claude does next is a new phase, and its steps belong under the answer.
    /// Returns the closed group's index.
    func closeSteps() -> Int? {
        guard let index = turnSteps, case .steps(var group) = entries[index] else { return nil }
        turnSteps = nil
        group.state = .succeeded
        if group.ended == nil { group.ended = group.steps.isEmpty ? group.started : Date() }
        for position in group.steps.indices { group.steps[position].finished = true }
        entries[index] = .steps(group)
        return index
    }

    /// True when the running turn has a step with this tool-use id.
    func hasStep(_ id: String) -> Bool {
        guard let index = turnSteps, case .steps(let group) = entries[index] else { return false }
        return group.steps.contains { $0.id == id }
    }

    /// Records a step's result. Returns the index of the group that changed. The step is looked for in the open
    /// group, then in the turn's earlier ones: a group closed by an answer (`closeSteps`) may still hold the step that
    /// was waiting for it.
    func finishStep(id: String, failed: Bool, output: String?, at date: Date) -> Int? {
        guard let index = stepGroup(holding: id), case .steps(var group) = entries[index],
              let position = group.steps.lastIndex(where: { $0.id == id })
        else { return nil }
        group.steps[position].finished = true
        group.steps[position].failed = group.steps[position].failed || failed
        if let output { group.steps[position].output = output }
        group.ended = date
        entries[index] = .steps(group)
        return index
    }

    /// The group of the running turn that holds step `id`: the open one first, then earlier ones back to the prompt.
    private func stepGroup(holding id: String) -> Int? {
        if let index = turnSteps, case .steps(let group) = entries[index], group.steps.contains(where: { $0.id == id }) { return index }
        for index in entries.indices.reversed() {
            switch entries[index] {
            case .prompt: return nil
            case .steps(let group) where group.steps.contains(where: { $0.id == id }): return index
            default: continue
            }
        }
        return nil
    }

    // MARK: Permission requests

    /// Adds a waiting request where the conversation is now. Returns its index.
    @discardableResult
    func addAsk(_ ask: PermissionAsk) -> Int {
        append(.ask(ask))
    }

    /// The request's row, by the CLI's request id.
    func ask(requestID: String) -> (index: Int, ask: PermissionAsk)? {
        for index in entries.indices.reversed() {
            if case .ask(let ask) = entries[index], ask.requestID == requestID { return (index, ask) }
        }
        return nil
    }

    /// Records the answer to a waiting request. Returns its index; nil when there is no such row or it was answered.
    @discardableResult
    func answerAsk(requestID: String, _ answer: PermissionAsk.Answer, note: String? = nil) -> Int? {
        guard let (index, ask) = ask(requestID: requestID), !ask.isAnswered else { return nil }
        var answered = ask
        answered.answer = answer
        let note = note?.trimmingCharacters(in: .whitespacesAndNewlines)
        answered.note = note?.isEmpty == false ? note : nil
        entries[index] = .ask(answered)
        expanded.remove(index) // answered, it folds to its line
        return index
    }

    /// Every request still waiting, question and plan included, is marked as not answered (the turn ended, or the
    /// conversation was opened again without its process). Returns the indexes that changed.
    @discardableResult
    func closeOpenAsks() -> [Int] {
        var changed: [Int] = []
        for index in entries.indices {
            switch entries[index] {
            case .ask(var ask) where !ask.isAnswered:
                ask.answer = .unanswered
                entries[index] = .ask(ask)
            case .query(var query) where !query.isAnswered:
                query.outcome = .unanswered
                entries[index] = .query(query)
            default:
                continue
            }
            changed.append(index)
        }
        return changed
    }

    // MARK: Questions and plans

    /// The question's or plan's row, by the CLI's request id.
    func query(requestID: String) -> (index: Int, query: ClaudeQuery)? {
        for index in entries.indices.reversed() {
            if case .query(let query) = entries[index], query.requestID == requestID { return (index, query) }
        }
        return nil
    }

    /// Records the answer to a waiting question or plan. Returns its index; nil when there is no such row or it was
    /// answered.
    @discardableResult
    func answerQuery(requestID: String, _ outcome: ClaudeQuery.Outcome, answers: [String]? = nil, note: String? = nil) -> Int? {
        guard let (index, query) = query(requestID: requestID), !query.isAnswered else { return nil }
        var answered = query
        answered.outcome = outcome
        answered.answers = answers
        let note = note?.trimmingCharacters(in: .whitespacesAndNewlines)
        answered.note = note?.isEmpty == false ? note : nil
        entries[index] = .query(answered)
        expanded.remove(index) // answered, it folds to its line
        return index
    }

    /// A request is answered, however: a permission's row or a question's, by request id. Nil when neither waits.
    @discardableResult
    func markUnanswered(requestID: String) -> Int? {
        answerAsk(requestID: requestID, .unanswered) ?? answerQuery(requestID: requestID, .unanswered)
    }

    /// Ends the turn: the steps line takes its final glyph, and a footer goes at the end.
    /// Returns the group that changed (if any) and the footer's index (nil when no footer is wanted).
    func endTurn(footer: TurnFooter?, failed: Bool) -> (group: Int?, footer: Int?) {
        var changed: Int?
        if let index = turnSteps, case .steps(var group) = entries[index] {
            group.state = failed ? .failed : .succeeded
            if group.ended == nil { group.ended = footer?.ended ?? Date() }
            for position in group.steps.indices where !group.steps[position].finished { group.steps[position].finished = true }
            entries[index] = .steps(group)
            changed = index
        }
        turnSteps = nil
        openReply = nil
        retryNote = nil
        turnImages = nil
        return (changed, footer.map { append(.turnEnd($0)) })
    }

    // MARK: Replies

    /// Adds streamed text to the open reply, starting one if needed. Returns its index and whether it is new.
    func appendReplyText(_ text: String) -> (index: Int, isNew: Bool) {
        if let index = openReply, case .reply(let markdown) = entries[index] {
            entries[index] = .reply(markdown: markdown + text)
            return (index, false)
        }
        replySettled = 0
        let index = append(.reply(markdown: text))
        openReply = index
        return (index, true)
    }

    /// The reply is complete. Returns its index.
    func endReply() -> Int? {
        defer { openReply = nil }
        return openReply
    }

    // MARK: Retries

    /// Shows a retry line, replacing the previous one while it is still the last entry. Returns (index, isNew).
    func showRetry(_ text: String) -> (index: Int, isNew: Bool) {
        let entry = TranscriptEntry.note(kind: .retry, text: text)
        if let index = retryNote, index == entries.count - 1 {
            entries[index] = entry
            return (index, false)
        }
        let index = append(entry)
        retryNote = index
        return (index, true)
    }

    // MARK: Saving

    /// The saved form. `entries` holds only the kinds every build since sessions can read; a turn's pictures sit
    /// beside them in `pictures`, and tool requests in `asks`, each with the place it takes in the conversation. A
    /// decoder skips a field it does not know, so a build without them still reads everything else, and the version
    /// stays 1 (a higher one would make those builds refuse the whole file). Without pictures or requests those fields
    /// are left out, so the file holds the same JSON earlier builds wrote (its keys in whatever order the encoder
    /// picks, as always).
    private struct Saved: Codable {
        var version: Int
        var entries: [TranscriptEntry]
        var pictures: [PlacedPictures]?
        /// Tool requests shown in the conversation, kept beside `entries` for the same reason as pictures.
        var asks: [PlacedAsk]?
        /// Claude's questions and plans, likewise.
        var queries: [PlacedQuery]?
    }

    static let formatVersion = 1

    func encoded() -> Data? {
        Self.encode(entries)
    }

    /// The saved form for the session's folder: picture bytes become files named by their content.
    func saved() -> SavedTranscript? {
        Self.saved(entries)
    }

    /// The saved form in one piece: picture bytes, if any, stay inside it (base64). For copies with no folder.
    static func encode(_ entries: [TranscriptEntry]) -> Data? {
        pack(entries, bytesAsFiles: false)?.json
    }

    /// The saved form, with each picture's bytes given back as a file to write beside it (`PictureFile.name`), so
    /// the JSON only refers to them.
    static func saved(_ entries: [TranscriptEntry]) -> SavedTranscript? {
        pack(entries, bytesAsFiles: true)
    }

    private static func pack(_ entries: [TranscriptEntry], bytesAsFiles: Bool) -> SavedTranscript? {
        var kept: [TranscriptEntry] = []
        var placed: [PlacedPictures] = []
        var asks: [PlacedAsk] = []
        var queries: [PlacedQuery] = []
        var files: [String: Data] = [:]
        for (index, entry) in entries.enumerated() {
            if case .ask(let ask) = entry {
                asks.append(PlacedAsk(at: index, ask: ask))
                continue
            }
            if case .query(let query) = entry {
                queries.append(PlacedQuery(at: index, query: query))
                continue
            }
            guard case .images(let images) = entry else {
                kept.append(entry)
                continue
            }
            let stored = images.map { image -> TranscriptImage in
                guard bytesAsFiles, let data = image.data else { return image }
                var image = image
                let name = PictureFile.name(for: data, mediaType: image.mediaType)
                files[name] = data
                image.file = name
                image.data = nil
                return image
            }
            placed.append(PlacedPictures(at: index, images: stored))
        }
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        let saved = Saved(version: formatVersion, entries: kept, pictures: placed.isEmpty ? nil : placed, asks: asks.isEmpty ? nil : asks,
                          queries: queries.isEmpty ? nil : queries)
        return (try? encoder.encode(saved)).map { SavedTranscript(json: $0, pictures: files) }
    }

    /// Nil when the data is not a transcript this build can read. Pictures go back to their places; a file saved by
    /// the rows spike, with pictures inside `entries`, reads too.
    static func decode(_ data: Data) -> [TranscriptEntry]? {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        guard let saved = try? decoder.decode(Saved.self, from: data), saved.version <= formatVersion else { return nil }
        var entries = saved.entries
        // Each side entry goes back to its index in the whole conversation; lowest first, so every index already
        // counts the ones put back before it.
        let placed = (saved.pictures ?? []).map { ($0.at, TranscriptEntry.images($0.images)) }
            + (saved.asks ?? []).map { ($0.at, TranscriptEntry.ask($0.ask)) }
            + (saved.queries ?? []).map { ($0.at, TranscriptEntry.query($0.query)) }
        for (at, entry) in placed.sorted(by: { $0.0 < $1.0 }) {
            entries.insert(entry, at: min(max(0, at), entries.count))
        }
        return entries
    }
}

/// A turn's pictures in the saved form, and their index in the whole conversation.
struct PlacedPictures: Codable, Equatable {
    var at: Int
    var images: [TranscriptImage]
}

/// A tool request in the saved form, and its index in the whole conversation.
struct PlacedAsk: Codable, Equatable {
    var at: Int
    var ask: PermissionAsk
}

/// A question or plan in the saved form, and its index in the whole conversation.
struct PlacedQuery: Codable, Equatable {
    var at: Int
    var query: ClaudeQuery
}

/// What saving a transcript into a session's folder writes: its JSON, and picture files by name.
struct SavedTranscript: Equatable {
    var json: Data
    var pictures: [String: Data]
}

// MARK: - Text

/// The short lines the transcript shows for steps and turns: plain text, so they are tested here.
enum TranscriptText {
    /// "42 s", "3 min 5 s", "1 h 4 min". Under a second reads "under 1 s".
    static func duration(ms: Int) -> String {
        let seconds = ms / 1000
        if seconds < 1 { return "under 1 s" }
        if seconds < 60 { return "\(seconds) s" }
        if seconds < 3600 {
            let rest = seconds % 60
            return rest == 0 ? "\(seconds / 60) min" : "\(seconds / 60) min \(rest) s"
        }
        let minutes = (seconds % 3600) / 60
        return minutes == 0 ? "\(seconds / 3600) h" : "\(seconds / 3600) h \(minutes) min"
    }

    /// "$0.04"; under a cent reads "under $0.01".
    static func cost(_ usd: Double) -> String {
        if usd < 0.005 { return "under $0.01" }
        return String(format: "$%.2f", usd)
    }

    /// "14:32 · 42 s · $0.04". `time` is the clock time, formatted by the caller in the user's locale.
    static func footer(time: String, _ footer: TurnFooter) -> String {
        var parts = [time]
        if let ms = footer.durationMs { parts.append(duration(ms: ms)) }
        if let usd = footer.costUSD, usd > 0 { parts.append(cost(usd)) }
        return parts.joined(separator: " · ")
    }

    /// What this turn cost: the CLI reports a running total for its process, which starts again after a relaunch.
    static func turnCost(total: Double?, previousTotal: Double?) -> Double? {
        guard let total else { return nil }
        guard let previousTotal, total >= previousTotal else { return total }
        return total - previousTotal
    }

    /// The folded line for a turn's steps. While running it names the latest step ("4 steps · Bash · go test");
    /// once done it sums them up ("4 steps · read 2 files, ran go test · 14 s").
    static func stepsLine(_ group: StepGroup) -> String {
        let top = group.steps.filter { !$0.subagent }
        let counted = top.isEmpty ? group.steps : top
        guard let latest = group.steps.last else { return "Steps" }
        let failures = group.steps.filter(\.failed).count
        let failed = failures == 0 ? "" : counted.count == 1 && failures == 1 ? " · failed" : " · \(failures) failed"
        let head = counted.count == 1 ? counted[0].title : "\(counted.count) steps"
        if group.state == .running {
            return counted.count == 1 ? head + failed : "\(head) · \(latest.title)" + failed
        }
        // Steps that took no noticeable time say nothing about it.
        let ms = group.ended.map { Int($0.timeIntervalSince(group.started) * 1000) } ?? 0
        let elapsed = ms >= 1000 ? " · " + duration(ms: ms) : ""
        if counted.count == 1 { return head + failed + elapsed }
        return "\(head) · \(summary(counted))" + failed + elapsed
    }

    /// The folded line of the row view: "12 steps · 4 files · 1 failed · 14 s" once done. While running it names the
    /// latest step instead ("3 steps · Bash · go test"), so there is something moving to read.
    static func foldedLine(_ group: StepGroup) -> String {
        let top = group.steps.filter { !$0.subagent }
        let counted = top.isEmpty ? group.steps : top
        guard let latest = group.steps.last else { return "Steps" }
        let head = counted.count == 1 ? "1 step" : "\(counted.count) steps"
        let failures = group.steps.filter(\.failed).count
        var parts = [head]
        if group.state == .running {
            parts.append(latest.title)
        } else {
            let files = filesTouched(group.steps)
            if files > 0 { parts.append(files == 1 ? "1 file" : "\(files) files") }
        }
        if failures > 0 { parts.append("\(failures) failed") }
        if group.state != .running, let ended = group.ended {
            let ms = Int(ended.timeIntervalSince(group.started) * 1000)
            if ms >= 1000 { parts.append(duration(ms: ms)) }
        }
        return parts.joined(separator: " · ")
    }

    /// How many different files the steps read or changed.
    static func filesTouched(_ steps: [TranscriptStep]) -> Int {
        let fileTools: Set<String> = ["Read", "Edit", "MultiEdit", "Write", "NotebookEdit"]
        let paths = steps.filter { fileTools.contains($0.tool) }.map { step -> String in
            // The input starts with the full path for these tools; the detail is only its last part.
            let first = step.input.split(separator: "\n", maxSplits: 1).first.map(String.init) ?? step.detail
            return first.components(separatedBy: " · ").first ?? first
        }
        return Set(paths.filter { !$0.isEmpty }).count
    }

    /// The mark before the steps line. A turn that ended well is a tick even if a step failed on the way (Claude
    /// recovered), unless every step failed.
    static func mark(_ group: StepGroup) -> StepGroup.State {
        guard group.state == .succeeded else { return group.state }
        let top = group.steps.filter { !$0.subagent }
        let counted = top.isEmpty ? group.steps : top
        return !counted.isEmpty && counted.allSatisfy(\.failed) ? .failed : .succeeded
    }

    /// "read 2 files, ran go test, searched for TODO": what the steps did, in the order they first happened.
    static func summary(_ steps: [TranscriptStep]) -> String {
        var order: [String] = []
        var groups: [String: [TranscriptStep]] = [:]
        for step in steps {
            let key = category(step.tool)
            if groups[key] == nil { order.append(key) }
            groups[key, default: []].append(step)
        }
        let phrases = order.map { phrase($0, groups[$0] ?? []) }
        let shown = phrases.prefix(3).joined(separator: ", ")
        return phrases.count > 3 ? shown + ", …" : shown
    }

    private static func category(_ tool: String) -> String {
        switch tool {
        case "Edit", "MultiEdit", "Write", "NotebookEdit": "edit"
        case "Grep", "Glob": "search"
        case "Task", "Agent": "agent"
        default: tool
        }
    }

    private static func phrase(_ category: String, _ steps: [TranscriptStep]) -> String {
        let count = steps.count
        let detail = steps.first?.detail ?? ""
        func one(_ verb: String, _ noun: String, _ plural: String) -> String {
            count == 1 && !detail.isEmpty ? "\(verb) \(detail)" : "\(verb) \(count) \(count == 1 ? noun : plural)"
        }
        switch category {
        case "Read": return one("read", "file", "files")
        case "edit": return one("edited", "file", "files")
        case "Bash": return count == 1 && !detail.isEmpty ? "ran \(shortCommand(detail))" : "ran \(count) \(count == 1 ? "command" : "commands")"
        case "search": return count == 1 && !detail.isEmpty ? "searched for \(detail)" : "searched \(count) times"
        case "WebFetch": return one("fetched", "page", "pages")
        case "WebSearch": return count == 1 ? "searched the web" : "searched the web \(count) times"
        case "agent": return count == 1 ? "ran a subagent" : "ran \(count) subagents"
        case "TodoWrite": return "updated the to-do list"
        default: return count == 1 ? "used \(category)" : "used \(category) \(count) times"
        }
    }

    /// The first two words of a command: "go test", "npm run".
    static func shortCommand(_ command: String) -> String {
        let words = command.split(separator: " ", omittingEmptySubsequences: true).prefix(2)
        return words.joined(separator: " ")
    }
}

// MARK: - Steps from tool calls

enum StepDetail {
    /// The short detail for a step's title: a file name, a command, a pattern.
    static func short(_ input: [String: JSONValue]) -> String {
        let detail = ["file_path", "command", "pattern", "path", "url", "description", "query", "notebook_path"].lazy
            .compactMap { input[$0]?.string }.first
        guard var detail else { return "" }
        if detail.hasPrefix("/") { detail = (detail as NSString).lastPathComponent }
        detail = detail.replacingOccurrences(of: "\n", with: " ")
        return String(detail.prefix(80))
    }

    /// What a tool was given, as text a person reads: the command, the file and the change, or the input as JSON.
    static func input(_ tool: String, _ input: [String: JSONValue]) -> String {
        let path = input["file_path"]?.string ?? input["notebook_path"]?.string
        switch tool {
        case "Bash":
            if let command = input["command"]?.string { return command }
        case "Read":
            if let path {
                let offset = input["offset"]?.int, limit = input["limit"]?.int
                guard let offset else { return path + (limit.map { " · first \($0) lines" } ?? "") }
                return path + " · from line \(offset)" + (limit.map { ", \($0) lines" } ?? "")
            }
        case "Edit":
            if let path {
                let old = lines(input["old_string"]?.string ?? "", prefix: "- ")
                let new = lines(input["new_string"]?.string ?? "", prefix: "+ ")
                return [path, old, new].filter { !$0.isEmpty }.joined(separator: "\n")
            }
        case "Write":
            if let path { return [path, lines(input["content"]?.string ?? "", prefix: "")].filter { !$0.isEmpty }.joined(separator: "\n") }
        case "Grep", "Glob":
            if let pattern = input["pattern"]?.string {
                let place = input["path"]?.string.map { " in \($0)" } ?? ""
                let glob = input["glob"]?.string.map { " (\($0))" } ?? ""
                return pattern + place + glob
            }
        default:
            break
        }
        return json(input)
    }

    /// The first line of what a step returned, short, for its line in the opened list. Empty while it runs or when
    /// it said nothing.
    static func outputLine(_ step: TranscriptStep) -> String {
        guard let output = step.output else { return "" }
        let line = output.split(whereSeparator: \.isNewline).lazy.map { $0.trimmingCharacters(in: .whitespaces) }.first { !$0.isEmpty } ?? ""
        return line.count > 90 ? String(line.prefix(89)) + "…" : line
    }

    /// At most `limit` lines, each with `prefix`, and a count of what was left out.
    static func lines(_ text: String, prefix: String, limit: Int = 20) -> String {
        guard !text.isEmpty else { return "" }
        let all = text.components(separatedBy: "\n")
        var shown = all.prefix(limit).map { prefix + $0 }
        if all.count > limit { shown.append("… \(all.count - limit) more lines") }
        return shown.joined(separator: "\n")
    }

    /// The input as indented JSON with sorted keys, cut at 2,000 characters.
    static func json(_ input: [String: JSONValue]) -> String {
        guard !input.isEmpty,
              let data = try? JSONSerialization.data(withJSONObject: JSONValue.object(input).any, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]),
              let text = String(data: data, encoding: .utf8)
        else { return "" }
        return text.count > 2000 ? String(text.prefix(2000)) + "\n…" : text
    }
}

// MARK: - Streaming markdown

/// While a reply streams in, its finished paragraphs are rendered as markdown and only the paragraph still
/// arriving stays plain, so nothing reflows at the end. A fenced block counts as unfinished until its closing fence.
enum MarkdownStream {
    /// True when the unfinished part of a reply starts with a code fence, so it is shown in the code font.
    static func opensFence(_ tail: String) -> Bool {
        let start = tail.trimmingCharacters(in: .whitespaces)
        return start.hasPrefix("```") || start.hasPrefix("~~~")
    }

    /// How much of `source` (in UTF-16 units) is made of finished blocks: up to the last blank line outside a
    /// fence, or the end of a closing fence line.
    static func settledLength(_ source: String) -> Int {
        var settled = 0
        var fence: Character?
        let text = source as NSString
        var lineStart = 0
        while lineStart < text.length {
            let lineRange = text.lineRange(for: NSRange(location: lineStart, length: 0))
            let end = NSMaxRange(lineRange)
            let complete = end <= text.length && text.substring(with: lineRange).hasSuffix("\n")
            guard complete else { break }
            let line = text.substring(with: lineRange).trimmingCharacters(in: .whitespacesAndNewlines)
            if let open = fence {
                if line.hasPrefix(String(repeating: open, count: 3)) {
                    fence = nil
                    settled = end
                }
            } else if line.hasPrefix("```") || line.hasPrefix("~~~") {
                fence = line.first
            } else if line.isEmpty {
                settled = end
            }
            lineStart = end
        }
        return settled
    }
}

// MARK: - Paths in replies

/// A file path as Claude writes it in a reply: "src/api.ts", "./src/api.ts:12", "src/api.ts#L12".
enum ReplyPath {
    struct Reference: Equatable {
        var path: String
        var line: Int?
    }

    /// Nil when the text does not look like a path (words, a web address, code).
    static func parse(_ written: String) -> Reference? {
        var text = (written.removingPercentEncoding ?? written).trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty, text.count < 300, !text.contains("://"), text.rangeOfCharacter(from: notInPaths) == nil else { return nil }
        var line: Int?
        if let hash = text.range(of: "#L") {
            line = Int(text[hash.upperBound...].prefix { $0.isNumber })
            text = String(text[..<hash.lowerBound])
        }
        let parts = text.split(separator: ":", omittingEmptySubsequences: false)
        if parts.count > 1 {
            guard let number = Int(parts[1]) else { return nil }
            line = number
            text = String(parts[0])
        }
        if text.hasPrefix("./") { text.removeFirst(2) }
        guard !text.isEmpty, text.contains("/") || text.contains("."), !text.hasSuffix("."), !text.hasPrefix("-") else { return nil }
        return Reference(path: text, line: line)
    }

    private static let notInPaths = CharacterSet(charactersIn: " \t\n()[]{}<>'\"`,;=|&*?$")
}
