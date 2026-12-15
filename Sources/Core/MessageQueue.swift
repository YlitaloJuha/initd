import Foundation

/// Messages typed while Claude works. Each waits in a short list above the composer and goes out as the next turn
/// when the running turn ends well; a turn that failed or was stopped holds the list until the user sends from it.
///
/// A waiting message can also be steered: written to the CLI at once, which takes it into the running turn at
/// Claude's next step (between tool calls). If no step is left, the CLI runs it as its own turn straight after the
/// `result`. Both were seen with Claude Code 2.1.332 (recorded in scripts/fixtures/stream/steer.jsonl and queue.jsonl,
/// whose second turn is such a message). `cancel_async_message` dropped a written message before it started. The CLI reports each
/// written message through `command_lifecycle` lines keyed by the message's uuid: `queued`, `started`, `cancelled`.
struct MessageQueue: Equatable {
    struct Item: Equatable, Identifiable {
        /// Also the uuid the message is written to the CLI under, so its lifecycle lines can be matched.
        let id: String
        var text: String
        /// A turn started by the Push or Pull Request button: its grant applies only to the turn this message starts.
        let remote: Bool
        var state: State = .waiting
        var extras = TurnExtras()
    }

    enum State: Equatable {
        /// Kept by the app until the turn ends or the user sends it.
        case waiting
        /// Written to the CLI; waiting for Claude's next step.
        case steered
        /// Steered, then removed by the user; the CLI has been asked to drop it.
        case cancelling
    }

    enum TurnOutcome: Equatable { case succeeded, failed, stopped }

    /// What follows the end of a turn.
    enum Next: Equatable {
        case nothing
        /// A steered message is still with the CLI, which runs it as the next turn by itself.
        case claudeContinues
        /// Send this as the next turn.
        case send(Item)
    }

    private(set) var items: [Item] = []
    /// The last turn failed or was stopped: nothing goes out on its own until a turn ends well again.
    private(set) var held = false

    /// What the list above the composer shows, in order.
    var visible: [Item] { items.filter { $0.state != .cancelling } }
    var isEmpty: Bool { visible.isEmpty }
    /// True while a steered message waits for Claude to take it in.
    var hasSteered: Bool { items.contains { $0.state == .steered } }

    /// Adds a message to the end of the list. Nil for an empty message.
    @discardableResult
    mutating func enqueue(_ text: String, remote: Bool = false, extras: TurnExtras = TurnExtras(), id: String = UUID().uuidString.lowercased()) -> Item? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let item = Item(id: id, text: trimmed, remote: remote, extras: extras)
        items.append(item)
        return item
    }

    /// Takes a waiting message out of the list (✕, Send, or Edit). Steered messages are cancelled with `cancel`.
    @discardableResult
    mutating func remove(_ id: String) -> Item? {
        guard let index = items.firstIndex(where: { $0.id == id && $0.state == .waiting }) else { return nil }
        return items.remove(at: index)
    }

    /// ↑ in an empty composer: the last waiting message comes back to be edited.
    mutating func takeBack() -> Item? {
        guard let index = items.lastIndex(where: { $0.state == .waiting }) else { return nil }
        return items.remove(at: index)
    }

    /// Whether a message may be steered into a running turn. Slash commands run alone, and a Push or Pull Request
    /// message carries a grant meant for a turn of its own.
    static func canSteer(_ item: Item) -> Bool {
        item.state == .waiting && !item.remote && item.extras.attachments.isEmpty && !item.text.hasPrefix("/")
    }

    /// Marks a waiting message as written to the CLI. Returns it, to be written under its id.
    mutating func steer(_ id: String) -> Item? {
        guard let index = items.firstIndex(where: { $0.id == id }), Self.canSteer(items[index]) else { return nil }
        items[index].state = .steered
        return items[index]
    }

    /// ✕ on a steered message: hidden at once, gone once the CLI confirms (`cancelled`), back to Claude's turn if
    /// the CLI had already taken it (`taken`).
    mutating func cancel(_ id: String) -> Bool {
        guard let index = items.firstIndex(where: { $0.id == id && $0.state == .steered }) else { return false }
        items[index].state = .cancelling
        return true
    }

    /// The CLI's answer to a cancel: dropped (or not; then `taken` follows or already happened).
    mutating func cancelAnswered(_ id: String, cancelled: Bool) {
        guard cancelled else { return }
        items.removeAll { $0.id == id }
    }

    /// The CLI started on a message it was given (`command_lifecycle` `started`, or its replayed echo). Returns the
    /// message the first time, nil after that or for messages the queue never held.
    mutating func taken(_ id: String) -> Item? {
        guard let index = items.firstIndex(where: { $0.id == id && $0.state != .waiting }) else { return nil }
        return items.remove(at: index)
    }

    /// The CLI dropped a message it was given (`command_lifecycle` `cancelled`): the user's cancel completes; a
    /// message dropped for another reason (an interrupt) waits in the list again rather than being lost.
    mutating func dropped(_ id: String) {
        guard let index = items.firstIndex(where: { $0.id == id }) else { return }
        switch items[index].state {
        case .cancelling: items.remove(at: index)
        case .steered: items[index].state = .waiting
        case .waiting: break
        }
    }

    /// The process ended: whatever it held never reached Claude, so it waits in the list again (or goes, if the
    /// user had removed it), and nothing goes out on its own.
    mutating func processEnded() {
        items.removeAll { $0.state == .cancelling }
        for index in items.indices { items[index].state = .waiting }
        held = !items.isEmpty
    }

    /// A turn ended. A message still with the CLI comes first; otherwise a turn that ended well sends the first
    /// waiting message, and one that failed or was stopped holds the list.
    mutating func turnEnded(_ outcome: TurnOutcome) -> Next {
        if outcome == .succeeded, hasSteered { return .claudeContinues }
        guard outcome == .succeeded else {
            held = items.contains { $0.state == .waiting }
            return .nothing
        }
        held = false
        guard let index = items.firstIndex(where: { $0.state == .waiting }) else { return .nothing }
        return .send(items.remove(at: index))
    }

    /// The row's words: what it is, then the message's first line.
    static func label(for item: Item, held: Bool) -> String {
        let firstLine = item.text.split(separator: "\n", maxSplits: 1).first.map(String.init) ?? item.text
        switch item.state {
        case .steered, .cancelling: return "Steering · " + firstLine
        case .waiting: return (held ? "Waiting · " : "Queued · ") + firstLine
        }
    }
}

/// Control requests for messages already written to the CLI.
enum QueueRequest {
    /// Drops a written message the CLI has not started on. The reply's `response.cancelled` says whether it did.
    static func cancel(_ uuid: String) -> [String: JSONValue] {
        ["subtype": .string("cancel_async_message"), "message_uuid": .string(uuid)]
    }

    /// Lifecycle lines report each message's progress; without them the app cannot tell when a steered message was
    /// taken in, so it only queues.
    static let steerCapability = "msg_lifecycle_v1"
}
